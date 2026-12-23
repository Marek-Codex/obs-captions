use crate::obs_ffi::{
    self, audio_data, obs_audio_info, obs_enum_outputs, obs_frontend_get_recording_output,
    obs_frontend_get_streaming_output, obs_frontend_streaming_active, obs_get_audio_info,
    obs_get_source_by_name, obs_log, obs_output_active, obs_output_get_active_delay,
    obs_output_output_caption_text2, obs_output_release, obs_source_active,
    obs_source_add_audio_capture_callback, obs_source_muted, obs_source_release,
    obs_source_remove_audio_capture_callback, obs_source_t, LOG_ERROR, LOG_INFO, LOG_WARNING,
};
use asr_engine::{
    ActiveBackend, AsrEngine, BackendPreference, PartialStabilizer, TranscribeOptions,
};
use captions_core::{
    chunk_for_cea608, is_known_model, is_parakeet_model, resolve_existing_model_path,
    AudioPreprocessor, CaptionGateMode, LiveFileWriter, PluginSettings, SegmentEvent,
    SegmenterConfig, SpscAudioRing, SpeechSegmenter, TextProcessor, TranscriptWriter, VadDetector,
    YouTubeIngestClient, FRAME_SAMPLES, FRAME_SEC,
};
use serde::Serialize;
use std::collections::VecDeque;
use std::ffi::{c_char, c_void, CString};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub const EVENT_STATUS: i32 = 0;
pub const EVENT_CAPTION: i32 = 1;
pub const EVENT_PARTIAL: i32 = 2;
pub const EVENT_CLEAR_PREVIEW: i32 = 3;
pub const EVENT_PREVIEW_ENABLED: i32 = 4;
pub const EVENT_DOWNLOAD: i32 = 5;
pub const EVENT_OVERLAY_TEXT: i32 = 6;
pub const EVENT_LEGACY_TEXT: i32 = 7;
pub const EVENT_STREAM_SIGNAL: i32 = 8;
pub const EVENT_ACTIVE_CHANGED: i32 = 9;
pub const EVENT_OVERLAY_COMMITTED: i32 = 10;

pub type UiEventCb = extern "C" fn(kind: i32, payload_utf8: *const c_char, user_data: *mut c_void);

#[derive(Clone, Copy)]
pub struct EventSink {
    cb: Option<UiEventCb>,
    ud: usize,
}

unsafe impl Send for EventSink {}
unsafe impl Sync for EventSink {}

impl EventSink {
    pub const fn empty() -> Self {
        Self { cb: None, ud: 0 }
    }

    pub fn from_raw(cb: Option<UiEventCb>, ud: *mut c_void) -> Self {
        Self {
            cb,
            ud: ud as usize,
        }
    }

    pub fn emit(&self, kind: i32, payload: &str) {
        if let Some(cb) = self.cb {
            if let Ok(c) = CString::new(payload) {
                cb(kind, c.as_ptr(), self.ud as *mut c_void);
            }
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct StatusSnapshot {
    pub ok: bool,
    pub healthy: bool,
    pub captions_off: bool,
    pub model_downloaded: bool,
    pub model_loaded: bool,
    pub active_backend: String,
    pub active_device: String,
    pub on_gpu: bool,
    pub gpu_detected: bool,
    pub fell_back_to_cpu: bool,
    pub state: String,
    pub message: String,
    pub dropped_audio_samples: u64,
}

impl Default for StatusSnapshot {
    fn default() -> Self {
        Self {
            ok: false,
            healthy: false,
            captions_off: false,
            model_downloaded: false,
            model_loaded: false,
            active_backend: "CPU".to_string(),
            active_device: "CPU".to_string(),
            on_gpu: false,
            gpu_detected: false,
            fell_back_to_cpu: false,
            state: "Not configured".to_string(),
            message: "Choose a source, download a model, and click Apply.".to_string(),
            dropped_audio_samples: 0,
        }
    }
}

fn detect_standby_device() -> (String, bool) {
    let devs = asr_engine::probe_devices();
    if let Some(best_idx) = asr_engine::choose_best_gpu(&devs, BackendPreference::Auto) {
        if let Some(dev) = devs.iter().find(|d| d.gpu_index == best_idx) {
            return (format!("Standby — Vulkan GPU ready ({})", dev.name), true);
        }
    }
    ("Standby — CPU (no Vulkan GPU detected)".to_string(), false)
}

struct TranscribeJob {
    audio: Vec<f32>,
    label: String,
    start_sec: f64,
    end_sec: f64,
    stream_start_sec: f64,
    stream_end_sec: f64,
    rec_start_sec: f64,
    rec_end_sec: f64,
    has_stream_time: bool,
    has_rec_time: bool,
}

struct PartialJob {
    audio: Vec<f32>,
    label: String,
}

struct JobQueueState {
    finals: VecDeque<TranscribeJob>,
    latest_partial: Option<PartialJob>,
    running: bool,
}

struct CaptureContext {
    preprocessor: Mutex<AudioPreprocessor>,
    ring: Arc<SpscAudioRing>,
}

struct ObsCaptureHandle {
    source: *mut obs_source_t,
    ctx: Box<CaptureContext>,
}

unsafe impl Send for ObsCaptureHandle {}

impl ObsCaptureHandle {
    fn attach(source_name: &str) -> Option<Self> {
        let c_name = CString::new(source_name).ok()?;
        let src = unsafe { obs_get_source_by_name(c_name.as_ptr()) };
        if src.is_null() {
            return None;
        }
        let mut ai = obs_audio_info {
            samples_per_sec: 48_000,
            speakers: 2,
        };
        let sr = unsafe {
            if obs_get_audio_info(&mut ai) && ai.samples_per_sec > 0 {
                ai.samples_per_sec
            } else {
                48_000
            }
        };
        let ctx = Box::new(CaptureContext {
            preprocessor: Mutex::new(AudioPreprocessor::new(sr)),
            ring: Arc::new(SpscAudioRing::with_capacity(16_000 * 8)),
        });
        let param = (&*ctx as *const CaptureContext) as *mut c_void;
        unsafe {
            obs_source_add_audio_capture_callback(src, Some(audio_capture_trampoline), param);
        }
        obs_log(
            LOG_INFO,
            &format!("Attached audio capture: '{source_name}' ({sr} Hz -> 16000 Hz)"),
        );
        Some(Self { source: src, ctx })
    }

    #[allow(dead_code)]
    fn total_dropped_samples(&self) -> u64 {
        self.ctx
            .ring
            .dropped_samples()
            .saturating_add(self.ctx.ring.contention_drops())
    }
}

impl Drop for ObsCaptureHandle {
    fn drop(&mut self) {
        if !self.source.is_null() {
            let param = (&*self.ctx as *const CaptureContext) as *mut c_void;
            unsafe {
                obs_source_remove_audio_capture_callback(
                    self.source,
                    Some(audio_capture_trampoline),
                    param,
                );
                obs_source_release(self.source);
            }
            self.source = std::ptr::null_mut();
        }
    }
}

extern "C" fn audio_capture_trampoline(
    param: *mut c_void,
    _source: *mut obs_source_t,
    audio: *const audio_data,
    muted: bool,
) {
    if muted || param.is_null() || audio.is_null() {
        return;
    }
    let ad = unsafe { &*audio };
    if ad.frames == 0 || ad.data[0].is_null() {
        return;
    }
    let frames = ad.frames as usize;
    let p0 = unsafe { std::slice::from_raw_parts(ad.data[0] as *const f32, frames) };
    let p1 = if !ad.data[1].is_null() {
        Some(unsafe { std::slice::from_raw_parts(ad.data[1] as *const f32, frames) })
    } else {
        None
    };
    let ctx = unsafe { &*(param as *const CaptureContext) };
    if let Ok(mut prep) = ctx.preprocessor.try_lock() {
        if let Some(ch1) = p1 {
            prep.process_planar(&[p0, ch1], frames, |s| {
                let _ = ctx.ring.push(s);
            });
        } else {
            prep.process_planar(&[p0], frames, |s| {
                let _ = ctx.ring.push(s);
            });
        }
    } else {
        ctx.ring.record_contention_drop(frames as u64);
    }
}

fn check_gate_open(source_name: &str, gate_mode: CaptionGateMode, mute_source_name: &str) -> bool {
    let target = match gate_mode {
        CaptionGateMode::MuteSourceActive => {
            if mute_source_name.is_empty() {
                source_name
            } else {
                mute_source_name
            }
        }
        CaptionGateMode::SourceUnmutedAndActive | CaptionGateMode::SourceUnmutedOnly => source_name,
    };
    let Ok(c_name) = CString::new(target) else {
        return false;
    };
    let src = unsafe { obs_get_source_by_name(c_name.as_ptr()) };
    if src.is_null() {
        return false;
    }
    let muted = unsafe { obs_source_muted(src) };
    let active = unsafe { obs_source_active(src) };
    unsafe { obs_source_release(src) };
    match gate_mode {
        CaptionGateMode::SourceUnmutedOnly => !muted,
        CaptionGateMode::SourceUnmutedAndActive | CaptionGateMode::MuteSourceActive => {
            !muted && active
        }
    }
}

struct CeaSenderItem {
    text: String,
    duration_sec: f64,
    target_send_at: Instant,
}

struct CeaSenderState {
    running: bool,
    queue: VecDeque<CeaSenderItem>,
}

#[derive(Clone, Copy)]
enum CeaTarget {
    ActiveStreams,
    Recording,
}

struct CeaStreamSender {
    shared: Arc<(Mutex<CeaSenderState>, Condvar)>,
    worker: Option<JoinHandle<()>>,
}

impl CeaStreamSender {
    fn new(target: CeaTarget) -> Self {
        let shared = Arc::new((
            Mutex::new(CeaSenderState {
                running: true,
                queue: VecDeque::with_capacity(32),
            }),
            Condvar::new(),
        ));
        let ws = Arc::clone(&shared);
        let worker = thread::spawn(move || loop {
            let item = {
                let (lock, cv) = &*ws;
                let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    if !st.running && st.queue.is_empty() {
                        return;
                    }
                    if let Some(front) = st.queue.front() {
                        let now = Instant::now();
                        if now >= front.target_send_at {
                            break st.queue.pop_front();
                        }
                        let wait = front.target_send_at - now;
                        let (next, _) =
                            cv.wait_timeout(st, wait).unwrap_or_else(|e| e.into_inner());
                        st = next;
                    } else {
                        st = cv.wait(st).unwrap_or_else(|e| e.into_inner());
                    }
                }
            };
            if let Some(pkt) = item {
                match target {
                    CeaTarget::ActiveStreams => {
                        send_cea608_to_active_streams(&pkt.text, pkt.duration_sec);
                    }
                    CeaTarget::Recording => {
                        send_cea608_to_recording(&pkt.text, pkt.duration_sec);
                    }
                }
            }
        });
        Self {
            shared,
            worker: Some(worker),
        }
    }

    fn stop(&mut self) {
        {
            let (lock, cv) = &*self.shared;
            if let Ok(mut st) = lock.lock() {
                st.running = false;
                st.queue.clear();
                cv.notify_all();
            }
        }
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
    }
}

impl Drop for CeaStreamSender {
    fn drop(&mut self) {
        self.stop();
    }
}

fn current_stream_delay_sec() -> u32 {
    let out = unsafe { obs_frontend_get_streaming_output() };
    if out.is_null() {
        return 0;
    }
    let d = unsafe { obs_output_get_active_delay(out) };
    unsafe { obs_output_release(out) };
    d
}

struct EnumCtx {
    text: CString,
    duration_sec: f64,
    ignore_recording: *mut obs_ffi::obs_output_t,
    sent_primary: bool,
    primary_ptr: *mut obs_ffi::obs_output_t,
}

extern "C" fn enum_outputs_send(param: *mut c_void, output: *mut obs_ffi::obs_output_t) -> bool {
    if param.is_null() || output.is_null() {
        return true;
    }
    let ctx = unsafe { &mut *(param as *mut EnumCtx) };
    if output == ctx.ignore_recording || (ctx.sent_primary && output == ctx.primary_ptr) {
        return true;
    }
    let active = unsafe { obs_output_active(output) };
    if !active {
        return true;
    }
    // Forward to secondary active outputs (e.g., multistream RTMP plugins).
    unsafe {
        obs_output_output_caption_text2(output, ctx.text.as_ptr(), ctx.duration_sec);
    }
    true
}

fn send_cea608_to_active_streams(text: &str, duration_sec: f64) {
    let Ok(c_text) = CString::new(text) else {
        return;
    };
    let primary = unsafe { obs_frontend_get_streaming_output() };
    let recording = unsafe { obs_frontend_get_recording_output() };
    let mut sent_primary = false;
    if !primary.is_null() {
        unsafe { obs_output_output_caption_text2(primary, c_text.as_ptr(), duration_sec) };
        sent_primary = true;
    }
    let mut ctx = EnumCtx {
        text: c_text,
        duration_sec,
        ignore_recording: recording,
        sent_primary,
        primary_ptr: primary,
    };
    unsafe {
        obs_enum_outputs(
            Some(enum_outputs_send),
            (&mut ctx as *mut EnumCtx).cast::<c_void>(),
        );
        if !primary.is_null() {
            obs_output_release(primary);
        }
        if !recording.is_null() {
            obs_output_release(recording);
        }
    }
}

fn send_cea608_to_recording(text: &str, duration_sec: f64) {
    let Ok(c_text) = CString::new(text) else {
        return;
    };
    let rec = unsafe { obs_frontend_get_recording_output() };
    if rec.is_null() {
        return;
    }
    unsafe {
        if obs_output_active(rec) {
            obs_output_output_caption_text2(rec, c_text.as_ptr(), duration_sec);
        }
        obs_output_release(rec);
    }
}

struct SessionWriters {
    stream_logger: Option<TranscriptWriter>,
    recording_logger: Option<TranscriptWriter>,
    live_writer: Option<LiveFileWriter>,
    legacy_lines: VecDeque<String>,
}

struct ActivePipeline {
    running: Arc<AtomicBool>,
    #[allow(dead_code)]
    worker_busy: Arc<AtomicBool>,
    jobs: Arc<(Mutex<JobQueueState>, Condvar)>,
    capture_handles: Vec<ObsCaptureHandle>,
    capture_threads: Vec<JoinHandle<()>>,
    asr_thread: Option<JoinHandle<()>>,
    cea_sender: CeaStreamSender,
    rec_cea_sender: CeaStreamSender,
    writers: Arc<Mutex<SessionWriters>>,
}

impl ActivePipeline {
    fn stop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        {
            let (lock, cv) = &*self.jobs;
            if let Ok(mut st) = lock.lock() {
                st.running = false;
                st.latest_partial = None;
                cv.notify_all();
            }
        }
        for t in self.capture_threads.drain(..) {
            let _ = t.join();
        }
        self.capture_handles.clear();
        if let Some(t) = self.asr_thread.take() {
            let _ = t.join();
        }
        self.cea_sender.stop();
        self.rec_cea_sender.stop();
        if let Ok(mut w) = self.writers.lock() {
            if let Some(ref mut l) = w.stream_logger {
                l.close();
            }
            if let Some(ref mut r) = w.recording_logger {
                r.close();
            }
            if let Some(ref mut lv) = w.live_writer {
                lv.close();
            }
        }
    }
}

impl Drop for ActivePipeline {
    fn drop(&mut self) {
        self.stop();
    }
}

pub struct PreparedApply {
    pub gen: u64,
    pub settings: PluginSettings,
    pub model_path: std::path::PathBuf,
    pub is_para: bool,
}

pub struct SuiteRuntime {
    settings: PluginSettings,
    status: StatusSnapshot,
    sink: EventSink,
    pipeline: Option<ActivePipeline>,
    epoch: Instant,
    is_streaming: Arc<AtomicBool>,
    stream_start_sec: Arc<Mutex<f64>>,
    is_recording: Arc<AtomicBool>,
    rec_start_sec: Arc<Mutex<f64>>,
    download_cancel: Arc<AtomicBool>,
    download_active: Arc<AtomicBool>,
    standby_device: String,
    standby_has_gpu: bool,
    standby_probed: bool,
    apply_gen: u64,
    shutting_down: bool,
}

impl Default for SuiteRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl SuiteRuntime {
    pub fn new() -> Self {
        asr_engine::install_log_handler(obs_ffi::ggml_log_to_obs);
        let standby_device = "Standby — checking GPU…".to_string();
        let initial_status = StatusSnapshot {
            active_backend: "Auto".to_string(),
            active_device: standby_device.clone(),
            gpu_detected: false,
            ..Default::default()
        };
        Self {
            settings: PluginSettings::default(),
            status: initial_status,
            sink: EventSink::empty(),
            pipeline: None,
            epoch: Instant::now(),
            is_streaming: Arc::new(AtomicBool::new(false)),
            stream_start_sec: Arc::new(Mutex::new(0.0)),
            is_recording: Arc::new(AtomicBool::new(false)),
            rec_start_sec: Arc::new(Mutex::new(0.0)),
            download_cancel: Arc::new(AtomicBool::new(false)),
            download_active: Arc::new(AtomicBool::new(false)),
            standby_device,
            standby_has_gpu: false,
            standby_probed: false,
            apply_gen: 0,
            shutting_down: false,
        }
    }

    pub fn probe_standby_unlocked() -> (String, bool) {
        detect_standby_device()
    }

    pub fn apply_probed_standby(&mut self, device: String, has_gpu: bool) {
        self.standby_device = device;
        self.standby_has_gpu = has_gpu;
        self.standby_probed = true;
        if !self.status.model_loaded {
            self.status.active_backend = if has_gpu {
                "GPU (Vulkan)".to_string()
            } else {
                "CPU".to_string()
            };
            self.status.gpu_detected = has_gpu;
            if self.status.active_device.starts_with("Standby") {
                self.status.active_device = self.standby_device.clone();
            }
            self.emit_status();
        }
    }

    pub fn standby_probed(&self) -> bool {
        self.standby_probed
    }

    pub fn apply_gen(&self) -> u64 {
        self.apply_gen
    }

    pub fn is_shutting_down(&self) -> bool {
        self.shutting_down
    }

    pub fn reset_shutdown_flag(&mut self) {
        self.shutting_down = false;
    }

    pub fn begin_shutdown(&mut self) {
        self.shutting_down = true;
        self.apply_gen = self.apply_gen.wrapping_add(1);
        self.cancel_download();
        self.stop();
        self.set_event_sink(EventSink::empty());
    }

    fn standby_status(
        &self,
        state: &str,
        message: String,
        model_downloaded: bool,
        captions_off: bool,
    ) -> StatusSnapshot {
        StatusSnapshot {
            ok: captions_off,
            healthy: false,
            captions_off,
            model_downloaded,
            model_loaded: false,
            active_backend: if self.standby_has_gpu {
                "GPU (Vulkan)".to_string()
            } else {
                "CPU".to_string()
            },
            active_device: self.standby_device.clone(),
            on_gpu: false,
            gpu_detected: self.standby_has_gpu,
            fell_back_to_cpu: false,
            state: state.to_string(),
            message,
            dropped_audio_samples: 0,
        }
    }

    pub fn set_event_sink(&mut self, sink: EventSink) {
        self.sink = sink;
        self.sink.emit(
            EVENT_PREVIEW_ENABLED,
            if self.settings.preview_enabled {
                "1"
            } else {
                "0"
            },
        );
        self.emit_status();
    }

    pub fn settings(&self) -> &PluginSettings {
        &self.settings
    }

    pub fn status(&self) -> &StatusSnapshot {
        &self.status
    }

    pub fn set_persisted_settings(&mut self, s: PluginSettings) {
        self.settings = s.sanitized();
    }

    pub fn stop(&mut self) {
        if let Some(mut p) = self.pipeline.take() {
            p.stop();
        }
        self.sink.emit(EVENT_PARTIAL, "");
        self.sink.emit(EVENT_OVERLAY_TEXT, "");
    }

    pub fn prepare_apply(&mut self, incoming: PluginSettings) -> Result<PreparedApply, StatusSnapshot> {
        if self.shutting_down {
            return Err(self.status.clone());
        }
        self.apply_gen = self.apply_gen.wrapping_add(1);
        let gen = self.apply_gen;

        self.stop();
        self.settings = incoming.sanitized();
        let s = self.settings.clone();

        self.sink.emit(EVENT_CLEAR_PREVIEW, "");
        self.sink.emit(
            EVENT_PREVIEW_ENABLED,
            if s.preview_enabled { "1" } else { "0" },
        );

        if !s.captions_enabled {
            self.status = self.standby_status(
                "Captions paused",
                "Captions are turned off.".to_string(),
                resolve_existing_model_path(&s.model_name).is_some(),
                true,
            );
            self.emit_status();
            return Err(self.status.clone());
        }

        if !is_known_model(&s.model_name) {
            self.status = self.standby_status(
                "Unknown model",
                format!("Unknown model ID: {}", s.model_name),
                false,
                false,
            );
            self.emit_status();
            return Err(self.status.clone());
        }

        let Some(model_path) = resolve_existing_model_path(&s.model_name) else {
            self.status = self.standby_status(
                "Model not downloaded",
                "Download the selected model in Model & Engine, then click Apply.".to_string(),
                false,
                false,
            );
            self.emit_status();
            return Err(self.status.clone());
        };

        if s.audio_source_name.trim().is_empty() {
            self.status = self.standby_status(
                "No source selected",
                "Pick a microphone / audio source on the Audio page, then click Apply.".to_string(),
                true,
                false,
            );
            self.emit_status();
            return Err(self.status.clone());
        }

        self.status = StatusSnapshot {
            ok: true,
            healthy: false,
            captions_off: false,
            model_downloaded: true,
            model_loaded: false,
            active_backend: if self.standby_has_gpu {
                "GPU (Vulkan)".to_string()
            } else {
                "Auto".to_string()
            },
            active_device: "Loading ASR model in background…".to_string(),
            on_gpu: false,
            gpu_detected: self.standby_has_gpu,
            fell_back_to_cpu: false,
            state: "Loading model…".to_string(),
            message: format!("Loading '{}' in background…", s.model_name),
            dropped_audio_samples: 0,
        };
        self.emit_status();

        Ok(PreparedApply {
            gen,
            is_para: is_parakeet_model(&s.model_name),
            settings: s,
            model_path,
        })
    }

    pub fn load_engine_unlocked(prep: &PreparedApply) -> Result<AsrEngine, String> {
        AsrEngine::load(
            &prep.model_path,
            prep.is_para,
            prep.settings.backend,
            prep.settings.cpu_threads,
        )
        .map_err(|e| e.to_string())
    }

    pub fn finish_apply(
        &mut self,
        prep: PreparedApply,
        load_res: Result<AsrEngine, String>,
    ) -> StatusSnapshot {
        if self.shutting_down || self.apply_gen != prep.gen {
            return self.status.clone();
        }
        let s = prep.settings;
        let engine = match load_res {
            Ok(e) => e,
            Err(e) => {
                obs_log(LOG_ERROR, &format!("Model load failed: {e}"));
                self.status = self.standby_status("Model load failed", e, true, false);
                self.emit_status();
                return self.status.clone();
            }
        };
        let report = engine.report().clone();
        if report.on_gpu {
            self.standby_has_gpu = true;
            self.standby_probed = true;
            self.standby_device = format!("Standby — Vulkan GPU ready ({})", report.device_name);
        }

        let Some(primary_cap) = ObsCaptureHandle::attach(&s.audio_source_name) else {
            self.status = StatusSnapshot {
                model_downloaded: true,
                model_loaded: false,
                active_backend: report.active_backend.display_label().to_string(),
                active_device: report.device_name,
                on_gpu: report.on_gpu,
                gpu_detected: self.standby_has_gpu || report.on_gpu,
                fell_back_to_cpu: report.fell_back_to_cpu,
                state: "Source unavailable".to_string(),
                message: format!(
                    "Could not attach to audio source '{}'.",
                    s.audio_source_name
                ),
                ..Default::default()
            };
            self.emit_status();
            return self.status.clone();
        };

        let live_stream = unsafe { obs_frontend_streaming_active() };
        if live_stream {
            if !self.is_streaming.swap(true, Ordering::SeqCst) {
                if let Ok(mut t) = self.stream_start_sec.lock() {
                    *t = self.epoch.elapsed().as_secs_f64();
                }
            }
        } else {
            self.is_streaming.store(false, Ordering::SeqCst);
        }
        self.sink
            .emit(EVENT_ACTIVE_CHANGED, if live_stream { "1" } else { "0" });

        let live_rec = unsafe { obs_ffi::obs_frontend_recording_active() };
        if live_rec {
            if !self.is_recording.swap(true, Ordering::SeqCst) {
                if let Ok(mut t) = self.rec_start_sec.lock() {
                    *t = self.epoch.elapsed().as_secs_f64();
                }
            }
        } else {
            self.is_recording.store(false, Ordering::SeqCst);
        }

        let mut writers_state = SessionWriters {
            stream_logger: None,
            recording_logger: None,
            live_writer: None,
            legacy_lines: VecDeque::with_capacity(5),
        };
        if s.transcript_enabled && !s.transcript_folder.trim().is_empty() {
            let folder = Path::new(s.transcript_folder.trim());
            match TranscriptWriter::open_timestamped(folder, "captions", s.transcript_format) {
                Ok(w) => writers_state.stream_logger = Some(w),
                Err(e) => obs_log(LOG_WARNING, &format!("Transcript open failed: {e}")),
            }
            if live_rec {
                match TranscriptWriter::open_timestamped(folder, "recording", s.transcript_format) {
                    Ok(w) => writers_state.recording_logger = Some(w),
                    Err(e) => obs_log(
                        LOG_WARNING,
                        &format!("Recording transcript open failed: {e}"),
                    ),
                }
            }
        }
        if s.live_txt_enabled && !s.live_txt_path.trim().is_empty() {
            match LiveFileWriter::open(
                Path::new(s.live_txt_path.trim()),
                s.live_txt_mode,
                s.live_txt_lines as usize,
            ) {
                Ok(w) => writers_state.live_writer = Some(w),
                Err(e) => obs_log(LOG_WARNING, &format!("Live TXT open failed: {e}")),
            }
        }
        let writers = Arc::new(Mutex::new(writers_state));

        let cea_sender = CeaStreamSender::new(CeaTarget::ActiveStreams);
        let rec_cea_sender = CeaStreamSender::new(CeaTarget::Recording);

        let running = Arc::new(AtomicBool::new(true));
        let worker_busy = Arc::new(AtomicBool::new(false));
        let jobs = Arc::new((
            Mutex::new(JobQueueState {
                finals: VecDeque::with_capacity(4),
                latest_partial: None,
                running: true,
            }),
            Condvar::new(),
        ));

        // Spawn shared ASR worker thread (finals always take priority over partials).
        let asr_jobs = Arc::clone(&jobs);
        let asr_busy = Arc::clone(&worker_busy);
        let asr_writers = Arc::clone(&writers);
        let asr_settings = s.clone();
        let asr_sink = self.sink;
        let cea_shared = Arc::clone(&cea_sender.shared);
        let rec_cea_shared = Arc::clone(&rec_cea_sender.shared);
        let asr_yt_url = if s.youtube_enabled {
            s.youtube_url.trim().to_string()
        } else {
            String::new()
        };
        let asr_yt_client = YouTubeIngestClient::new();
        if !asr_yt_url.is_empty() {
            asr_yt_client.set_url(asr_yt_url);
        }

        let asr_thread = thread::spawn(move || {
            let mut engine = engine;
            let mut yt = asr_yt_client;
            let mut text_proc = TextProcessor::new(
                asr_settings.word_filters.clone(),
                &asr_settings.vocabulary,
                asr_settings.profanity.clone(),
                asr_settings.text_case,
            );
            let prompt = if engine.is_parakeet() {
                String::new()
            } else {
                text_proc.build_whisper_prompt()
            };
            let mut stabilizer = PartialStabilizer::default();
            let has_aux = asr_settings
                .aux_sources
                .iter()
                .any(|a| a.enabled && !a.source_name.trim().is_empty());

            loop {
                enum NextWork {
                    Final(TranscribeJob),
                    Partial(PartialJob),
                    Stop,
                }
                let next = {
                    let (lock, cv) = &*asr_jobs;
                    let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
                    while st.finals.is_empty() && st.latest_partial.is_none() && st.running {
                        st = cv.wait(st).unwrap_or_else(|e| e.into_inner());
                    }
                    if let Some(job) = st.finals.pop_front() {
                        NextWork::Final(job)
                    } else if let Some(part) = st.latest_partial.take() {
                        NextWork::Partial(part)
                    } else if !st.running {
                        NextWork::Stop
                    } else {
                        continue;
                    }
                };

                match next {
                    NextWork::Stop => break,
                    NextWork::Partial(part) => {
                        asr_busy.store(true, Ordering::Relaxed);
                        let opts = TranscribeOptions {
                            language: &asr_settings.language,
                            initial_prompt: &prompt,
                            suppress_nst: !asr_settings.show_nst,
                            translate_to_en: asr_settings.translate_to_english,
                            no_speech_thold: asr_settings.no_speech_thold,
                            n_threads: asr_settings.cpu_threads,
                        };
                        if let Ok(res) = engine.transcribe(&part.audio, &opts) {
                            if !res.rejected && !res.text.is_empty() {
                                let stable = stabilizer.update(&res.text);
                                let filtered = text_proc.apply(&stable);
                                if !filtered.is_empty() {
                                    let labeled = format_label(
                                        &part.label,
                                        has_aux,
                                        &asr_settings.primary_label,
                                        &asr_settings.audio_source_name,
                                        &filtered,
                                    );
                                    if asr_settings.preview_enabled {
                                        asr_sink.emit(EVENT_PARTIAL, &labeled);
                                    }
                                    if asr_settings.overlay_source_enabled {
                                        asr_sink.emit(EVENT_OVERLAY_TEXT, &labeled);
                                    }
                                }
                            }
                        }
                        asr_busy.store(false, Ordering::Relaxed);
                    }
                    NextWork::Final(job) => {
                        asr_busy.store(true, Ordering::Relaxed);
                        stabilizer.reset();
                        let opts = TranscribeOptions {
                            language: &asr_settings.language,
                            initial_prompt: &prompt,
                            suppress_nst: !asr_settings.show_nst,
                            translate_to_en: asr_settings.translate_to_english,
                            no_speech_thold: asr_settings.no_speech_thold,
                            n_threads: asr_settings.cpu_threads,
                        };
                        if let Ok(res) = engine.transcribe(&job.audio, &opts) {
                            if !res.rejected && !res.text.is_empty() {
                                let filtered = text_proc.apply(&res.text);
                                if !filtered.is_empty() {
                                    let labeled = format_label(
                                        &job.label,
                                        has_aux,
                                        &asr_settings.primary_label,
                                        &asr_settings.audio_source_name,
                                        &filtered,
                                    );
                                    // Clear active partial lines on commit and dispatch independently.
                                    asr_sink.emit(EVENT_PARTIAL, "");
                                    if asr_settings.preview_enabled {
                                        asr_sink.emit(EVENT_CAPTION, &labeled);
                                    }
                                    asr_sink.emit(EVENT_OVERLAY_TEXT, "");
                                    if asr_settings.overlay_source_enabled {
                                        asr_sink.emit(EVENT_OVERLAY_COMMITTED, &labeled);
                                    }
                                    if asr_settings.stream_enabled {
                                        enqueue_cea_shared(
                                            &cea_shared,
                                            &labeled,
                                            asr_settings.cea608_lines as usize,
                                            asr_settings.cea608_max_linger_sec,
                                            true,
                                        );
                                    }
                                    if asr_settings.recording_captions_enabled {
                                        enqueue_cea_shared(
                                            &rec_cea_shared,
                                            &labeled,
                                            asr_settings.cea608_lines as usize,
                                            asr_settings.cea608_max_linger_sec,
                                            false,
                                        );
                                    }
                                    // Always emit inter-plugin signal for multistream plugins.
                                    let sig_json = serde_json::json!({
                                        "text": labeled,
                                        "display_seconds": asr_settings.cea608_max_linger_sec
                                    })
                                    .to_string();
                                    asr_sink.emit(EVENT_STREAM_SIGNAL, &sig_json);

                                    if asr_settings.youtube_enabled {
                                        yt.enqueue(&labeled);
                                    }

                                    if let Ok(mut w) = asr_writers.lock() {
                                        let start = if job.has_stream_time {
                                            job.stream_start_sec
                                        } else {
                                            job.start_sec
                                        };
                                        let end = if job.has_stream_time {
                                            job.stream_end_sec
                                        } else {
                                            job.end_sec
                                        };
                                        if let Some(ref mut logger) = w.stream_logger {
                                            logger.append(&labeled, start, end);
                                        }
                                        if job.has_rec_time {
                                            if let Some(ref mut rl) = w.recording_logger {
                                                rl.append(
                                                    &labeled,
                                                    job.rec_start_sec,
                                                    job.rec_end_sec,
                                                );
                                            }
                                        }
                                        if let Some(ref mut lv) = w.live_writer {
                                            lv.append_line(&labeled);
                                        }
                                        if asr_settings.legacy_text_enabled
                                            && !asr_settings.overlay_source_name.is_empty()
                                        {
                                            w.legacy_lines.push_back(labeled.clone());
                                            while w.legacy_lines.len()
                                                > asr_settings.overlay_lines as usize
                                            {
                                                w.legacy_lines.pop_front();
                                            }
                                            let combined = w
                                                .legacy_lines
                                                .iter()
                                                .map(String::as_str)
                                                .collect::<Vec<_>>()
                                                .join("\n");
                                            let json = serde_json::json!({
                                                "source_name": asr_settings.overlay_source_name,
                                                "text": combined
                                            })
                                            .to_string();
                                            asr_sink.emit(EVENT_LEGACY_TEXT, &json);
                                        }
                                    }
                                }
                            }
                        }
                        asr_busy.store(false, Ordering::Relaxed);
                    }
                }
            }
            yt.stop();
        });

        let mut capture_handles = vec![primary_cap];
        let mut capture_threads = Vec::new();

        // Spawn primary VAD/segmenter thread.
        capture_threads.push(spawn_capture_thread(
            &capture_handles[0],
            s.audio_source_name.clone(),
            String::new(),
            s.clone(),
            Arc::clone(&running),
            Arc::clone(&worker_busy),
            Arc::clone(&jobs),
            self.epoch,
            Arc::clone(&self.is_streaming),
            Arc::clone(&self.stream_start_sec),
            Arc::clone(&self.is_recording),
            Arc::clone(&self.rec_start_sec),
            self.sink,
        ));

        // Optional aux sources (up to 3).
        for aux in s.aux_sources.iter().take(3) {
            if !aux.enabled || aux.source_name.trim().is_empty() {
                continue;
            }
            if let Some(h) = ObsCaptureHandle::attach(aux.source_name.trim()) {
                let th = spawn_capture_thread(
                    &h,
                    aux.source_name.trim().to_string(),
                    aux.label.trim().to_string(),
                    s.clone(),
                    Arc::clone(&running),
                    Arc::clone(&worker_busy),
                    Arc::clone(&jobs),
                    self.epoch,
                    Arc::clone(&self.is_streaming),
                    Arc::clone(&self.stream_start_sec),
                    Arc::clone(&self.is_recording),
                    Arc::clone(&self.rec_start_sec),
                    self.sink,
                );
                capture_handles.push(h);
                capture_threads.push(th);
            } else {
                obs_log(
                    LOG_WARNING,
                    &format!("Aux source '{}' unavailable; skipping.", aux.source_name),
                );
            }
        }

        self.pipeline = Some(ActivePipeline {
            running,
            worker_busy,
            jobs,
            capture_handles,
            capture_threads,
            asr_thread: Some(asr_thread),
            cea_sender,
            rec_cea_sender,
            writers,
        });

        let device_desc = if report.on_gpu {
            format!(
                "{} — {}",
                report.active_backend.display_label(),
                report.device_name
            )
        } else if report.fell_back_to_cpu {
            "CPU (GPU fallback)".to_string()
        } else {
            "CPU".to_string()
        };
        let state_label = if report.on_gpu {
            format!("Ready · {}", report.active_backend.display_label())
        } else {
            "Ready · CPU".to_string()
        };
        self.status = StatusSnapshot {
            ok: true,
            healthy: true,
            captions_off: false,
            model_downloaded: true,
            model_loaded: true,
            active_backend: report.active_backend.display_label().to_string(),
            active_device: device_desc.clone(),
            on_gpu: report.on_gpu,
            gpu_detected: self.standby_has_gpu || report.on_gpu,
            fell_back_to_cpu: report.fell_back_to_cpu,
            state: state_label,
            message: format!(
                "Listening on '{}' using {device_desc}.",
                s.audio_source_name
            ),
            dropped_audio_samples: 0,
        };
        self.emit_status();
        self.status.clone()
    }

    pub fn apply(&mut self, incoming: PluginSettings) -> StatusSnapshot {
        let prep = match self.prepare_apply(incoming) {
            Ok(p) => p,
            Err(st) => return st,
        };
        let res = Self::load_engine_unlocked(&prep);
        self.finish_apply(prep, res)
    }

    pub fn on_stream_started(&mut self) {
        self.is_streaming.store(true, Ordering::SeqCst);
        if let Ok(mut t) = self.stream_start_sec.lock() {
            *t = self.epoch.elapsed().as_secs_f64();
        }
        self.sink.emit(EVENT_ACTIVE_CHANGED, "1");
    }

    pub fn on_stream_stopped(&mut self) {
        self.is_streaming.store(false, Ordering::SeqCst);
        self.sink.emit(EVENT_ACTIVE_CHANGED, "0");
    }

    pub fn on_recording_started(&mut self) {
        self.is_recording.store(true, Ordering::SeqCst);
        if let Ok(mut t) = self.rec_start_sec.lock() {
            *t = self.epoch.elapsed().as_secs_f64();
        }
        if self.settings.transcript_enabled && !self.settings.transcript_folder.trim().is_empty() {
            if let Some(ref p) = self.pipeline {
                if let Ok(mut w) = p.writers.lock() {
                    if let Ok(rw) = TranscriptWriter::open_timestamped(
                        Path::new(self.settings.transcript_folder.trim()),
                        "recording",
                        self.settings.transcript_format,
                    ) {
                        w.recording_logger = Some(rw);
                    }
                }
            }
        }
    }

    pub fn on_recording_stopped(&mut self) {
        self.is_recording.store(false, Ordering::SeqCst);
        if let Some(ref p) = self.pipeline {
            if let Ok(mut w) = p.writers.lock() {
                if let Some(mut rl) = w.recording_logger.take() {
                    rl.close();
                }
            }
        }
    }

    pub fn start_model_download(&mut self, model_id: String, force: bool) -> bool {
        if self.download_active.swap(true, Ordering::SeqCst) {
            return false;
        }
        self.download_cancel.store(false, Ordering::SeqCst);
        let cancel = Arc::clone(&self.download_cancel);
        let active = Arc::clone(&self.download_active);
        let sink = self.sink;

        thread::spawn(move || {
            let res = captions_core::download_model(&model_id, force, cancel, |prog| {
                let pct = if prog.total_bytes > 0 {
                    (prog.downloaded_bytes as f64 / prog.total_bytes as f64) * 100.0
                } else {
                    0.0
                };
                let json = serde_json::json!({
                    "model_id": prog.model_id,
                    "active": true,
                    "done": false,
                    "ok": true,
                    "progress": pct,
                    "speed_mbps": prog.speed_mbps,
                    "downloaded_mb": prog.downloaded_bytes as f64 / (1024.0 * 1024.0),
                    "total_mb": prog.total_bytes as f64 / (1024.0 * 1024.0),
                    "message": prog.message
                })
                .to_string();
                sink.emit(EVENT_DOWNLOAD, &json);
            });
            active.store(false, Ordering::SeqCst);
            let done_json = match res {
                Ok(_) => serde_json::json!({
                    "model_id": model_id,
                    "active": false,
                    "done": true,
                    "ok": true,
                    "progress": 100.0,
                    "speed_mbps": 0.0,
                    "message": "Downloaded."
                }),
                Err(e) => serde_json::json!({
                    "model_id": model_id,
                    "active": false,
                    "done": true,
                    "ok": false,
                    "progress": 0.0,
                    "speed_mbps": 0.0,
                    "message": e
                }),
            }
            .to_string();
            sink.emit(EVENT_DOWNLOAD, &done_json);
        });
        true
    }

    pub fn cancel_download(&self) {
        self.download_cancel.store(true, Ordering::SeqCst);
    }

    fn emit_status(&self) {
        if let Ok(json) = serde_json::to_string(&self.status) {
            self.sink.emit(EVENT_STATUS, &json);
        }
    }
}

fn enqueue_cea_shared(
    shared: &Arc<(Mutex<CeaSenderState>, Condvar)>,
    text: &str,
    lines: usize,
    max_linger_sec: f64,
    use_stream_delay: bool,
) {
    let active = if use_stream_delay {
        unsafe { obs_frontend_streaming_active() }
    } else {
        unsafe { obs_ffi::obs_frontend_recording_active() }
    };
    if !active {
        return;
    }
    let packets = chunk_for_cea608(text, lines, 32, max_linger_sec);
    if packets.is_empty() {
        return;
    }
    let delay_sec = if use_stream_delay {
        current_stream_delay_sec()
    } else {
        0
    };
    let base_time = Instant::now() + Duration::from_secs(delay_sec as u64);
    let (lock, cv) = &**shared;
    if let Ok(mut st) = lock.lock() {
        let mut cursor = base_time;
        if let Some(last) = st.queue.back() {
            let tail_end = last.target_send_at + Duration::from_secs_f64(last.duration_sec * 0.85);
            if tail_end > cursor {
                cursor = tail_end;
            }
        }
        for pkt in packets {
            if st.queue.len() >= 32 {
                st.queue.pop_front();
            }
            let dur = pkt.duration_sec;
            st.queue.push_back(CeaSenderItem {
                text: pkt.text,
                duration_sec: dur,
                target_send_at: cursor,
            });
            cursor += Duration::from_secs_f64((dur * 0.85).max(1.2));
        }
        cv.notify_one();
    }
}

fn format_label(
    job_label: &str,
    has_aux: bool,
    primary_label: &str,
    primary_source: &str,
    text: &str,
) -> String {
    let effective = if !job_label.is_empty() {
        job_label
    } else if has_aux {
        if primary_label.is_empty() {
            primary_source
        } else {
            primary_label
        }
    } else {
        ""
    };
    if effective.is_empty() {
        text.to_string()
    } else {
        format!("{effective}: {text}")
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_capture_thread(
    cap: &ObsCaptureHandle,
    source_name: String,
    label: String,
    settings: PluginSettings,
    running: Arc<AtomicBool>,
    worker_busy: Arc<AtomicBool>,
    jobs: Arc<(Mutex<JobQueueState>, Condvar)>,
    epoch: Instant,
    is_streaming: Arc<AtomicBool>,
    stream_start_sec: Arc<Mutex<f64>>,
    is_recording: Arc<AtomicBool>,
    rec_start_sec: Arc<Mutex<f64>>,
    sink: EventSink,
) -> JoinHandle<()> {
    let ring = Arc::clone(&cap.ctx.ring);
    thread::spawn(move || {
        let mut vad = VadDetector::new(settings.vad_sensitivity);
        let seg_cfg = SegmenterConfig::for_speed(settings.response_speed, settings.live_partials);
        let mut seg = SpeechSegmenter::new(seg_cfg);
        let mut frame = [0.0f32; FRAME_SAMPLES];
        let mut last_gate_check = Instant::now();
        let mut gate_open =
            check_gate_open(&source_name, settings.gate_mode, &settings.mute_source_name);

        while running.load(Ordering::Relaxed) {
            // Re-check mute/scene-active on a monotonic timer BEFORE checking empty ring,
            // so muting mid-sentence resets partial/segment state even with zero new audio.
            if last_gate_check.elapsed() >= Duration::from_millis(100) {
                last_gate_check = Instant::now();
                let next_open =
                    check_gate_open(&source_name, settings.gate_mode, &settings.mute_source_name);
                if gate_open && !next_open {
                    ring.clear_consumer();
                    seg.reset();
                    vad.reset();
                    sink.emit(EVENT_PARTIAL, "");
                    sink.emit(EVENT_OVERLAY_TEXT, "");
                }
                gate_open = next_open;
            }
            if !gate_open {
                ring.clear_consumer();
                thread::sleep(Duration::from_millis(16));
                continue;
            }

            if !ring.pop_exact(&mut frame) {
                thread::sleep(Duration::from_millis(8));
                continue;
            }

            let now_sec = epoch.elapsed().as_secs_f64();
            let (is_speech, prob) = vad.evaluate(&frame);
            let allow_partial = !worker_busy.load(Ordering::Relaxed);

            if let Some(ev) = seg.push_frame(&frame, is_speech, prob, true, now_sec, allow_partial)
            {
                let (lock, cv) = &*jobs;
                if let Ok(mut st) = lock.lock() {
                    match ev {
                        SegmentEvent::Partial { audio, .. } => {
                            if st.finals.is_empty() {
                                st.latest_partial = Some(PartialJob {
                                    audio,
                                    label: label.clone(),
                                });
                                cv.notify_one();
                            }
                        }
                        SegmentEvent::Final {
                            audio,
                            start_sec,
                            end_sec,
                        } => {
                            let has_s = is_streaming.load(Ordering::Relaxed);
                            let s0 = if has_s {
                                *stream_start_sec.lock().unwrap_or_else(|e| e.into_inner())
                            } else {
                                0.0
                            };
                            let has_r = is_recording.load(Ordering::Relaxed);
                            let r0 = if has_r {
                                *rec_start_sec.lock().unwrap_or_else(|e| e.into_inner())
                            } else {
                                0.0
                            };
                            if st.finals.len() >= 3 {
                                st.finals.pop_front();
                                obs_log(
                                    LOG_WARNING,
                                    "Transcription queue full; dropped oldest segment to stay live.",
                                );
                            }
                            st.finals.push_back(TranscribeJob {
                                audio,
                                label: label.clone(),
                                start_sec,
                                end_sec,
                                stream_start_sec: (start_sec - s0).max(0.0),
                                stream_end_sec: (end_sec - s0).max(0.0),
                                rec_start_sec: (start_sec - r0).max(0.0),
                                rec_end_sec: (end_sec - r0).max(0.0),
                                has_stream_time: has_s,
                                has_rec_time: has_r,
                            });
                            cv.notify_one();
                        }
                    }
                }
            }
            let _ = FRAME_SEC;
        }
    })
}

#[allow(dead_code)]
fn _unused_types(_: BackendPreference, _: ActiveBackend) {}
