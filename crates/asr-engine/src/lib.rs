pub mod sanity;

use serde::{Deserialize, Serialize};
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_float, c_int, c_void};
use std::path::Path;
use std::sync::{Mutex, Once};

pub use sanity::{
    is_hallucination, is_repetitive_artifact, normalize_caption_text, PartialStabilizer,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum BackendPreference {
    #[default]
    Auto,
    Vulkan,
    Cpu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActiveBackend {
    Cpu,
    Vulkan,
    Cuda,
}

impl ActiveBackend {
    pub fn display_label(self) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            Self::Vulkan => "GPU (Vulkan)",
            Self::Cuda => "GPU (CUDA)",
        }
    }

    fn from_raw(v: c_int) -> Self {
        match v {
            1 => Self::Vulkan,
            2 => Self::Cuda,
            _ => Self::Cpu,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceSummary {
    pub backend: ActiveBackend,
    pub gpu_index: i32,
    pub integrated: bool,
    pub free_vram_mb: u64,
    pub total_vram_mb: u64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoadReport {
    pub active_backend: ActiveBackend,
    pub on_gpu: bool,
    pub fell_back_to_cpu: bool,
    pub vram_delta_mb: i64,
    pub device_name: String,
}

#[derive(Debug, Clone)]
pub struct TranscribeOptions<'a> {
    pub language: &'a str,
    pub initial_prompt: &'a str,
    pub suppress_nst: bool,
    pub translate_to_en: bool,
    pub no_speech_thold: f32,
    pub n_threads: i32,
}

#[derive(Debug, Clone)]
pub struct TranscribeResult {
    pub text: String,
    pub avg_prob: f32,
    pub max_no_speech_prob: f32,
    pub rejected: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum AsrError {
    #[error("invalid UTF-8 or interior NUL in path/string")]
    InvalidString,
    #[error("model load failed: {0}")]
    LoadFailed(String),
    #[error("transcription failed (code {0})")]
    TranscribeFailed(i32),
}

#[repr(C)]
struct AsrHandle {
    _private: [u8; 0],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RawDeviceInfo {
    backend: c_int,
    gpu_index: c_int,
    integrated: c_int,
    free_vram: u64,
    total_vram: u64,
    name: [c_char; 128],
}

impl Default for RawDeviceInfo {
    fn default() -> Self {
        Self {
            backend: 0,
            gpu_index: 0,
            integrated: 0,
            free_vram: 0,
            total_vram: 0,
            name: [0; 128],
        }
    }
}

#[repr(C)]
struct RawLoadReport {
    ok: c_int,
    active_backend: c_int,
    on_gpu: c_int,
    fell_back_to_cpu: c_int,
    vram_delta_bytes: i64,
    device_name: [c_char; 128],
    error: [c_char; 256],
}

impl Default for RawLoadReport {
    fn default() -> Self {
        Self {
            ok: 0,
            active_backend: 0,
            on_gpu: 0,
            fell_back_to_cpu: 0,
            vram_delta_bytes: 0,
            device_name: [0; 128],
            error: [0; 256],
        }
    }
}

type LogCb = extern "C" fn(level: c_int, message: *const c_char);
type SegCb = extern "C" fn(
    text_utf8: *const c_char,
    avg_token_prob: c_float,
    no_speech_prob: c_float,
    user_data: *mut c_void,
);

#[cfg(not(test))]
extern "C" {
    fn asr_install_log_callback(cb: Option<LogCb>);
    fn asr_vulkan_compiled() -> c_int;
    fn asr_vulkan_runtime_present() -> c_int;
    fn asr_probe_devices(out_devices: *mut RawDeviceInfo, max_devices: c_int) -> c_int;
    fn asr_load_model(
        model_path_utf8: *const c_char,
        is_parakeet: c_int,
        use_gpu: c_int,
        gpu_device: c_int,
        allow_cpu_fallback: c_int,
        n_threads: c_int,
        out_report: *mut RawLoadReport,
    ) -> *mut AsrHandle;
    fn asr_transcribe(
        handle: *mut AsrHandle,
        samples: *const c_float,
        n_samples: c_int,
        language_utf8: *const c_char,
        initial_prompt_utf8: *const c_char,
        suppress_nst: c_int,
        translate_to_en: c_int,
        no_speech_thold: c_float,
        n_threads: c_int,
        on_segment: SegCb,
        user_data: *mut c_void,
    ) -> c_int;
    fn asr_free_model(handle: *mut AsrHandle);
}

#[cfg(test)]
use stub_bridge::*;

type LogHandlerFn = fn(i32, &str);
static LOG_BRIDGE_INIT: Once = Once::new();
static LOG_HANDLER: Mutex<Option<LogHandlerFn>> = Mutex::new(None);

extern "C" fn log_trampoline(level: c_int, msg: *const c_char) {
    if msg.is_null() {
        return;
    }
    let text = unsafe { CStr::from_ptr(msg) }.to_string_lossy();
    if let Ok(guard) = LOG_HANDLER.lock() {
        if let Some(cb) = *guard {
            cb(level, &text);
        }
    }
}

pub fn install_log_handler(cb: fn(i32, &str)) {
    if let Ok(mut guard) = LOG_HANDLER.lock() {
        *guard = Some(cb);
    }
    LOG_BRIDGE_INIT.call_once(|| unsafe {
        asr_install_log_callback(Some(log_trampoline));
    });
}

pub fn vulkan_compiled() -> bool {
    unsafe { asr_vulkan_compiled() != 0 }
}

pub fn vulkan_runtime_present() -> bool {
    unsafe { asr_vulkan_runtime_present() != 0 }
}

pub fn probe_devices() -> Vec<DeviceSummary> {
    let mut raw = [RawDeviceInfo::default(); 8];
    let n = unsafe { asr_probe_devices(raw.as_mut_ptr(), raw.len() as c_int) };
    if n <= 0 {
        return Vec::new();
    }
    raw[..n as usize]
        .iter()
        .map(|d| {
            let name = unsafe { CStr::from_ptr(d.name.as_ptr()) }
                .to_string_lossy()
                .into_owned();
            DeviceSummary {
                backend: ActiveBackend::from_raw(d.backend),
                gpu_index: d.gpu_index,
                integrated: d.integrated != 0,
                free_vram_mb: d.free_vram >> 20,
                total_vram_mb: d.total_vram >> 20,
                name,
            }
        })
        .collect()
}

pub fn choose_best_gpu(devices: &[DeviceSummary], pref: BackendPreference) -> Option<i32> {
    if pref == BackendPreference::Cpu || devices.is_empty() {
        return None;
    }
    devices
        .iter()
        .filter(|d| match pref {
            BackendPreference::Auto => true,
            BackendPreference::Vulkan => d.backend == ActiveBackend::Vulkan,
            BackendPreference::Cpu => false,
        })
        .max_by_key(|d| {
            let base = if d.integrated { 10 } else { 20 };
            let backend_bonus = match d.backend {
                ActiveBackend::Cuda => 200,
                ActiveBackend::Vulkan => 150,
                ActiveBackend::Cpu => 0,
            };
            (base + backend_bonus, d.total_vram_mb)
        })
        .map(|d| d.gpu_index)
}

struct SegmentCollector {
    segments: Vec<(String, f32, f32)>,
}

extern "C" fn segment_trampoline(
    text_utf8: *const c_char,
    avg_prob: c_float,
    no_speech_prob: c_float,
    user_data: *mut c_void,
) {
    if text_utf8.is_null() || user_data.is_null() {
        return;
    }
    let text = unsafe { CStr::from_ptr(text_utf8) }
        .to_string_lossy()
        .into_owned();
    let collector = unsafe { &mut *(user_data as *mut SegmentCollector) };
    collector.segments.push((text, avg_prob, no_speech_prob));
}

pub struct AsrEngine {
    handle: *mut AsrHandle,
    is_parakeet: bool,
    report: LoadReport,
}

unsafe impl Send for AsrEngine {}

impl Drop for AsrEngine {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe { asr_free_model(self.handle) };
            self.handle = std::ptr::null_mut();
        }
    }
}

impl AsrEngine {
    pub fn load(
        model_path: &Path,
        is_parakeet: bool,
        backend_pref: BackendPreference,
        n_threads: i32,
    ) -> Result<Self, AsrError> {
        let path_str = model_path.to_str().ok_or(AsrError::InvalidString)?;
        let c_path = CString::new(path_str).map_err(|_| AsrError::InvalidString)?;

        let devices = if backend_pref == BackendPreference::Cpu {
            Vec::new()
        } else {
            probe_devices()
        };
        let gpu_idx = choose_best_gpu(&devices, backend_pref);
        let use_gpu = if gpu_idx.is_some() { 1 } else { 0 };
        let allow_fallback = if backend_pref == BackendPreference::Auto {
            1
        } else {
            0
        };

        let mut raw_report = RawLoadReport::default();
        let handle = unsafe {
            asr_load_model(
                c_path.as_ptr(),
                if is_parakeet { 1 } else { 0 },
                use_gpu,
                gpu_idx.unwrap_or(0),
                allow_fallback,
                n_threads.max(1),
                &mut raw_report,
            )
        };
        if handle.is_null() || raw_report.ok == 0 {
            let err = unsafe { CStr::from_ptr(raw_report.error.as_ptr()) }
                .to_string_lossy()
                .into_owned();
            return Err(AsrError::LoadFailed(if err.is_empty() {
                "unknown error".to_string()
            } else {
                err
            }));
        }

        let device_name = unsafe { CStr::from_ptr(raw_report.device_name.as_ptr()) }
            .to_string_lossy()
            .into_owned();
        let report = LoadReport {
            active_backend: ActiveBackend::from_raw(raw_report.active_backend),
            on_gpu: raw_report.on_gpu != 0,
            fell_back_to_cpu: raw_report.fell_back_to_cpu != 0,
            vram_delta_mb: raw_report.vram_delta_bytes >> 20,
            device_name,
        };

        Ok(Self {
            handle,
            is_parakeet,
            report,
        })
    }

    pub fn report(&self) -> &LoadReport {
        &self.report
    }

    pub fn is_parakeet(&self) -> bool {
        self.is_parakeet
    }

    pub fn transcribe(
        &mut self,
        samples: &[f32],
        opts: &TranscribeOptions<'_>,
    ) -> Result<TranscribeResult, AsrError> {
        if samples.is_empty() {
            return Ok(TranscribeResult {
                text: String::new(),
                avg_prob: 0.0,
                max_no_speech_prob: 1.0,
                rejected: true,
            });
        }

        let c_lang = CString::new(opts.language).map_err(|_| AsrError::InvalidString)?;
        let c_prompt = CString::new(opts.initial_prompt).map_err(|_| AsrError::InvalidString)?;
        let mut collector = SegmentCollector {
            segments: Vec::new(),
        };

        let rc = unsafe {
            asr_transcribe(
                self.handle,
                samples.as_ptr(),
                samples.len() as c_int,
                c_lang.as_ptr(),
                c_prompt.as_ptr(),
                if opts.suppress_nst { 1 } else { 0 },
                if opts.translate_to_en { 1 } else { 0 },
                opts.no_speech_thold,
                opts.n_threads.max(1),
                segment_trampoline,
                (&mut collector as *mut SegmentCollector).cast::<c_void>(),
            )
        };
        if rc < 0 {
            return Err(AsrError::TranscribeFailed(rc));
        }

        let mut combined = String::new();
        let mut total_prob = 0.0f32;
        let mut count = 0usize;
        let mut max_nsp = 0.0f32;

        for (seg_text, avg_p, nsp) in collector.segments {
            if is_hallucination(&seg_text, avg_p, nsp, opts.suppress_nst) {
                continue;
            }
            combined.push_str(&seg_text);
            total_prob += avg_p;
            count += 1;
            max_nsp = max_nsp.max(nsp);
        }

        let avg_prob = if count > 0 {
            total_prob / count as f32
        } else {
            0.0
        };
        let rejected = combined.trim().is_empty()
            || is_hallucination(&combined, avg_prob, max_nsp, opts.suppress_nst);
        if rejected {
            return Ok(TranscribeResult {
                text: String::new(),
                avg_prob,
                max_no_speech_prob: max_nsp,
                rejected: true,
            });
        }

        Ok(TranscribeResult {
            text: normalize_caption_text(&combined),
            avg_prob,
            max_no_speech_prob: max_nsp,
            rejected: false,
        })
    }
}

#[cfg(test)]
#[allow(dead_code, unused_variables, clippy::too_many_arguments)]
mod stub_bridge {
    use super::*;
    pub unsafe fn asr_install_log_callback(_cb: Option<LogCb>) {}
    pub unsafe fn asr_vulkan_compiled() -> c_int {
        0
    }
    pub unsafe fn asr_vulkan_runtime_present() -> c_int {
        0
    }
    pub unsafe fn asr_probe_devices(_out: *mut RawDeviceInfo, _max: c_int) -> c_int {
        0
    }
    pub unsafe fn asr_load_model(
        _path: *const c_char,
        _is_parakeet: c_int,
        _use_gpu: c_int,
        _gpu_device: c_int,
        _allow_fallback: c_int,
        _n_threads: c_int,
        out: *mut RawLoadReport,
    ) -> *mut AsrHandle {
        if !out.is_null() {
            (*out).ok = 0;
        }
        std::ptr::null_mut()
    }
    pub unsafe fn asr_transcribe(
        _h: *mut AsrHandle,
        _samples: *const c_float,
        _n: c_int,
        _lang: *const c_char,
        _prompt: *const c_char,
        _suppress_nst: c_int,
        _translate: c_int,
        _thold: c_float,
        _threads: c_int,
        _cb: SegCb,
        _ud: *mut c_void,
    ) -> c_int {
        -1
    }
    pub unsafe fn asr_free_model(_h: *mut AsrHandle) {}
}
