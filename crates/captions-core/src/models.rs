use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const DEFAULT_MODEL_ID: &str = "parakeet-tdt-0.6b-v3-q8_0";

const WHISPER_HF_BASE: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/";
const PARAKEET_HF_BASE: &str = "https://huggingface.co/ggml-org/parakeet-GGUF/resolve/main/";

#[derive(Debug, Clone, Serialize)]
pub struct ModelInfo {
    pub id: &'static str,
    pub display_name: &'static str,
    pub filename: &'static str,
    pub size_mb: u32,
    pub is_parakeet: bool,
    pub is_english_only: bool,
    pub supports_prompt: bool,
    pub supports_translation: bool,
    pub recommended: bool,
    pub summary: &'static str,
    pub tooltip: &'static str,
}

/// Curated 7-model shortlist from empirical benchmarking (`MODEL_BENCHMARK.md`).
pub const CURATED_MODELS: &[ModelInfo] = &[
    ModelInfo {
        id: "parakeet-tdt-0.6b-v3-q8_0",
        display_name: "Parakeet v3 q8 — 638 MB · Best overall · Fast CPU & GPU (Default)",
        filename: "ggml-parakeet-tdt-0.6b-v3-q8_0.bin",
        size_mb: 638,
        is_parakeet: true,
        is_english_only: false,
        supports_prompt: false,
        supports_translation: false,
        recommended: true,
        summary: "25 European languages · 3.1% WER · 0 silence hallucinations",
        tooltip: "NVIDIA Parakeet TDT 0.6B v3 (CC BY 4.0), GGUF by ggml-org. Ties for lowest word-error rate (~45 ms GPU, real-time CPU) and never prints phantom captions on silence.",
    },
    ModelInfo {
        id: "parakeet-tdt-0.6b-v3-q4_0",
        display_name: "Parakeet v3 q4 — 339 MB · Compact · Fast CPU & GPU",
        filename: "ggml-parakeet-tdt-0.6b-v3-q4_0.bin",
        size_mb: 339,
        is_parakeet: true,
        is_english_only: false,
        supports_prompt: false,
        supports_translation: false,
        recommended: false,
        summary: "25 European languages · Half the download · Great on CPU",
        tooltip: "Half the download size of q8 with near-identical accuracy and faster CPU-only inference.",
    },
    ModelInfo {
        id: "large-v3-turbo-q5_0",
        display_name: "Whisper large-v3-turbo q5 — 547 MB · GPU · 99 languages + prompts",
        filename: "ggml-large-v3-turbo-q5_0.bin",
        size_mb: 547,
        is_parakeet: false,
        is_english_only: false,
        supports_prompt: true,
        supports_translation: true,
        recommended: false,
        summary: "99 languages · Vocabulary prompt support · GPU recommended",
        tooltip: "Fast compressed Whisper large-v3-turbo. Needs a GPU (slower than real-time on CPU alone). Supports vocabulary prompts and translation.",
    },
    ModelInfo {
        id: "large-v3-q5_0",
        display_name: "Whisper large-v3 q5 — 1.0 GB · GPU only · Max Whisper accuracy",
        filename: "ggml-large-v3-q5_0.bin",
        size_mb: 1031,
        is_parakeet: false,
        is_english_only: false,
        supports_prompt: true,
        supports_translation: true,
        recommended: false,
        summary: "99 languages · ~1.7 GB VRAM · Best for heavy accents",
        tooltip: "Most accurate Whisper model on accented or noisy mics, but uses ~1.7 GB VRAM and runs ~2x slower than large-v3-turbo.",
    },
    ModelInfo {
        id: "small.en-q5_1",
        display_name: "Whisper small.en q5 — 181 MB · English · CPU friendly",
        filename: "ggml-small.en-q5_1.bin",
        size_mb: 181,
        is_parakeet: false,
        is_english_only: true,
        supports_prompt: true,
        supports_translation: false,
        recommended: false,
        summary: "English only · Vocabulary prompts · Low hallucinations",
        tooltip: "Practical CPU-friendly Whisper model with prompt support and minimal phantom captions.",
    },
    ModelInfo {
        id: "small-q5_1",
        display_name: "Whisper small q5 — 181 MB · 99 languages · CPU friendly",
        filename: "ggml-small-q5_1.bin",
        size_mb: 181,
        is_parakeet: false,
        is_english_only: false,
        supports_prompt: true,
        supports_translation: true,
        recommended: false,
        summary: "Japanese/Chinese/Korean/Arabic/etc. on CPU",
        tooltip: "CPU-friendly choice for languages outside Parakeet's 25 European languages. Note: multilingual small may print phantom captions on noise.",
    },
    ModelInfo {
        id: "base.en-q5_1",
        display_name: "Whisper base.en q5 — 57 MB · Tiny · Low RAM",
        filename: "ggml-base.en-q5_1.bin",
        size_mb: 57,
        is_parakeet: false,
        is_english_only: true,
        supports_prompt: true,
        supports_translation: false,
        recommended: false,
        summary: "English only · Minimal footprint · Lower accuracy",
        tooltip: "Smallest option for tight disk or memory budgets. ~3x more errors than Parakeet.",
    },
];

/// Compatibility table including all legacy model IDs from earlier builds.
const ALL_KNOWN_MODELS: &[(&str, &str)] = &[
    ("tiny", "ggml-tiny.bin"),
    ("tiny.en", "ggml-tiny.en.bin"),
    ("tiny-q5_1", "ggml-tiny-q5_1.bin"),
    ("tiny.en-q5_1", "ggml-tiny.en-q5_1.bin"),
    ("tiny-q8_0", "ggml-tiny-q8_0.bin"),
    ("base", "ggml-base.bin"),
    ("base.en", "ggml-base.en.bin"),
    ("base-q5_1", "ggml-base-q5_1.bin"),
    ("base.en-q5_1", "ggml-base.en-q5_1.bin"),
    ("base-q8_0", "ggml-base-q8_0.bin"),
    ("small", "ggml-small.bin"),
    ("small.en", "ggml-small.en.bin"),
    ("small-q5_1", "ggml-small-q5_1.bin"),
    ("small.en-q5_1", "ggml-small.en-q5_1.bin"),
    ("small-q8_0", "ggml-small-q8_0.bin"),
    ("medium", "ggml-medium.bin"),
    ("medium.en", "ggml-medium.en.bin"),
    ("medium-q5_0", "ggml-medium-q5_0.bin"),
    ("medium.en-q5_0", "ggml-medium.en-q5_0.bin"),
    ("medium-q8_0", "ggml-medium-q8_0.bin"),
    ("large-v3", "ggml-large-v3.bin"),
    ("large-v3-q5_0", "ggml-large-v3-q5_0.bin"),
    ("large-v3-turbo", "ggml-large-v3-turbo.bin"),
    ("large-v3-turbo-q5_0", "ggml-large-v3-turbo-q5_0.bin"),
    ("large-v3-turbo-q8_0", "ggml-large-v3-turbo-q8_0.bin"),
    (
        "parakeet-tdt-0.6b-v3-q8_0",
        "ggml-parakeet-tdt-0.6b-v3-q8_0.bin",
    ),
    (
        "parakeet-tdt-0.6b-v3-q4_0",
        "ggml-parakeet-tdt-0.6b-v3-q4_0.bin",
    ),
];

pub fn filename_for(model_id: &str) -> Option<&'static str> {
    ALL_KNOWN_MODELS
        .iter()
        .find(|(id, _)| *id == model_id)
        .map(|(_, file)| *file)
}

pub fn is_known_model(model_id: &str) -> bool {
    filename_for(model_id).is_some()
}

pub fn is_parakeet_model(model_id: &str) -> bool {
    model_id.starts_with("parakeet-") || model_id.starts_with("ggml-parakeet-")
}

pub fn model_info(model_id: &str) -> Option<&'static ModelInfo> {
    CURATED_MODELS.iter().find(|m| m.id == model_id)
}

pub fn download_url_for(model_id: &str) -> Option<String> {
    let filename = filename_for(model_id)?;
    let base = if is_parakeet_model(model_id) {
        PARAKEET_HF_BASE
    } else {
        WHISPER_HF_BASE
    };
    Some(format!("{base}{filename}"))
}

pub fn primary_models_dir() -> PathBuf {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        PathBuf::from(appdata).join("obs-captions").join("models")
    } else if let Some(home) = std::env::var_os("HOME") {
        PathBuf::from(home)
            .join(".config")
            .join("obs-captions")
            .join("models")
    } else {
        std::env::temp_dir().join("obs-captions").join("models")
    }
}

pub fn legacy_models_dir() -> PathBuf {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        PathBuf::from(appdata)
            .join("plexus-captions")
            .join("models")
    } else if let Some(home) = std::env::var_os("HOME") {
        PathBuf::from(home)
            .join(".config")
            .join("plexus-captions")
            .join("models")
    } else {
        std::env::temp_dir().join("plexus-captions").join("models")
    }
}

/// Checks primary `%APPDATA%\obs-captions\models` first, then falls back to
/// existing `%APPDATA%\plexus-captions\models` so upgrades avoid re-downloading.
pub fn resolve_existing_model_path(model_id: &str) -> Option<PathBuf> {
    let filename = filename_for(model_id)?;
    let primary = primary_models_dir().join(filename);
    if primary.is_file() {
        return Some(primary);
    }
    let legacy = legacy_models_dir().join(filename);
    if legacy.is_file() {
        return Some(legacy);
    }
    None
}

pub fn is_downloaded(model_id: &str) -> bool {
    resolve_existing_model_path(model_id).is_some()
}

pub fn remove_model(model_id: &str) -> Result<bool, String> {
    let Some(filename) = filename_for(model_id) else {
        return Err(format!("Unknown model: {model_id}"));
    };
    let mut removed_any = false;
    for dir in [primary_models_dir(), legacy_models_dir()] {
        let p = dir.join(filename);
        let part = dir.join(format!("{filename}.part"));
        if p.exists() {
            fs::remove_file(&p).map_err(|e| format!("Failed to delete {}: {e}", p.display()))?;
            removed_any = true;
        }
        let _ = fs::remove_file(&part);
    }
    Ok(removed_any)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelStatusEntry {
    pub id: String,
    pub display_name: String,
    pub size_mb: u32,
    pub is_parakeet: bool,
    pub supports_prompt: bool,
    pub supports_translation: bool,
    pub downloaded: bool,
    pub recommended: bool,
    pub summary: String,
    pub tooltip: String,
    pub path: Option<String>,
}

pub fn catalog_status() -> Vec<ModelStatusEntry> {
    CURATED_MODELS
        .iter()
        .map(|m| {
            let path = resolve_existing_model_path(m.id);
            ModelStatusEntry {
                id: m.id.to_string(),
                display_name: m.display_name.to_string(),
                size_mb: m.size_mb,
                is_parakeet: m.is_parakeet,
                supports_prompt: m.supports_prompt,
                supports_translation: m.supports_translation,
                downloaded: path.is_some(),
                recommended: m.recommended,
                summary: m.summary.to_string(),
                tooltip: m.tooltip.to_string(),
                path: path.map(|p| p.to_string_lossy().into_owned()),
            }
        })
        .collect()
}

#[derive(Debug, Clone, Serialize)]
pub struct DownloadProgress {
    pub model_id: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub speed_mbps: f32,
    pub message: String,
}

/// Pure-Rust HTTPS streaming downloader with `.part` temp file, cancel flag,
/// MB/s throttling (~20 Hz), Content-Length check, and atomic rename.
pub fn download_model<F>(
    model_id: &str,
    force_redownload: bool,
    cancel: Arc<AtomicBool>,
    mut on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(DownloadProgress),
{
    let filename = filename_for(model_id).ok_or_else(|| format!("Unknown model: {model_id}"))?;
    let url = download_url_for(model_id).ok_or_else(|| format!("No URL for model: {model_id}"))?;

    let dir = primary_models_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Cannot create models directory: {e}"))?;
    let final_path = dir.join(filename);
    let part_path = dir.join(format!("{filename}.part"));

    if force_redownload {
        let _ = remove_model(model_id);
    } else if let Some(existing) = resolve_existing_model_path(model_id) {
        return Ok(existing);
    }

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(60))
        .build();

    let resp = agent
        .get(&url)
        .call()
        .map_err(|e| format!("Download request failed: {e}"))?;

    let total_bytes: u64 = resp
        .header("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);

    let mut file = File::create(&part_path)
        .map_err(|e| format!("Cannot create temp file {}: {e}", part_path.display()))?;

    let mut reader = resp.into_reader();
    let mut buf = [0u8; 64 * 1024];
    let mut downloaded: u64 = 0;
    let started = Instant::now();
    let mut last_emit = Instant::now() - Duration::from_secs(1);

    loop {
        if cancel.load(Ordering::Relaxed) {
            drop(file);
            let _ = fs::remove_file(&part_path);
            return Err("Download cancelled.".to_string());
        }
        let n = reader.read(&mut buf).map_err(|e| {
            let _ = fs::remove_file(&part_path);
            format!("Network read error: {e}")
        })?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| {
            let _ = fs::remove_file(&part_path);
            format!("Disk write error: {e}")
        })?;
        downloaded += n as u64;

        let now = Instant::now();
        if now.duration_since(last_emit) >= Duration::from_millis(50) {
            let secs = now.duration_since(started).as_secs_f32().max(0.05);
            let speed_mbps = (downloaded as f32 / (1024.0 * 1024.0)) / secs;
            on_progress(DownloadProgress {
                model_id: model_id.to_string(),
                downloaded_bytes: downloaded,
                total_bytes,
                speed_mbps,
                message: "Downloading...".to_string(),
            });
            last_emit = now;
        }
    }

    file.flush()
        .map_err(|e| format!("Failed flushing model file: {e}"))?;
    drop(file);

    if downloaded == 0 || (total_bytes > 0 && downloaded != total_bytes) {
        let _ = fs::remove_file(&part_path);
        return Err(format!(
            "Incomplete download ({downloaded} of {total_bytes} bytes)."
        ));
    }

    rename_replacing(&part_path, &final_path)?;

    let total_secs = started.elapsed().as_secs_f32().max(0.05);
    on_progress(DownloadProgress {
        model_id: model_id.to_string(),
        downloaded_bytes: downloaded,
        total_bytes: downloaded,
        speed_mbps: (downloaded as f32 / (1024.0 * 1024.0)) / total_secs,
        message: "Downloaded.".to_string(),
    });
    Ok(final_path)
}

fn rename_replacing(src: &Path, dst: &Path) -> Result<(), String> {
    if dst.exists() {
        let _ = fs::remove_file(dst);
    }
    fs::rename(src, dst)
        .map_err(|e| format!("Failed moving {} to {}: {e}", src.display(), dst.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curated_models_have_valid_urls_and_filenames() {
        assert_eq!(CURATED_MODELS.len(), 7);
        assert_eq!(DEFAULT_MODEL_ID, "parakeet-tdt-0.6b-v3-q8_0");
        for m in CURATED_MODELS {
            assert!(is_known_model(m.id));
            assert_eq!(filename_for(m.id), Some(m.filename));
            let url = download_url_for(m.id).unwrap();
            assert!(url.ends_with(m.filename));
            if m.is_parakeet {
                assert!(url.contains("parakeet-GGUF"));
            } else {
                assert!(url.contains("whisper.cpp"));
            }
        }
        assert!(is_known_model("medium.en-q5_0"));
        assert!(!is_known_model("definitely-not-a-model"));
    }
}
