use crate::runtime::{EventSink, SuiteRuntime, UiEventCb};
use captions_core::{
    catalog_status, primary_models_dir, remove_model, PluginSettings, RollingCaptionBuffer,
};
use std::ffi::{c_char, c_double, c_int, c_void, CStr, CString};
use std::sync::{Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

static RUNTIME: OnceLock<Mutex<SuiteRuntime>> = OnceLock::new();

struct BgQueue {
    running: bool,
    probe_needed: bool,
    startup_delay_ms: Option<u64>,
    pending_apply: Option<PluginSettings>,
}

struct BgWorker {
    state: Arc<(Mutex<BgQueue>, Condvar)>,
    handle: Mutex<Option<JoinHandle<()>>>,
}

use std::sync::Arc;

static BG_WORKER: OnceLock<BgWorker> = OnceLock::new();

fn runtime() -> &'static Mutex<SuiteRuntime> {
    RUNTIME.get_or_init(|| Mutex::new(SuiteRuntime::new()))
}

fn bg_worker() -> &'static BgWorker {
    BG_WORKER.get_or_init(|| BgWorker {
        state: Arc::new((
            Mutex::new(BgQueue {
                running: true,
                probe_needed: false,
                startup_delay_ms: None,
                pending_apply: None,
            }),
            Condvar::new(),
        )),
        handle: Mutex::new(None),
    })
}

fn run_apply_unlocked(incoming: PluginSettings) -> StatusSnapshot {
    let prep = match runtime().lock() {
        Ok(mut guard) => match guard.prepare_apply(incoming) {
            Ok(p) => p,
            Err(st) => return st,
        },
        Err(_) => return StatusSnapshot::default(),
    };
    let load_res = SuiteRuntime::load_engine_unlocked(&prep);
    runtime()
        .lock()
        .map(|mut guard| guard.finish_apply(prep, load_res))
        .unwrap_or_default()
}

fn ensure_bg_worker_spawned() {
    let worker = bg_worker();
    let mut handle_guard = match worker.handle.lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    if handle_guard.is_some() {
        return;
    }
    let shared = Arc::clone(&worker.state);
    let jh = thread::spawn(move || {
        let (lock, cv) = &*shared;
        loop {
            let (delay_ms, apply_job, do_probe) = {
                let mut q = lock.lock().unwrap_or_else(|e| e.into_inner());
                while q.running
                    && !q.probe_needed
                    && q.startup_delay_ms.is_none()
                    && q.pending_apply.is_none()
                {
                    q = cv.wait(q).unwrap_or_else(|e| e.into_inner());
                }
                if !q.running {
                    return;
                }
                if let Some(ms) = q.startup_delay_ms.take() {
                    (Some(ms), None, false)
                } else if let Some(next) = q.pending_apply.take() {
                    (None, Some(next), false)
                } else if q.probe_needed {
                    q.probe_needed = false;
                    (None, None, true)
                } else {
                    continue;
                }
            };

            if let Some(ms) = delay_ms {
                let should_load_saved = {
                    let q = lock.lock().unwrap_or_else(|e| e.into_inner());
                    let (q, _) = cv
                        .wait_timeout_while(q, Duration::from_millis(ms), |s| {
                            s.running && s.pending_apply.is_none()
                        })
                        .unwrap_or_else(|e| e.into_inner());
                    q.running && q.pending_apply.is_none()
                };
                if !should_load_saved {
                    continue;
                }
                let saved = runtime().lock().ok().and_then(|g| {
                    if !g.is_shutting_down() && g.apply_gen() == 0 {
                        Some(g.settings().clone())
                    } else {
                        None
                    }
                });
                if let Some(s) = saved {
                    let _ = run_apply_unlocked(s);
                }
                continue;
            }

            if let Some(next) = apply_job {
                let _ = run_apply_unlocked(next);
                continue;
            }

            if do_probe {
                let need = runtime()
                    .lock()
                    .map(|g| !g.standby_probed() && !g.is_shutting_down())
                    .unwrap_or(false);
                if need {
                    let (dev, has_gpu) = SuiteRuntime::probe_standby_unlocked();
                    if let Ok(mut g) = runtime().lock() {
                        if !g.is_shutting_down() {
                            g.apply_probed_standby(dev, has_gpu);
                        }
                    }
                }
            }
        }
    });
    *handle_guard = Some(jh);
}

fn enqueue_bg<F: FnOnce(&mut BgQueue)>(f: F) {
    let worker = bg_worker();
    let (lock, cv) = &*worker.state;
    {
        let mut q = lock.lock().unwrap_or_else(|e| e.into_inner());
        if !q.running {
            q.running = true;
        }
        f(&mut q);
        cv.notify_all();
    }
    ensure_bg_worker_spawned();
}

fn cancel_pending_bg_apply() {
    if let Some(worker) = BG_WORKER.get() {
        let (lock, cv) = &*worker.state;
        let mut q = lock.lock().unwrap_or_else(|e| e.into_inner());
        q.startup_delay_ms = None;
        q.pending_apply = None;
        cv.notify_all();
    }
}

use crate::runtime::StatusSnapshot;

fn into_c_string(s: String) -> *mut c_char {
    CString::new(s)
        .unwrap_or_else(|_| CString::new("{}").expect("valid json"))
        .into_raw()
}

fn read_c_str<'a>(ptr: *const c_char) -> &'a str {
    if ptr.is_null() {
        return "";
    }
    unsafe { CStr::from_ptr(ptr) }.to_str().unwrap_or("")
}

#[no_mangle]
pub extern "C" fn captions_suite_init() {
    asr_engine::install_log_handler(crate::obs_ffi::ggml_log_to_obs);
    if let Some(rt) = RUNTIME.get() {
        if let Ok(mut guard) = rt.lock() {
            guard.reset_shutdown_flag();
        }
    }
}

#[no_mangle]
pub extern "C" fn captions_suite_shutdown() {
    if let Some(rt) = RUNTIME.get() {
        if let Ok(mut guard) = rt.lock() {
            guard.begin_shutdown();
        }
    }
    if let Some(worker) = BG_WORKER.get() {
        let (lock, cv) = &*worker.state;
        {
            let mut q = lock.lock().unwrap_or_else(|e| e.into_inner());
            q.running = false;
            q.startup_delay_ms = None;
            q.pending_apply = None;
            q.probe_needed = false;
            cv.notify_all();
        }
        let jh = worker.handle.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(h) = jh {
            let _ = h.join();
        }
        let mut q = lock.lock().unwrap_or_else(|e| e.into_inner());
        q.running = true;
    }
    if let Some(rt) = RUNTIME.get() {
        if let Ok(mut guard) = rt.lock() {
            guard.stop();
        }
    }
}

#[no_mangle]
pub extern "C" fn captions_suite_set_event_callback(cb: Option<UiEventCb>, user_data: *mut c_void) {
    let mut need_probe = false;
    if let Ok(mut guard) = runtime().lock() {
        guard.set_event_sink(EventSink::from_raw(cb, user_data));
        need_probe = cb.is_some() && !guard.standby_probed();
    }
    if need_probe {
        enqueue_bg(|q| {
            q.probe_needed = true;
        });
    }
}

/// # Safety
/// `ptr` must be null or a pointer previously returned by this library and not yet freed.
#[no_mangle]
pub unsafe extern "C" fn captions_suite_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        let _ = CString::from_raw(ptr);
    }
}

#[no_mangle]
pub extern "C" fn captions_suite_get_settings_json() -> *mut c_char {
    let json = runtime()
        .lock()
        .ok()
        .and_then(|g| serde_json::to_string(g.settings()).ok())
        .unwrap_or_else(|| "{}".to_string());
    into_c_string(json)
}

#[no_mangle]
pub extern "C" fn captions_suite_get_defaults_json() -> *mut c_char {
    let json =
        serde_json::to_string(&PluginSettings::default()).unwrap_or_else(|_| "{}".to_string());
    into_c_string(json)
}

#[no_mangle]
pub extern "C" fn captions_suite_get_status_json() -> *mut c_char {
    let json = runtime()
        .lock()
        .ok()
        .and_then(|g| serde_json::to_string(g.status()).ok())
        .unwrap_or_else(|| "{}".to_string());
    into_c_string(json)
}

#[no_mangle]
pub extern "C" fn captions_suite_apply_settings_json(
    settings_json_utf8: *const c_char,
) -> *mut c_char {
    let raw = read_c_str(settings_json_utf8);
    let parsed = match PluginSettings::from_json_with_migration(raw, false) {
        Ok(s) => s,
        Err(e) => {
            return into_c_string(
                serde_json::json!({
                    "ok": false,
                    "healthy": false,
                    "state": "Invalid settings",
                    "message": e
                })
                .to_string(),
            );
        }
    };
    cancel_pending_bg_apply();
    let status = run_apply_unlocked(parsed);
    let json = serde_json::to_string(&status).unwrap_or_else(|_| "{}".to_string());
    into_c_string(json)
}

#[no_mangle]
pub extern "C" fn captions_suite_start_saved_async() {
    enqueue_bg(|q| {
        q.startup_delay_ms = Some(350);
        q.probe_needed = true;
    });
}

#[no_mangle]
pub extern "C" fn captions_suite_load_persisted_json(
    saved_json_utf8: *const c_char,
    is_legacy_plexus: c_int,
) -> c_int {
    let raw = read_c_str(saved_json_utf8);
    if raw.trim().is_empty() {
        return 0;
    }
    let Ok(settings) = PluginSettings::from_json_with_migration(raw, is_legacy_plexus != 0) else {
        return 0;
    };
    if let Ok(mut guard) = runtime().lock() {
        guard.set_persisted_settings(settings);
        return 1;
    }
    0
}

#[no_mangle]
pub extern "C" fn captions_suite_toggle_enabled() {
    let next = match runtime().lock() {
        Ok(guard) => {
            let mut n = guard.settings().clone();
            n.captions_enabled = !n.captions_enabled;
            n
        }
        Err(_) => return,
    };
    if !next.captions_enabled {
        cancel_pending_bg_apply();
        let _ = run_apply_unlocked(next);
    } else {
        enqueue_bg(|q| {
            q.startup_delay_ms = None;
            q.pending_apply = Some(next);
        });
    }
}

#[no_mangle]
pub extern "C" fn captions_suite_on_stream_started() {
    if let Ok(mut guard) = runtime().lock() {
        guard.on_stream_started();
    }
}

#[no_mangle]
pub extern "C" fn captions_suite_on_stream_stopped() {
    if let Ok(mut guard) = runtime().lock() {
        guard.on_stream_stopped();
    }
}

#[no_mangle]
pub extern "C" fn captions_suite_on_recording_started() {
    if let Ok(mut guard) = runtime().lock() {
        guard.on_recording_started();
    }
}

#[no_mangle]
pub extern "C" fn captions_suite_on_recording_stopped() {
    if let Ok(mut guard) = runtime().lock() {
        guard.on_recording_stopped();
    }
}

#[no_mangle]
pub extern "C" fn captions_suite_get_models_json() -> *mut c_char {
    let list = catalog_status();
    let json = serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string());
    into_c_string(json)
}

#[no_mangle]
pub extern "C" fn captions_suite_get_models_dir() -> *mut c_char {
    into_c_string(primary_models_dir().to_string_lossy().into_owned())
}

#[no_mangle]
pub extern "C" fn captions_suite_download_model(
    model_id_utf8: *const c_char,
    force_redownload: c_int,
) -> c_int {
    let model_id = read_c_str(model_id_utf8).to_string();
    if model_id.is_empty() {
        return 0;
    }
    if let Ok(mut guard) = runtime().lock() {
        return i32::from(guard.start_model_download(model_id, force_redownload != 0));
    }
    0
}

#[no_mangle]
pub extern "C" fn captions_suite_cancel_download() {
    if let Ok(guard) = runtime().lock() {
        guard.cancel_download();
    }
}

#[no_mangle]
pub extern "C" fn captions_suite_delete_model(model_id_utf8: *const c_char) -> c_int {
    let model_id = read_c_str(model_id_utf8);
    if model_id.is_empty() {
        return 0;
    }
    let deleted = remove_model(model_id).unwrap_or(false);
    if deleted {
        if let Ok(mut guard) = runtime().lock() {
            if guard.settings().model_name == model_id && guard.status().model_loaded {
                let mut paused = guard.settings().clone();
                paused.captions_enabled = false;
                guard.apply(paused);
            }
        }
    }
    i32::from(deleted)
}

// ---------------------------------------------------------------------------
// Overlay buffer FFI for ui-suite/CaptionOverlaySource.cpp
// ---------------------------------------------------------------------------

pub struct OverlayBuffer {
    inner: Mutex<RollingCaptionBuffer>,
}

#[no_mangle]
pub extern "C" fn captions_overlay_buf_create(
    max_lines: c_int,
    linger_sec: c_double,
) -> *mut OverlayBuffer {
    let buf = Box::new(OverlayBuffer {
        inner: Mutex::new(RollingCaptionBuffer::new(
            max_lines.max(1) as usize,
            linger_sec,
        )),
    });
    Box::into_raw(buf)
}

/// # Safety
/// `buf` must be null or a valid pointer returned by `captions_overlay_buf_create` and not yet freed.
#[no_mangle]
pub unsafe extern "C" fn captions_overlay_buf_destroy(buf: *mut OverlayBuffer) {
    if !buf.is_null() {
        let _ = Box::from_raw(buf);
    }
}

/// # Safety
/// `buf` must be null or a valid live `OverlayBuffer` pointer.
#[no_mangle]
pub unsafe extern "C" fn captions_overlay_buf_configure(
    buf: *mut OverlayBuffer,
    max_lines: c_int,
    linger_sec: c_double,
) {
    if buf.is_null() {
        return;
    }
    if let Ok(mut inner) = (*buf).inner.lock() {
        inner.configure(max_lines.max(1) as usize, linger_sec);
    }
}

/// # Safety
/// `buf` must be null or a valid live `OverlayBuffer` pointer; `text_utf8` must be null or NUL-terminated UTF-8.
#[no_mangle]
pub unsafe extern "C" fn captions_overlay_buf_push_committed(
    buf: *mut OverlayBuffer,
    text_utf8: *const c_char,
) {
    if buf.is_null() {
        return;
    }
    let text = read_c_str(text_utf8);
    if let Ok(mut inner) = (*buf).inner.lock() {
        inner.push_committed(text);
    }
}

/// # Safety
/// `buf` must be null or a valid live `OverlayBuffer` pointer; `text_utf8` must be null or NUL-terminated UTF-8.
#[no_mangle]
pub unsafe extern "C" fn captions_overlay_buf_set_partial(
    buf: *mut OverlayBuffer,
    text_utf8: *const c_char,
) {
    if buf.is_null() {
        return;
    }
    let text = read_c_str(text_utf8);
    if let Ok(mut inner) = (*buf).inner.lock() {
        inner.set_partial(text);
    }
}

/// # Safety
/// `buf` must be null or a valid live `OverlayBuffer` pointer.
#[no_mangle]
pub unsafe extern "C" fn captions_overlay_buf_clear(buf: *mut OverlayBuffer) {
    if buf.is_null() {
        return;
    }
    if let Ok(mut inner) = (*buf).inner.lock() {
        inner.clear();
    }
}

/// # Safety
/// `buf` must be null or a valid live `OverlayBuffer` pointer; `out_changed` must be null or writable.
#[no_mangle]
pub unsafe extern "C" fn captions_overlay_buf_poll_text(
    buf: *mut OverlayBuffer,
    out_changed: *mut c_int,
) -> *mut c_char {
    if buf.is_null() {
        if !out_changed.is_null() {
            *out_changed = 0;
        }
        return std::ptr::null_mut();
    }
    let changed = (*buf)
        .inner
        .lock()
        .ok()
        .and_then(|mut inner| inner.poll_changed());
    match changed {
        Some(text) => {
            if !out_changed.is_null() {
                *out_changed = 1;
            }
            into_c_string(text)
        }
        None => {
            if !out_changed.is_null() {
                *out_changed = 0;
            }
            std::ptr::null_mut()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CStr;

    #[test]
    fn overlay_buffer_ffi_round_trip() {
        let buf = captions_overlay_buf_create(2, 4.0);
        assert!(!buf.is_null());

        let partial = CString::new("hello").unwrap();
        let committed = CString::new("hello world").unwrap();
        unsafe {
            captions_overlay_buf_set_partial(buf, partial.as_ptr());
            let mut changed = 0;
            let p1 = captions_overlay_buf_poll_text(buf, &mut changed);
            assert_eq!(changed, 1);
            assert!(!p1.is_null());
            assert_eq!(CStr::from_ptr(p1).to_str().unwrap(), "hello");
            captions_suite_free_string(p1);

            captions_overlay_buf_push_committed(buf, committed.as_ptr());
            let p2 = captions_overlay_buf_poll_text(buf, &mut changed);
            assert_eq!(changed, 1);
            assert!(!p2.is_null());
            assert!(CStr::from_ptr(p2).to_str().unwrap().contains("hello world"));
            captions_suite_free_string(p2);

            captions_overlay_buf_clear(buf);
            let p3 = captions_overlay_buf_poll_text(buf, &mut changed);
            assert_eq!(changed, 1);
            assert!(!p3.is_null());
            assert_eq!(CStr::from_ptr(p3).to_str().unwrap(), "");
            captions_suite_free_string(p3);

            captions_overlay_buf_destroy(buf);
        }
    }

    #[test]
    fn start_saved_async_cancels_and_joins_cleanly() {
        captions_suite_init();
        captions_suite_start_saved_async();
        captions_suite_shutdown();
        // Reset shutdown flag so subsequent tests in same process remain unaffected.
        captions_suite_init();
    }
}
