#![allow(non_camel_case_types, dead_code)]

use std::os::raw::{c_char, c_double, c_float, c_int, c_void};

pub const LOG_ERROR: c_int = 100;
pub const LOG_WARNING: c_int = 200;
pub const LOG_INFO: c_int = 300;
pub const LOG_DEBUG: c_int = 400;

pub const MAX_AV_PLANES: usize = 8;

#[repr(C)]
pub struct obs_source {
    _private: [u8; 0],
}
pub type obs_source_t = obs_source;

#[repr(C)]
pub struct obs_output {
    _private: [u8; 0],
}
pub type obs_output_t = obs_output;

#[repr(C)]
pub struct obs_audio_info {
    pub samples_per_sec: u32,
    pub speakers: c_int,
}

#[repr(C)]
pub struct audio_data {
    pub data: [*mut u8; MAX_AV_PLANES],
    pub frames: u32,
    pub timestamp: u64,
}

pub type obs_source_audio_capture_t = Option<
    extern "C" fn(
        param: *mut c_void,
        source: *mut obs_source_t,
        audio: *const audio_data,
        muted: bool,
    ),
>;

pub type obs_enum_outputs_cb_t =
    Option<extern "C" fn(param: *mut c_void, output: *mut obs_output_t) -> bool>;

#[link(name = "obs")]
extern "C" {
    pub fn blog(log_level: c_int, format: *const c_char, ...);
    pub fn obs_get_source_by_name(name: *const c_char) -> *mut obs_source_t;
    pub fn obs_source_release(source: *mut obs_source_t);
    pub fn obs_source_muted(source: *const obs_source_t) -> bool;
    pub fn obs_source_active(source: *const obs_source_t) -> bool;
    pub fn obs_source_add_audio_capture_callback(
        source: *mut obs_source_t,
        callback: obs_source_audio_capture_t,
        param: *mut c_void,
    );
    pub fn obs_source_remove_audio_capture_callback(
        source: *mut obs_source_t,
        callback: obs_source_audio_capture_t,
        param: *mut c_void,
    );
    pub fn obs_get_audio_info(oai: *mut obs_audio_info) -> bool;

    pub fn obs_enum_outputs(callback: obs_enum_outputs_cb_t, param: *mut c_void);
    pub fn obs_output_release(output: *mut obs_output_t);
    pub fn obs_output_active(output: *const obs_output_t) -> bool;
    pub fn obs_output_get_active_delay(output: *const obs_output_t) -> u32;
    pub fn obs_output_output_caption_text2(
        output: *mut obs_output_t,
        caption_text: *const c_char,
        display_duration: c_double,
    );
    pub fn obs_output_get_name(output: *const obs_output_t) -> *const c_char;
}

#[link(name = "obs-frontend-api")]
extern "C" {
    pub fn obs_frontend_streaming_active() -> bool;
    pub fn obs_frontend_recording_active() -> bool;
    pub fn obs_frontend_get_streaming_output() -> *mut obs_output_t;
    pub fn obs_frontend_get_recording_output() -> *mut obs_output_t;
}

pub fn obs_log(level: c_int, msg: &str) {
    if let Ok(c_msg) = std::ffi::CString::new(format!("[obs-captions-suite] {msg}")) {
        let fmt = c"%s";
        unsafe { blog(level, fmt.as_ptr(), c_msg.as_ptr()) };
    }
}

/// Bridges `asr-engine` ggml/whisper/parakeet log callback into OBS `blog()`.
pub fn ggml_log_to_obs(level: i32, msg: &str) {
    let obs_lvl = match level {
        3 => LOG_ERROR,
        2 => LOG_WARNING,
        0 => LOG_DEBUG,
        _ => LOG_INFO,
    };
    obs_log(obs_lvl, msg);
}

#[allow(dead_code)]
pub fn _check_float_type(_: c_float) {}
