pub mod audio;
pub mod models;
pub mod outputs;
pub mod segmenter;
pub mod settings;
pub mod text;
pub mod vad;

pub use audio::{AudioPreprocessor, AudioRingBuffer, SpscAudioRing, TARGET_SAMPLE_RATE};
pub use models::{
    catalog_status, download_model, filename_for, is_downloaded, is_known_model, is_parakeet_model,
    legacy_models_dir, primary_models_dir, remove_model, resolve_existing_model_path,
    DownloadProgress, ModelInfo, ModelStatusEntry, CURATED_MODELS, DEFAULT_MODEL_ID,
};
pub use outputs::{
    chunk_for_cea608, Cea608Packet, LiveFileWriter, RollingCaptionBuffer, TranscriptWriter,
    YouTubeIngestClient,
};
pub use segmenter::{SegmentEvent, SegmenterConfig, SpeechSegmenter, FRAME_SAMPLES, FRAME_SEC};
pub use settings::{
    AuxSourceConfig, CaptionGateMode, LiveTxtMode, PluginSettings, ResponseSpeed, TranscriptFormat,
    MAX_AUX_SOURCES, SETTINGS_SCHEMA_VERSION,
};
pub use text::{ProfanityMode, ProfanitySettings, TextCase, TextProcessor, WordFilterRule};
pub use vad::VadDetector;
