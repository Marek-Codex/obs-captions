use crate::models::DEFAULT_MODEL_ID;
use crate::text::{ProfanityMode, ProfanitySettings, TextCase, WordFilterRule};
use asr_engine::BackendPreference;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const SETTINGS_SCHEMA_VERSION: u32 = 3;
pub const MAX_AUX_SOURCES: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CaptionGateMode {
    /// Safe default: caption only when primary source is unmuted AND active in the live scene.
    #[default]
    SourceUnmutedAndActive,
    /// Mixer / 2-PC mode: caption when a separate `mute_source_name` is unmuted & active.
    MuteSourceActive,
    /// Always caption whenever the primary source is unmuted (even when hidden off-scene).
    SourceUnmutedOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ResponseSpeed {
    Fast,
    #[default]
    Balanced,
    Accurate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TranscriptFormat {
    #[default]
    Srt,
    Txt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LiveTxtMode {
    #[default]
    Overwrite,
    Append,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuxSourceConfig {
    pub source_name: String,
    pub label: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}
fn default_model() -> String {
    DEFAULT_MODEL_ID.to_string()
}
fn default_lang() -> String {
    "en".to_string()
}
fn default_cea_lines() -> u32 {
    2
}
fn default_cea_linger() -> f64 {
    4.5
}
fn default_overlay_lines() -> u32 {
    2
}
fn default_vad() -> f32 {
    0.50
}
fn default_nst() -> f32 {
    0.60
}
fn default_threads() -> i32 {
    4
}
fn default_live_txt_lines() -> u32 {
    2
}
fn default_version() -> u32 {
    SETTINGS_SCHEMA_VERSION
}

/// Unified, versioned settings model shared by Captions Suite (and subsetted by Mini).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PluginSettings {
    #[serde(default = "default_version")]
    pub version: u32,

    // Audio page
    pub captions_enabled: bool,
    pub audio_source_name: String,
    pub primary_label: String,
    pub gate_mode: CaptionGateMode,
    pub mute_source_name: String,
    pub aux_sources: Vec<AuxSourceConfig>,

    // Model & Engine page
    #[serde(default = "default_model")]
    pub model_name: String,
    pub backend: BackendPreference,
    #[serde(default = "default_lang")]
    pub language: String,
    pub translate_to_english: bool,
    pub response_speed: ResponseSpeed,
    pub live_partials: bool,

    // Outputs page (independent flags)
    pub stream_enabled: bool,
    pub recording_captions_enabled: bool,
    #[serde(default = "default_cea_lines")]
    pub cea608_lines: u32,
    #[serde(default = "default_cea_linger")]
    pub cea608_max_linger_sec: f64,

    pub overlay_source_enabled: bool,

    pub legacy_text_enabled: bool,
    pub overlay_source_name: String,
    #[serde(default = "default_overlay_lines")]
    pub overlay_lines: u32,

    pub preview_enabled: bool,

    pub youtube_enabled: bool,
    pub youtube_url: String,

    pub transcript_enabled: bool,
    pub transcript_format: TranscriptFormat,
    pub transcript_folder: String,

    pub live_txt_enabled: bool,
    pub live_txt_path: String,
    pub live_txt_mode: LiveTxtMode,
    #[serde(default = "default_live_txt_lines")]
    pub live_txt_lines: u32,

    // Text & Filters page
    pub vocabulary: String,
    pub word_filters: Vec<WordFilterRule>,
    pub show_nst: bool,
    pub text_case: TextCase,
    pub profanity: ProfanitySettings,

    // Advanced page
    #[serde(default = "default_vad")]
    pub vad_sensitivity: f32,
    #[serde(default = "default_nst")]
    pub no_speech_thold: f32,
    #[serde(default = "default_threads")]
    pub cpu_threads: i32,
}

impl Default for PluginSettings {
    fn default() -> Self {
        Self {
            version: SETTINGS_SCHEMA_VERSION,
            captions_enabled: true,
            audio_source_name: String::new(),
            primary_label: String::new(),
            gate_mode: CaptionGateMode::SourceUnmutedAndActive,
            mute_source_name: String::new(),
            aux_sources: Vec::new(),

            model_name: default_model(),
            backend: BackendPreference::Auto,
            language: default_lang(),
            translate_to_english: false,
            response_speed: ResponseSpeed::Balanced,
            live_partials: true,

            stream_enabled: true,
            recording_captions_enabled: false,
            cea608_lines: default_cea_lines(),
            cea608_max_linger_sec: default_cea_linger(),

            overlay_source_enabled: true,

            legacy_text_enabled: false,
            overlay_source_name: String::new(),
            overlay_lines: default_overlay_lines(),

            preview_enabled: true,

            youtube_enabled: false,
            youtube_url: String::new(),

            transcript_enabled: false,
            transcript_format: TranscriptFormat::Srt,
            transcript_folder: String::new(),

            live_txt_enabled: false,
            live_txt_path: String::new(),
            live_txt_mode: LiveTxtMode::Overwrite,
            live_txt_lines: default_live_txt_lines(),

            vocabulary: String::new(),
            word_filters: Vec::new(),
            show_nst: false,
            text_case: TextCase::Normal,
            profanity: ProfanitySettings::default(),

            vad_sensitivity: default_vad(),
            no_speech_thold: default_nst(),
            cpu_threads: default_threads(),
        }
    }
}

impl PluginSettings {
    pub fn sanitized(mut self) -> Self {
        self.version = SETTINGS_SCHEMA_VERSION;
        self.aux_sources.truncate(MAX_AUX_SOURCES);
        self.cea608_lines = self.cea608_lines.clamp(1, 4);
        self.cea608_max_linger_sec = self.cea608_max_linger_sec.clamp(1.5, 10.0);
        self.overlay_lines = self.overlay_lines.clamp(1, 5);
        self.live_txt_lines = self.live_txt_lines.clamp(1, 5);
        self.vad_sensitivity = self.vad_sensitivity.clamp(0.10, 0.90);
        self.no_speech_thold = self.no_speech_thold.clamp(0.10, 0.95);
        self.cpu_threads = self.cpu_threads.clamp(1, 16);
        if self.language == "auto" {
            self.language.clear();
        }
        self
    }

    /// Parses either a v3 `obs_captions_suite_settings` JSON blob or a legacy
    /// `plexus_captions_settings` v1/v2 JSON blob exported from `obs_data_get_json`.
    pub fn from_json_with_migration(
        raw_json: &str,
        is_legacy_plexus: bool,
    ) -> Result<Self, String> {
        let val: Value =
            serde_json::from_str(raw_json).map_err(|e| format!("Invalid JSON: {e}"))?;
        if !is_legacy_plexus {
            if let Ok(s) = serde_json::from_value::<PluginSettings>(val.clone()) {
                return Ok(s.sanitized());
            }
        }
        let mut s = PluginSettings::default();
        if let Some(v) = val.get("audio_source_name").and_then(Value::as_str) {
            s.audio_source_name = v.to_string();
        }
        if let Some(v) = val.get("primary_label").and_then(Value::as_str) {
            s.primary_label = v.to_string();
        }
        if let Some(v) = val.get("mute_source_name").and_then(Value::as_str) {
            s.mute_source_name = v.to_string();
        }
        if let Some(v) = val.get("mute_source_mode").and_then(Value::as_bool) {
            s.gate_mode = if v {
                CaptionGateMode::MuteSourceActive
            } else {
                CaptionGateMode::SourceUnmutedAndActive
            };
        }
        if let Some(v) = val.get("captions_enabled").and_then(Value::as_bool) {
            s.captions_enabled = v;
        }
        if let Some(v) = val.get("preview_enabled").and_then(Value::as_bool) {
            s.preview_enabled = v;
        }
        if let Some(v) = val.get("model_name").and_then(Value::as_str) {
            if !v.is_empty() {
                s.model_name = v.to_string();
            }
        }
        if let Some(v) = val.get("language").and_then(Value::as_str) {
            s.language = if v == "auto" {
                String::new()
            } else {
                v.to_string()
            };
        }
        if let Some(v) = val.get("translate_to_english").and_then(Value::as_bool) {
            s.translate_to_english = v;
        }
        if let Some(v) = val.get("backend").and_then(Value::as_i64) {
            // Old enum: 0=Auto, 1=CUDA, 2=Vulkan, 3=CPU
            s.backend = match v {
                2 => BackendPreference::Vulkan,
                3 => BackendPreference::Cpu,
                _ => BackendPreference::Auto,
            };
        }
        if let Some(v) = val.get("response_speed").and_then(Value::as_i64) {
            s.response_speed = match v {
                0 => ResponseSpeed::Fast,
                2 => ResponseSpeed::Accurate,
                _ => ResponseSpeed::Balanced,
            };
        }
        if let Some(v) = val.get("stream_enabled").and_then(Value::as_bool) {
            s.stream_enabled = v;
        }
        if let Some(v) = val.get("youtube_enabled").and_then(Value::as_bool) {
            s.youtube_enabled = v;
        }
        if let Some(v) = val.get("youtube_url").and_then(Value::as_str) {
            s.youtube_url = v.to_string();
        }
        if let Some(v) = val.get("overlay_source_enabled").and_then(Value::as_bool) {
            s.overlay_source_enabled = v;
        }
        if let Some(v) = val.get("legacy_text_enabled").and_then(Value::as_bool) {
            s.legacy_text_enabled = v;
        }
        if let Some(v) = val.get("overlay_source_name").and_then(Value::as_str) {
            s.overlay_source_name = v.to_string();
        }
        if let Some(v) = val.get("overlay_lines").and_then(Value::as_u64) {
            s.overlay_lines = v as u32;
        }
        if let Some(v) = val.get("transcript_enabled").and_then(Value::as_bool) {
            s.transcript_enabled = v;
        }
        if let Some(v) = val.get("transcript_format").and_then(Value::as_i64) {
            s.transcript_format = if v == 1 {
                TranscriptFormat::Txt
            } else {
                TranscriptFormat::Srt
            };
        }
        if let Some(v) = val.get("transcript_folder").and_then(Value::as_str) {
            s.transcript_folder = v.to_string();
        }
        if let Some(v) = val.get("live_txt_enabled").and_then(Value::as_bool) {
            s.live_txt_enabled = v;
        }
        if let Some(v) = val.get("live_txt_path").and_then(Value::as_str) {
            s.live_txt_path = v.to_string();
        }
        if let Some(v) = val.get("vocabulary").and_then(Value::as_str) {
            s.vocabulary = v.to_string();
        }
        if let Some(arr) = val.get("word_filters").and_then(Value::as_array) {
            for item in arr {
                let find = item.get("find").and_then(Value::as_str).unwrap_or("");
                let replace = item.get("replace").and_then(Value::as_str).unwrap_or("");
                if !find.is_empty() {
                    s.word_filters.push(WordFilterRule {
                        find: find.to_string(),
                        replace: replace.to_string(),
                    });
                }
            }
        }
        if let Some(v) = val.get("show_nst").and_then(Value::as_bool) {
            s.show_nst = v;
        }
        if let Some(v) = val.get("vad_sensitivity").and_then(Value::as_f64) {
            s.vad_sensitivity = v as f32;
        }
        if let Some(v) = val.get("no_speech_thold").and_then(Value::as_f64) {
            s.no_speech_thold = v as f32;
        }
        if let Some(v) = val.get("caption_display_duration").and_then(Value::as_f64) {
            s.cea608_max_linger_sec = v;
        }
        if let Some(v) = val.get("profanity_enabled").and_then(Value::as_bool) {
            s.profanity.enabled = v;
        }
        if let Some(v) = val.get("profanity_mode").and_then(Value::as_i64) {
            s.profanity.mode = match v {
                0 => ProfanityMode::FullReplace,
                2 => ProfanityMode::Cartoon,
                3 => ProfanityMode::FirstDash,
                4 => ProfanityMode::RandomSymbols,
                _ => ProfanityMode::Asterisk,
            };
        }
        if let Some(v) = val.get("profanity_replacement").and_then(Value::as_str) {
            s.profanity.custom_replacement = v.to_string();
        }
        if let Some(arr) = val.get("profanity_extra_words").and_then(Value::as_array) {
            for item in arr {
                if let Some(w) = item.get("word").and_then(Value::as_str) {
                    if !w.is_empty() {
                        s.profanity.extra_words.push(w.to_string());
                    }
                }
            }
        }
        if let Some(arr) = val.get("aux_sources").and_then(Value::as_array) {
            for item in arr.iter().take(MAX_AUX_SOURCES) {
                let source_name = item
                    .get("source_name")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if !source_name.is_empty() {
                    s.aux_sources.push(AuxSourceConfig {
                        source_name: source_name.to_string(),
                        label: item
                            .get("label")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        enabled: item.get("enabled").and_then(Value::as_bool).unwrap_or(true),
                    });
                }
            }
        }
        Ok(s.sanitized())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_legacy_plexus_captions_json() {
        let legacy = r#"{
            "version": 2,
            "audio_source_name": "Mic/Aux",
            "mute_source_mode": true,
            "mute_source_name": "Mix",
            "model_name": "parakeet-tdt-0.6b-v3-q4_0",
            "backend": 3,
            "response_speed": 0,
            "profanity_enabled": true,
            "profanity_mode": 2,
            "profanity_extra_words": [{"word": "frick"}],
            "word_filters": [{"find": "gg", "replace": "good game"}]
        }"#;
        let s = PluginSettings::from_json_with_migration(legacy, true).unwrap();
        assert_eq!(s.audio_source_name, "Mic/Aux");
        assert_eq!(s.gate_mode, CaptionGateMode::MuteSourceActive);
        assert_eq!(s.mute_source_name, "Mix");
        assert_eq!(s.model_name, "parakeet-tdt-0.6b-v3-q4_0");
        assert_eq!(s.backend, BackendPreference::Cpu);
        assert_eq!(s.response_speed, ResponseSpeed::Fast);
        assert!(s.profanity.enabled);
        assert_eq!(s.profanity.mode, ProfanityMode::Cartoon);
        assert_eq!(s.profanity.extra_words, vec!["frick"]);
        assert_eq!(s.word_filters.len(), 1);
    }
}
