use std::cell::UnsafeCell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// Target sample rate expected by earshot VAD, Parakeet TDT v3, and Whisper.
pub const TARGET_SAMPLE_RATE: u32 = 16_000;

/// Second-order Direct Form II transposed biquad filter (zero heap allocs, stack only).
#[derive(Debug, Clone, Copy, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    fn highpass_butterworth(sample_rate: f64, cutoff_hz: f64) -> Self {
        let q = std::f64::consts::FRAC_1_SQRT_2;
        let w0 = 2.0 * std::f64::consts::PI * cutoff_hz / sample_rate;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q);
        let a0 = 1.0 + alpha;
        Self {
            b0: (((1.0 + cos_w0) * 0.5) / a0) as f32,
            b1: (-(1.0 + cos_w0) / a0) as f32,
            b2: (((1.0 + cos_w0) * 0.5) / a0) as f32,
            a1: ((-2.0 * cos_w0) / a0) as f32,
            a2: ((1.0 - alpha) / a0) as f32,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn lowpass_q(sample_rate: f64, cutoff_hz: f64, q: f64) -> Self {
        let w0 = 2.0 * std::f64::consts::PI * cutoff_hz / sample_rate;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q);
        let a0 = 1.0 + alpha;
        Self {
            b0: (((1.0 - cos_w0) * 0.5) / a0) as f32,
            b1: ((1.0 - cos_w0) / a0) as f32,
            b2: (((1.0 - cos_w0) * 0.5) / a0) as f32,
            a1: ((-2.0 * cos_w0) / a0) as f32,
            a2: ((1.0 - alpha) / a0) as f32,
            z1: 0.0,
            z2: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }

    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }
}

/// Realtime-safe mono preprocessor:
/// 80 Hz 2nd-order Butterworth HPF (kills DC, desk thumps, sub-bass rumble)
/// -> 4th-order Butterworth anti-aliasing LPF at 7.2 kHz (cascaded biquads)
/// -> fractional linear resampler to 16 kHz.
#[derive(Debug, Clone)]
pub struct AudioPreprocessor {
    in_rate: f64,
    step: f64,
    phase: f64,
    prev_sample: f32,
    has_prev: bool,
    hpf: Biquad,
    lpf1: Biquad,
    lpf2: Biquad,
}

impl AudioPreprocessor {
    pub fn new(input_sample_rate: u32) -> Self {
        let sr = (input_sample_rate.max(TARGET_SAMPLE_RATE)) as f64;
        // 4th-order Butterworth Q factors for two cascaded 2nd-order sections.
        const Q1: f64 = 0.541_196_100_146_197;
        const Q2: f64 = 1.306_562_964_876_376_6;
        let lpf_cutoff = 7_200.0_f64.min(sr * 0.45);
        Self {
            in_rate: sr,
            step: sr / TARGET_SAMPLE_RATE as f64,
            phase: 0.0,
            prev_sample: 0.0,
            has_prev: false,
            hpf: Biquad::highpass_butterworth(sr, 80.0),
            lpf1: Biquad::lowpass_q(sr, lpf_cutoff, Q1),
            lpf2: Biquad::lowpass_q(sr, lpf_cutoff, Q2),
        }
    }

    pub fn input_sample_rate(&self) -> u32 {
        self.in_rate as u32
    }

    pub fn reset(&mut self) {
        self.phase = 0.0;
        self.prev_sample = 0.0;
        self.has_prev = false;
        self.hpf.reset();
        self.lpf1.reset();
        self.lpf2.reset();
    }

    /// Processes planar float audio slices (1 or more channels of equal length)
    /// and invokes `on_sample` for every resampled 16 kHz mono sample.
    /// Zero heap allocations — safe for OBS audio capture callbacks.
    #[inline]
    pub fn process_planar<F>(&mut self, channels: &[&[f32]], frames: usize, mut on_sample: F)
    where
        F: FnMut(f32),
    {
        if channels.is_empty() || frames == 0 {
            return;
        }
        let inv_ch = 1.0 / channels.len() as f32;
        let passthrough_rate = (self.in_rate - TARGET_SAMPLE_RATE as f64).abs() < 1.0;

        for i in 0..frames {
            let mut sum = 0.0f32;
            for ch in channels {
                if let Some(&s) = ch.get(i) {
                    if s.is_finite() {
                        sum += s;
                    }
                }
            }
            let mono = sum * inv_ch;
            let filtered = if passthrough_rate {
                self.hpf.process(mono)
            } else {
                let hp = self.hpf.process(mono);
                let lp1 = self.lpf1.process(hp);
                self.lpf2.process(lp1)
            };

            if passthrough_rate {
                on_sample(filtered.clamp(-1.0, 1.0));
                continue;
            }

            if !self.has_prev {
                self.prev_sample = filtered;
                self.has_prev = true;
                self.phase = 0.0;
                on_sample(filtered.clamp(-1.0, 1.0));
                continue;
            }

            // Linear interpolation between prev_sample (t=0) and filtered (t=1).
            while self.phase <= 1.0 {
                let t = self.phase as f32;
                let out = self.prev_sample + (filtered - self.prev_sample) * t;
                on_sample(out.clamp(-1.0, 1.0));
                self.phase += self.step;
            }
            self.phase -= 1.0;
            self.prev_sample = filtered;
        }
    }
}

/// Bounded ring buffer for transferring 16 kHz mono samples from the OBS audio
/// thread to a VAD/segmenter worker thread. Drops oldest samples on overrun so
/// captions never accumulate stale backlog.
pub struct AudioRingBuffer {
    buf: VecDeque<f32>,
    cap: usize,
}

impl AudioRingBuffer {
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            buf: VecDeque::with_capacity(capacity),
            cap: capacity.max(256),
        }
    }

    pub fn push(&mut self, sample: f32) {
        if self.buf.len() >= self.cap {
            self.buf.pop_front();
        }
        self.buf.push_back(sample);
    }

    pub fn push_slice(&mut self, samples: &[f32]) {
        for &s in samples {
            self.push(s);
        }
    }

    pub fn len(&self) -> usize {
        self.buf.len()
    }

    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    pub fn clear(&mut self) {
        self.buf.clear();
    }

    pub fn pop_exact(&mut self, out: &mut [f32]) -> bool {
        if self.buf.len() < out.len() {
            return false;
        }
        for slot in out.iter_mut() {
            if let Some(s) = self.buf.pop_front() {
                *slot = s;
            }
        }
        true
    }
}

/// Lock-free, preallocated single-producer / single-consumer ring buffer for transferring
/// 16 kHz mono PCM samples from OBS's audio thread to the VAD/segmenter worker without
/// mutex contention, while counting overrun and contention drops explicitly.
pub struct SpscAudioRing {
    buf: Box<[UnsafeCell<f32>]>,
    mask: usize,
    cap: usize,
    head: AtomicUsize,
    tail: AtomicUsize,
    dropped_samples: AtomicU64,
    contention_drops: AtomicU64,
}

// SAFETY: `push` is exclusively called by one producer (OBS audio thread) and
// `pop_exact` / `clear_consumer` by one consumer (segmenter worker thread);
// Acquire/Release atomics on `head` and `tail` establish happens-before for every slot.
unsafe impl Send for SpscAudioRing {}
unsafe impl Sync for SpscAudioRing {}

impl SpscAudioRing {
    pub fn with_capacity(min_capacity: usize) -> Self {
        let cap = min_capacity.max(256).next_power_of_two();
        let buf: Vec<UnsafeCell<f32>> = (0..cap).map(|_| UnsafeCell::new(0.0)).collect();
        Self {
            buf: buf.into_boxed_slice(),
            mask: cap - 1,
            cap,
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
            dropped_samples: AtomicU64::new(0),
            contention_drops: AtomicU64::new(0),
        }
    }

    #[inline]
    pub fn push(&self, sample: f32) -> bool {
        let t = self.tail.load(Ordering::Relaxed);
        let h = self.head.load(Ordering::Acquire);
        if t.wrapping_sub(h) >= self.cap {
            self.dropped_samples.fetch_add(1, Ordering::Relaxed);
            return false;
        }
        unsafe {
            *self.buf[t & self.mask].get() = sample;
        }
        self.tail.store(t.wrapping_add(1), Ordering::Release);
        true
    }

    pub fn pop_exact(&self, out: &mut [f32]) -> bool {
        let h = self.head.load(Ordering::Relaxed);
        let t = self.tail.load(Ordering::Acquire);
        if t.wrapping_sub(h) < out.len() {
            return false;
        }
        for (i, slot) in out.iter_mut().enumerate() {
            *slot = unsafe { *self.buf[h.wrapping_add(i) & self.mask].get() };
        }
        self.head
            .store(h.wrapping_add(out.len()), Ordering::Release);
        true
    }

    pub fn clear_consumer(&self) {
        let t = self.tail.load(Ordering::Acquire);
        self.head.store(t, Ordering::Release);
    }

    pub fn len(&self) -> usize {
        let t = self.tail.load(Ordering::Acquire);
        let h = self.head.load(Ordering::Acquire);
        t.wrapping_sub(h)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn dropped_samples(&self) -> u64 {
        self.dropped_samples.load(Ordering::Relaxed)
    }

    pub fn record_contention_drop(&self, frames: u64) {
        self.contention_drops.fetch_add(frames, Ordering::Relaxed);
    }

    pub fn contention_drops(&self) -> u64 {
        self.contention_drops.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resamples_48k_and_44k_to_16k_accurately() {
        for &sr in &[48_000u32, 44_100u32, 96_000u32] {
            let mut prep = AudioPreprocessor::new(sr);
            let input = vec![0.0f32; sr as usize];
            let mut out = Vec::new();
            prep.process_planar(&[&input], input.len(), |s| out.push(s));
            let diff = (out.len() as i64 - 16_000i64).abs();
            assert!(diff <= 5, "sr={sr} produced {} samples", out.len());
        }
    }

    #[test]
    fn spsc_ring_concurrent_streaming_and_overrun_counter() {
        use std::sync::Arc;
        use std::thread;

        let ring = Arc::new(SpscAudioRing::with_capacity(512));
        // Overfill synchronously first to verify overrun accounting.
        let mut rejected = 0u64;
        for i in 0..600usize {
            if !ring.push(i as f32) {
                rejected += 1;
            }
        }
        assert!(rejected > 0);
        assert_eq!(ring.dropped_samples(), rejected);
        ring.clear_consumer();
        assert!(ring.is_empty());

        // Concurrent producer -> consumer integrity check.
        let prod = Arc::clone(&ring);
        let total = 8_192usize;
        let p = thread::spawn(move || {
            for i in 0..total {
                while !prod.push(i as f32) {
                    thread::yield_now();
                }
            }
        });
        let mut out = [0.0f32; 256];
        let mut read = 0usize;
        while read < total {
            if ring.pop_exact(&mut out) {
                for (j, &v) in out.iter().enumerate() {
                    assert_eq!(v, (read + j) as f32);
                }
                read += out.len();
            } else {
                thread::yield_now();
            }
        }
        p.join().unwrap();
        assert_eq!(read, total);
    }

    #[test]
    fn mid_sentence_mute_transition_clears_active_segment_immediately() {
        use crate::segmenter::{SegmenterConfig, SpeechSegmenter, FRAME_SAMPLES};
        use crate::settings::ResponseSpeed;
        use crate::vad::VadDetector;

        let ring = SpscAudioRing::with_capacity(4096);
        let mut seg = SpeechSegmenter::new(SegmenterConfig::for_speed(ResponseSpeed::Balanced, true));
        let mut vad = VadDetector::new(0.5);
        let speech_frame = [0.25f32; FRAME_SAMPLES];
        for i in 0..10 {
            let _ = seg.push_frame(&speech_frame, true, 0.95, true, i as f64 * 0.016, true);
        }
        assert!(ring.push(0.5));
        // Simulate mute gate closing with no subsequent audio arriving from OBS.
        ring.clear_consumer();
        seg.reset();
        vad.reset();
        assert!(ring.is_empty());
        let mut frame = [0.0f32; FRAME_SAMPLES];
        assert!(!ring.pop_exact(&mut frame));
    }

    #[test]
    fn hpf_attenuates_dc_and_passes_voice_band() {
        let mut prep = AudioPreprocessor::new(48_000);
        // Settle DC
        let dc = vec![0.5f32; 48_000];
        let mut out_dc = Vec::new();
        prep.process_planar(&[&dc], dc.len(), |s| out_dc.push(s));
        let tail_max = out_dc[12_000..].iter().fold(0.0f32, |m, &x| m.max(x.abs()));
        assert!(tail_max < 0.01, "DC tail too large: {tail_max}");

        // 1 kHz sine should pass cleanly
        prep.reset();
        let sine: Vec<f32> = (0..48_000)
            .map(|i| 0.5 * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48_000.0).sin())
            .collect();
        let mut out_sine = Vec::new();
        prep.process_planar(&[&sine], sine.len(), |s| out_sine.push(s));
        let peak = out_sine[4_000..]
            .iter()
            .fold(0.0f32, |m, &x| m.max(x.abs()));
        assert!(
            peak > 0.40 && peak < 0.55,
            "1 kHz sine peak unexpected: {peak}"
        );
    }

    #[test]
    fn lpf_attenuates_nyquist_aliasing_tone() {
        let mut prep = AudioPreprocessor::new(48_000);
        // 18 kHz tone would alias down to 2 kHz at 16 kHz without anti-aliasing LPF.
        let high: Vec<f32> = (0..48_000)
            .map(|i| 0.5 * (2.0 * std::f32::consts::PI * 18_000.0 * i as f32 / 48_000.0).sin())
            .collect();
        let mut out = Vec::new();
        prep.process_planar(&[&high], high.len(), |s| out.push(s));
        let rms: f32 =
            (out[4_000..].iter().map(|&x| x * x).sum::<f32>() / (out.len() - 4_000) as f32).sqrt();
        assert!(rms < 0.01, "18 kHz tone leaked through LPF: rms={rms}");
    }

    #[test]
    fn ring_buffer_drops_oldest_when_full() {
        let mut rb = AudioRingBuffer::with_capacity(256);
        for i in 0..300 {
            rb.push(i as f32);
        }
        assert_eq!(rb.len(), 256);
        let mut out = [0.0f32; 4];
        assert!(rb.pop_exact(&mut out));
        assert_eq!(out, [44.0, 45.0, 46.0, 47.0]);
    }
}
