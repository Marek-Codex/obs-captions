use crate::runtime::{EventSink, SuiteRuntime, UiEventCb};
use captions_core::{
    catalog_status, primary_models_dir, remove_model, PluginSettings, RollingCaptionBuffer,
};
use std::ffi::{c_char, c_double, c_int, c_void, CStr, CString};
use std::sync::{Mutex, OnceLock};

static RUNTIME: OnceLock<Mutex<SuiteRuntime>> = OnceLock::new();

fn runtime() -> &'static Mutex<SuiteRuntime> {
    RUNTIME.get_or_init(|| Mutex::new(SuiteRuntime::new()))
}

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
    let _ = runtime();
}

#[no_mangle]
pub extern "C" fn captions_suite_shutdown() {
    if let Some(rt) = RUNTIME.get() {
        if let Ok(mut guard) = rt.lock() {
            guard.cancel_download();
            guard.stop();
            guard.set_event_sink(EventSink::empty());
        }
    }
}

#[no_mangle]
pub extern "C" fn captions_suite_set_event_callback(cb: Option<UiEventCb>, user_data: *mut c_void) {
    if let Ok(mut guard) = runtime().lock() {
        guard.set_event_sink(EventSink::from_raw(cb, user_data));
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
    let status = runtime()
        .lock()
        .map(|mut g| g.apply(parsed))
        .unwrap_or_default();
    let json = serde_json::to_string(&status).unwrap_or_else(|_| "{}".to_string());
    into_c_string(json)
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
    if let Ok(mut guard) = runtime().lock() {
        let mut next = guard.settings().clone();
        next.captions_enabled = !next.captions_enabled;
        guard.apply(next);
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
}
