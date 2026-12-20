use crate::settings::{LiveTxtMode, TranscriptFormat};
use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// A single CEA-608-compliant caption packet (never exceeds 32 chars/line).
#[derive(Debug, Clone, PartialEq)]
pub struct Cea608Packet {
    pub text: String,
    pub duration_sec: f64,
}

/// Word-wraps an utterance into sequential CEA-608 packets (<= `chars_per_line`
/// chars per line, `lines_per_packet` lines max) so long sentences are never
/// silently truncated at 80 chars.
pub fn chunk_for_cea608(
    text: &str,
    lines_per_packet: usize,
    chars_per_line: usize,
    max_linger_sec: f64,
) -> Vec<Cea608Packet> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let max_cols = chars_per_line.clamp(16, 32);
    let max_lines = lines_per_packet.clamp(1, 4);
    let linger_cap = max_linger_sec.clamp(1.5, 10.0);

    // Greedy word-wrap into <= max_cols lines.
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in trimmed.split_whitespace() {
        if word.chars().count() > max_cols {
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            let chars: Vec<char> = word.chars().collect();
            for chunk in chars.chunks(max_cols) {
                lines.push(chunk.iter().collect());
            }
            continue;
        }
        let needed = if current.is_empty() {
            word.chars().count()
        } else {
            current.chars().count() + 1 + word.chars().count()
        };
        if needed <= max_cols {
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(word);
        } else {
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            current.push_str(word);
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }

    let mut packets = Vec::new();
    for group in lines.chunks(max_lines) {
        let joined = group.join("\n");
        let char_count = joined.chars().count() as f64;
        // ~17 characters per second reading pace, clamped to [1.5, linger_cap].
        let duration_sec = (char_count / 17.0).clamp(1.5, linger_cap);
        packets.push(Cea608Packet {
            text: joined,
            duration_sec,
        });
    }
    packets
}

/// Formats a `SystemTime` as UTC ISO-8601 `YYYY-MM-DDTHH:MM:SS.mmm` using
/// Howard Hinnant's civil-from-days algorithm (zero external crate deps).
pub fn format_utc_iso8601_ms(time: SystemTime) -> String {
    let dur = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let total_secs = dur.as_secs() as i64;
    let ms = dur.subsec_millis();
    let days = total_secs.div_euclid(86_400);
    let secs_of_day = total_secs.rem_euclid(86_400);
    let hour = secs_of_day / 3_600;
    let min = (secs_of_day % 3_600) / 60;
    let sec = secs_of_day % 60;

    // Civil date from Unix epoch days (1970-01-01).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };

    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}.{ms:03}")
}

/// Builds the YouTube live caption ingest POST URL with `&seq=N` (or `?seq=N`).
pub fn build_youtube_url(base_url: &str, seq: u64) -> String {
    let trimmed = base_url.trim();
    if trimmed.contains('?') {
        format!("{trimmed}&seq={seq}")
    } else {
        format!("{trimmed}?seq={seq}")
    }
}

/// Formats the YouTube caption HTTP POST body per Google's ingest spec.
pub fn format_youtube_payload(time: SystemTime, text: &str) -> String {
    let ts = format_utc_iso8601_ms(time);
    format!("{ts}\n{text}\n")
}

/// Background non-blocking YouTube HTTP POST caption client (uses pure-Rust `ureq`).
pub struct YouTubeIngestClient {
    shared: Arc<(Mutex<YtState>, Condvar)>,
    worker: Option<JoinHandle<()>>,
}

struct YtState {
    running: bool,
    url: String,
    seq: u64,
    queue: VecDeque<(u64, String)>,
}

impl YouTubeIngestClient {
    pub fn new() -> Self {
        let shared = Arc::new((
            Mutex::new(YtState {
                running: true,
                url: String::new(),
                seq: 1,
                queue: VecDeque::with_capacity(32),
            }),
            Condvar::new(),
        ));
        let worker_shared = Arc::clone(&shared);
        let worker = thread::spawn(move || {
            let agent = ureq::AgentBuilder::new()
                .timeout_connect(Duration::from_secs(5))
                .timeout_read(Duration::from_secs(5))
                .build();
            loop {
                let (url, seq, body) = {
                    let (lock, cv) = &*worker_shared;
                    let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
                    while st.running && st.queue.is_empty() {
                        st = cv.wait(st).unwrap_or_else(|e| e.into_inner());
                    }
                    if !st.running && st.queue.is_empty() {
                        break;
                    }
                    let Some((seq, body)) = st.queue.pop_front() else {
                        continue;
                    };
                    (st.url.clone(), seq, body)
                };
                if url.is_empty() {
                    continue;
                }
                let post_url = build_youtube_url(&url, seq);
                let _ = agent
                    .post(&post_url)
                    .set("Content-Type", "text/plain; charset=utf-8")
                    .send_string(&body);
            }
        });
        Self {
            shared,
            worker: Some(worker),
        }
    }

    pub fn set_url(&self, url: String) {
        let (lock, _) = &*self.shared;
        if let Ok(mut st) = lock.lock() {
            if st.url != url {
                st.url = url;
                st.seq = 1;
            }
        }
    }

    pub fn enqueue(&self, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        let body = format_youtube_payload(SystemTime::now(), text.trim());
        let (lock, cv) = &*self.shared;
        if let Ok(mut st) = lock.lock() {
            if st.url.trim().is_empty() {
                return;
            }
            if st.queue.len() >= 32 {
                st.queue.pop_front();
            }
            let seq = st.seq;
            st.seq = st.seq.saturating_add(1);
            st.queue.push_back((seq, body));
            cv.notify_one();
        }
    }

    pub fn stop(&mut self) {
        {
            let (lock, cv) = &*self.shared;
            if let Ok(mut st) = lock.lock() {
                st.running = false;
                st.queue.clear();
                cv.notify_all();
            }
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Default for YouTubeIngestClient {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for YouTubeIngestClient {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn format_srt_time(seconds: f64) -> String {
    let clamped = seconds.max(0.0);
    let total_ms = (clamped * 1000.0).round() as u64;
    let h = total_ms / 3_600_000;
    let m = (total_ms % 3_600_000) / 60_000;
    let s = (total_ms % 60_000) / 1_000;
    let ms = total_ms % 1_000;
    format!("{h:02}:{m:02}:{s:02},{ms:03}")
}

/// Session transcript writer supporting UTF-8 `.srt` and plain `.txt`.
pub struct TranscriptWriter {
    file: Option<File>,
    format: TranscriptFormat,
    index: u64,
}

impl TranscriptWriter {
    pub fn open_timestamped(
        folder: &Path,
        prefix: &str,
        format: TranscriptFormat,
    ) -> std::io::Result<Self> {
        fs::create_dir_all(folder)?;
        let ts = format_utc_iso8601_ms(SystemTime::now())
            .replace([':', '.'], "-")
            .replace('T', "_");
        let ext = match format {
            TranscriptFormat::Srt => "srt",
            TranscriptFormat::Txt => "txt",
        };
        let path: PathBuf = folder.join(format!("{prefix}_{ts}.{ext}"));
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(path)?;
        Ok(Self {
            file: Some(file),
            format,
            index: 1,
        })
    }

    pub fn append(&mut self, text: &str, start_sec: f64, end_sec: f64) {
        let Some(ref mut f) = self.file else {
            return;
        };
        let res = match self.format {
            TranscriptFormat::Srt => {
                let s = format_srt_time(start_sec);
                let e = format_srt_time(end_sec.max(start_sec + 0.5));
                let idx = self.index;
                self.index += 1;
                write!(f, "{idx}\n{s} --> {e}\n{text}\n\n")
            }
            TranscriptFormat::Txt => writeln!(f, "{text}"),
        };
        if res.is_ok() {
            let _ = f.flush();
        }
    }

    pub fn close(&mut self) {
        if let Some(mut f) = self.file.take() {
            let _ = f.flush();
        }
    }
}

impl Drop for TranscriptWriter {
    fn drop(&mut self) {
        self.close();
    }
}

/// Immediate-flush running live `.txt` writer (safe for external apps & OBS Text Sources).
pub struct LiveFileWriter {
    path: PathBuf,
    mode: LiveTxtMode,
    max_lines: usize,
    rolling: VecDeque<String>,
    file: Option<File>,
}

impl LiveFileWriter {
    pub fn open(path: &Path, mode: LiveTxtMode, max_lines: usize) -> std::io::Result<Self> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(path)?;
        let cap = max_lines.clamp(1, 5);
        Ok(Self {
            path: path.to_path_buf(),
            mode,
            max_lines: cap,
            rolling: VecDeque::with_capacity(cap),
            file: match mode {
                LiveTxtMode::Append => Some(file),
                LiveTxtMode::Overwrite => None,
            },
        })
    }

    pub fn append_line(&mut self, text: &str) {
        match self.mode {
            LiveTxtMode::Append => {
                if let Some(ref mut f) = self.file {
                    if writeln!(f, "{text}").is_ok() {
                        let _ = f.flush();
                    }
                }
            }
            LiveTxtMode::Overwrite => {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    return;
                }
                self.rolling.push_back(trimmed.to_string());
                while self.rolling.len() > self.max_lines {
                    self.rolling.pop_front();
                }
                let content = self
                    .rolling
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join("\n");
                // In-place truncate+write avoids Windows rename sharing violations when OBS watches the file.
                if let Ok(mut f) = OpenOptions::new()
                    .create(true)
                    .write(true)
                    .truncate(true)
                    .open(&self.path)
                {
                    if f.write_all(content.as_bytes()).is_ok() {
                        let _ = f.flush();
                    }
                }
            }
        }
    }

    pub fn close(&mut self) {
        if let Some(mut f) = self.file.take() {
            let _ = f.flush();
        }
    }
}

impl Drop for LiveFileWriter {
    fn drop(&mut self) {
        self.close();
    }
}

/// Rolling line display buffer shared by `Caption Overlay` and legacy OBS Text Source.
/// Keeps `1..=5` committed lines plus an optional active partial line on the bottom.
pub struct RollingCaptionBuffer {
    max_lines: usize,
    linger_sec: f64,
    lines: VecDeque<String>,
    partial: String,
    last_update: Option<Instant>,
    dirty: bool,
}

impl RollingCaptionBuffer {
    pub fn new(max_lines: usize, linger_sec: f64) -> Self {
        Self {
            max_lines: max_lines.clamp(1, 5),
            linger_sec: linger_sec.max(0.0),
            lines: VecDeque::with_capacity(5),
            partial: String::new(),
            last_update: None,
            dirty: false,
        }
    }

    pub fn configure(&mut self, max_lines: usize, linger_sec: f64) {
        self.max_lines = max_lines.clamp(1, 5);
        self.linger_sec = linger_sec.max(0.0);
        while self.lines.len() > self.max_lines {
            self.lines.pop_front();
            self.dirty = true;
        }
    }

    pub fn push_committed(&mut self, text: &str) {
        let t = text.trim();
        if t.is_empty() {
            return;
        }
        self.partial.clear();
        self.lines.push_back(t.to_string());
        while self.lines.len() > self.max_lines {
            self.lines.pop_front();
        }
        self.last_update = Some(Instant::now());
        self.dirty = true;
    }

    pub fn set_partial(&mut self, text: &str) {
        let t = text.trim();
        if self.partial != t {
            self.partial = t.to_string();
            if !self.partial.is_empty() {
                self.last_update = Some(Instant::now());
            }
            self.dirty = true;
        }
    }

    pub fn clear(&mut self) {
        if !self.lines.is_empty() || !self.partial.is_empty() {
            self.lines.clear();
            self.partial.clear();
            self.last_update = None;
            self.dirty = true;
        }
    }

    /// Returns `Some(combined_text)` only if content changed (or expired via linger).
    pub fn poll_changed(&mut self) -> Option<String> {
        if self.linger_sec > 0.0 {
            if let Some(last) = self.last_update {
                if last.elapsed().as_secs_f64() > self.linger_sec
                    && (!self.lines.is_empty() || !self.partial.is_empty())
                {
                    self.clear();
                }
            }
        }
        if !self.dirty {
            return None;
        }
        self.dirty = false;
        Some(self.render())
    }

    pub fn render(&self) -> String {
        let mut combined: Vec<&str> = self.lines.iter().map(String::as_str).collect();
        if !self.partial.is_empty() {
            if combined.len() >= self.max_lines {
                combined.remove(0);
            }
            combined.push(&self.partial);
        }
        combined.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cea608_wraps_without_truncating_long_utterance() {
        let long = "This is a much longer live sentence spoken quickly on stream and every single word should remain visible across sequential packets.";
        let pkts = chunk_for_cea608(long, 2, 32, 4.5);
        assert!(pkts.len() >= 2);
        for p in &pkts {
            assert!(p.duration_sec >= 1.5 && p.duration_sec <= 4.5);
            for line in p.text.lines() {
                assert!(line.chars().count() <= 32, "line exceeded 32 chars: {line}");
            }
        }
        let rejoined = pkts
            .iter()
            .map(|p| p.text.replace('\n', " "))
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(rejoined, long);
    }

    #[test]
    fn youtube_iso8601_and_seq_format_matches_spec() {
        let epoch = UNIX_EPOCH + Duration::from_millis(1_767_225_601_234); // 2026-01-01T00:00:01.234Z
        assert_eq!(format_utc_iso8601_ms(epoch), "2026-01-01T00:00:01.234");
        assert_eq!(
            build_youtube_url("https://upload.youtube.com/closedcaption?cid=abc", 7),
            "https://upload.youtube.com/closedcaption?cid=abc&seq=7"
        );
        assert_eq!(
            format_youtube_payload(epoch, "Hello stream"),
            "2026-01-01T00:00:01.234\nHello stream\n"
        );
    }

    #[test]
    fn srt_time_formats_commas_and_hours() {
        assert_eq!(format_srt_time(3661.45), "01:01:01,450");
        assert_eq!(format_srt_time(-1.0), "00:00:00,000");
    }

    #[test]
    fn rolling_buffer_handles_partial_and_commit() {
        let mut rb = RollingCaptionBuffer::new(2, 10.0);
        rb.push_committed("First line");
        assert_eq!(rb.poll_changed().as_deref(), Some("First line"));
        rb.set_partial("Typing now...");
        assert_eq!(
            rb.poll_changed().as_deref(),
            Some("First line\nTyping now...")
        );
        assert!(rb.poll_changed().is_none());
        rb.push_committed("Second line");
        assert_eq!(
            rb.poll_changed().as_deref(),
            Some("First line\nSecond line")
        );
        rb.push_committed("Third line");
        assert_eq!(
            rb.poll_changed().as_deref(),
            Some("Second line\nThird line")
        );
    }

    #[test]
    fn live_file_writer_supports_overwrite_and_append() {
        let base = std::env::temp_dir().join(format!(
            "obs_captions_live_txt_test_{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let ov_path = base.join("overwrite.txt");
        let ap_path = base.join("append.txt");

        {
            let mut w = LiveFileWriter::open(&ov_path, LiveTxtMode::Overwrite, 2).unwrap();
            assert_eq!(fs::read_to_string(&ov_path).unwrap(), "");
            w.append_line("One");
            w.append_line("Two");
            w.append_line("Three");
            assert_eq!(fs::read_to_string(&ov_path).unwrap(), "Two\nThree");
        }
        {
            let mut w = LiveFileWriter::open(&ap_path, LiveTxtMode::Append, 2).unwrap();
            w.append_line("First");
            w.append_line("Second");
            w.close();
            assert_eq!(fs::read_to_string(&ap_path).unwrap(), "First\nSecond\n");
        }
        let _ = fs::remove_dir_all(&base);
    }
}
