use crate::settings::ResponseSpeed;
use std::collections::VecDeque;

/// VAD frame size in samples (16 ms at 16 kHz).
pub const FRAME_SAMPLES: usize = 256;
pub const SAMPLE_RATE: f64 = 16_000.0;
pub const FRAME_SEC: f64 = FRAME_SAMPLES as f64 / SAMPLE_RATE;

/// Events produced by `SpeechSegmenter` as 16 ms frames arrive.
#[derive(Debug, Clone)]
pub enum SegmentEvent {
    /// Rolling hypothesis while speech is still ongoing (only when live partials enabled).
    Partial {
        audio: Vec<f32>,
        start_sec: f64,
        duration_sec: f64,
    },
    /// Completed utterance ready for final transcription and permanent outputs.
    Final {
        audio: Vec<f32>,
        start_sec: f64,
        end_sec: f64,
    },
}

#[derive(Debug, Clone, Copy)]
pub struct SegmenterConfig {
    pub pre_roll_frames: usize,
    pub onset_frames: usize,
    pub silence_end_frames: usize,
    pub min_chunk_samples: usize,
    pub soft_split_samples: usize,
    pub max_split_samples: usize,
    pub hard_cap_samples: usize,
    pub micro_pause_frames: usize,
    pub carry_over_samples: usize,
    pub live_partials: bool,
    pub partial_min_samples: usize,
    pub partial_interval_frames: usize,
}

impl SegmenterConfig {
    pub fn for_speed(speed: ResponseSpeed, live_partials: bool) -> Self {
        let (pre_roll_frames, silence_end_frames, min_chunk_samples) = match speed {
            ResponseSpeed::Fast => (19, 25, 16_000 * 9 / 20), // 304ms pre, 400ms sil, 0.45s min
            ResponseSpeed::Balanced => (24, 35, 16_000 * 3 / 5), // 384ms pre, 560ms sil, 0.60s min
            ResponseSpeed::Accurate => (30, 50, 16_000 * 3 / 4), // 480ms pre, 800ms sil, 0.75s min
        };
        Self {
            pre_roll_frames,
            onset_frames: 12, // 192ms onset confirmation w/ -1 soft decay
            silence_end_frames,
            min_chunk_samples,
            soft_split_samples: 16_000 * 11 / 2,   // 5.5s
            max_split_samples: 16_000 * 9,         // 9.0s
            hard_cap_samples: 16_000 * 10,         // 10.0s hard cap
            micro_pause_frames: 8,                 // 128ms breath / micro-pause
            carry_over_samples: 16_000 * 16 / 100, // 160ms overlap tail on forced splits
            live_partials,
            partial_min_samples: 16_000 * 64 / 100, // 640ms before first live partial
            partial_interval_frames: 34,            // ~544ms between partial updates
        }
    }
}

/// Pure-Rust streaming speech segmenter with:
/// - pre-roll accumulation (prevents clipped first consonants)
/// - onset confirmation with soft `-1` decay (rejects desk thumps & keyboard clacks)
/// - non-blocking live partial scheduling (gated by caller's `worker_busy` flag)
/// - smart continuous-speech valley splitting (5.5s–9.0s micro-pause, 10.0s hard cap)
pub struct SpeechSegmenter {
    cfg: SegmenterConfig,
    pre_roll: VecDeque<[f32; FRAME_SAMPLES]>,
    speech_buf: Vec<f32>,
    in_speech: bool,
    onset_count: usize,
    silence_count: usize,
    low_vad_run: usize,
    frames_since_partial: usize,
    chunk_start_sec: f64,
    vad_confirmed: bool,
}

impl SpeechSegmenter {
    pub fn new(cfg: SegmenterConfig) -> Self {
        Self {
            cfg,
            pre_roll: VecDeque::with_capacity(cfg.pre_roll_frames + 2),
            speech_buf: Vec::with_capacity(cfg.hard_cap_samples),
            in_speech: false,
            onset_count: 0,
            silence_count: 0,
            low_vad_run: 0,
            frames_since_partial: 0,
            chunk_start_sec: 0.0,
            vad_confirmed: false,
        }
    }

    pub fn in_speech(&self) -> bool {
        self.in_speech
    }

    pub fn buffered_seconds(&self) -> f64 {
        self.speech_buf.len() as f64 / SAMPLE_RATE
    }

    pub fn reset(&mut self) {
        self.pre_roll.clear();
        self.speech_buf.clear();
        self.in_speech = false;
        self.onset_count = 0;
        self.silence_count = 0;
        self.low_vad_run = 0;
        self.frames_since_partial = 0;
        self.vad_confirmed = false;
    }

    /// Push one 16 ms (256-sample) frame and its VAD speech verdict.
    /// `now_sec` is the monotonic clock timestamp at the end of this frame.
    /// `allow_partial` should be `true` only when the ASR worker is idle.
    pub fn push_frame(
        &mut self,
        frame: &[f32; FRAME_SAMPLES],
        is_speech: bool,
        vad_prob: f32,
        vad_active: bool,
        now_sec: f64,
        allow_partial: bool,
    ) -> Option<SegmentEvent> {
        if !self.in_speech {
            self.pre_roll.push_back(*frame);
            while self.pre_roll.len() > self.cfg.pre_roll_frames {
                self.pre_roll.pop_front();
            }

            if is_speech {
                self.onset_count += 1;
                if self.onset_count < self.cfg.onset_frames {
                    return None;
                }
            } else {
                // Soft decay so a single dropped frame doesn't clip a soft onset.
                self.onset_count = self.onset_count.saturating_sub(1);
                return None;
            }

            // Open speech segment, prepending accumulated pre-roll.
            self.in_speech = true;
            self.onset_count = 0;
            self.silence_count = 0;
            self.low_vad_run = 0;
            self.frames_since_partial = 0;
            self.vad_confirmed = vad_active;
            self.speech_buf.clear();
            for old in &self.pre_roll {
                self.speech_buf.extend_from_slice(old);
            }
            let pre_sec = self.speech_buf.len() as f64 / SAMPLE_RATE;
            self.chunk_start_sec = (now_sec - pre_sec).max(0.0);
            self.pre_roll.clear();
        } else {
            self.speech_buf.extend_from_slice(frame);
            if is_speech {
                self.vad_confirmed = self.vad_confirmed || vad_active;
                self.silence_count = 0;
            } else {
                self.silence_count += 1;
            }
        }

        if vad_prob < 0.35 || !is_speech {
            self.low_vad_run += 1;
        } else {
            self.low_vad_run = 0;
        }

        let buf_len = self.speech_buf.len();

        // 1. Check natural pause endpointing.
        let natural_end = self.silence_count >= self.cfg.silence_end_frames;
        // 2. Check smart micro-pause valley split for continuous speech (5.5s..9.0s).
        let valley_split = buf_len >= self.cfg.soft_split_samples
            && (self.low_vad_run >= self.cfg.micro_pause_frames
                || (buf_len >= self.cfg.max_split_samples && !is_speech));
        // 3. Hard ceiling (10.0s) so captions never stall during a non-stop monologue.
        let hard_split = buf_len >= self.cfg.hard_cap_samples;

        if natural_end || valley_split || hard_split {
            let carry = if (valley_split || hard_split) && !natural_end {
                let take = self.cfg.carry_over_samples.min(self.speech_buf.len());
                self.speech_buf[self.speech_buf.len() - take..].to_vec()
            } else {
                Vec::new()
            };

            let end_sec = self.chunk_start_sec + buf_len as f64 / SAMPLE_RATE;
            let finished = std::mem::replace(
                &mut self.speech_buf,
                Vec::with_capacity(self.cfg.hard_cap_samples),
            );
            let vad_ok = self.vad_confirmed;

            if !carry.is_empty() {
                // Keep speaking seamlessly with small tail overlap.
                let carry_sec = carry.len() as f64 / SAMPLE_RATE;
                self.speech_buf = carry;
                self.chunk_start_sec = (end_sec - carry_sec).max(0.0);
                self.silence_count = 0;
                self.low_vad_run = 0;
                self.frames_since_partial = 0;
            } else {
                self.in_speech = false;
                self.silence_count = 0;
                self.low_vad_run = 0;
                self.frames_since_partial = 0;
                self.vad_confirmed = false;
            }

            if finished.len() >= self.cfg.min_chunk_samples && is_usable_audio(&finished, vad_ok) {
                let start_sec = if !self.in_speech {
                    self.chunk_start_sec
                } else {
                    end_sec - finished.len() as f64 / SAMPLE_RATE
                }
                .max(0.0);
                return Some(SegmentEvent::Final {
                    audio: finished,
                    start_sec,
                    end_sec,
                });
            }
            return None;
        }

        // 4. Rolling live partial emission when worker is idle.
        self.frames_since_partial += 1;
        if self.cfg.live_partials
            && allow_partial
            && is_speech
            && buf_len >= self.cfg.partial_min_samples
            && self.frames_since_partial >= self.cfg.partial_interval_frames
        {
            self.frames_since_partial = 0;
            return Some(SegmentEvent::Partial {
                audio: self.speech_buf.clone(),
                start_sec: self.chunk_start_sec,
                duration_sec: buf_len as f64 / SAMPLE_RATE,
            });
        }

        None
    }

    /// Flush any buffered speech on shutdown/stop.
    pub fn flush(&mut self) -> Option<SegmentEvent> {
        if !self.in_speech {
            return None;
        }
        let buf_len = self.speech_buf.len();
        let start = self.chunk_start_sec;
        let end = start + buf_len as f64 / SAMPLE_RATE;
        let vad_ok = self.vad_confirmed;
        let finished = std::mem::take(&mut self.speech_buf);
        self.reset();
        if buf_len >= self.cfg.min_chunk_samples && is_usable_audio(&finished, vad_ok) {
            Some(SegmentEvent::Final {
                audio: finished,
                start_sec: start,
                end_sec: end,
            })
        } else {
            None
        }
    }
}

pub fn is_usable_audio(samples: &[f32], vad_confirmed: bool) -> bool {
    if samples.is_empty() {
        return false;
    }
    let mut sum_abs = 0.0f64;
    let mut peak = 0.0f32;
    for &s in samples {
        if !s.is_finite() {
            return false;
        }
        let a = s.abs();
        sum_abs += a as f64;
        peak = peak.max(a);
    }
    if vad_confirmed {
        peak > 0.000_01
    } else {
        (sum_abs / samples.len() as f64) >= 0.006 && peak >= 0.02
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_short_transient_clicks() {
        let mut seg =
            SpeechSegmenter::new(SegmenterConfig::for_speed(ResponseSpeed::Balanced, true));
        let frame = [0.2f32; FRAME_SAMPLES];
        // 5 frames = 80 ms keyboard click < 192 ms onset requirement
        for i in 0..5 {
            assert!(seg
                .push_frame(&frame, true, 0.9, true, i as f64 * FRAME_SEC, true)
                .is_none());
        }
        assert!(!seg.in_speech());
    }

    #[test]
    fn emits_partial_then_final_on_silence() {
        let mut seg = SpeechSegmenter::new(SegmenterConfig::for_speed(ResponseSpeed::Fast, true));
        let frame = [0.15f32; FRAME_SAMPLES];
        let mut saw_partial = false;
        let mut saw_final = false;
        let mut t = 0.0;
        for _ in 0..70 {
            t += FRAME_SEC;
            if let Some(ev) = seg.push_frame(&frame, true, 0.95, true, t, true) {
                if matches!(ev, SegmentEvent::Partial { .. }) {
                    saw_partial = true;
                }
            }
        }
        assert!(saw_partial, "expected at least one live partial");
        for _ in 0..40 {
            t += FRAME_SEC;
            if let Some(SegmentEvent::Final { audio, .. }) =
                seg.push_frame(&[0.0; FRAME_SAMPLES], false, 0.05, true, t, true)
            {
                assert!(audio.len() > 16_000);
                saw_final = true;
                break;
            }
        }
        assert!(saw_final, "expected final utterance on trailing silence");
    }

    #[test]
    fn splits_long_continuous_speech_on_micro_pause() {
        let mut seg =
            SpeechSegmenter::new(SegmenterConfig::for_speed(ResponseSpeed::Balanced, false));
        let speech = [0.15f32; FRAME_SAMPLES];
        let pause = [0.02f32; FRAME_SAMPLES];
        let mut t = 0.0;
        // ~6 seconds of speech
        for _ in 0..380 {
            t += FRAME_SEC;
            let _ = seg.push_frame(&speech, true, 0.9, true, t, false);
        }
        let mut split_happened = false;
        for _ in 0..10 {
            t += FRAME_SEC;
            if let Some(SegmentEvent::Final { audio, .. }) =
                seg.push_frame(&pause, false, 0.1, true, t, false)
            {
                assert!(audio.len() >= 16_000 * 5);
                split_happened = true;
                break;
            }
        }
        assert!(
            split_happened,
            "expected micro-pause valley split between 5.5s and 9s"
        );
        assert!(
            seg.in_speech(),
            "segmenter should carry over seamlessly into next chunk"
        );
    }
}
