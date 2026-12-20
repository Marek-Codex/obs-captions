use crate::segmenter::FRAME_SAMPLES;

/// Pure-Rust neural Voice Activity Detector powered by `earshot` (zero ONNX Runtime DLL).
/// Operates strictly on 16 kHz mono 256-sample (16 ms) frames.
pub struct VadDetector {
    detector: earshot::Detector,
    threshold: f32,
}

impl VadDetector {
    pub fn new(threshold: f32) -> Self {
        Self {
            detector: earshot::Detector::default(),
            threshold: threshold.clamp(0.10, 0.90),
        }
    }

    pub fn set_threshold(&mut self, threshold: f32) {
        self.threshold = threshold.clamp(0.10, 0.90);
    }

    pub fn threshold(&self) -> f32 {
        self.threshold
    }

    pub fn reset(&mut self) {
        self.detector = earshot::Detector::default();
    }

    /// Returns `(is_speech, speech_probability)` for a 256-sample 16 kHz frame.
    pub fn evaluate(&mut self, frame: &[f32; FRAME_SAMPLES]) -> (bool, f32) {
        if frame.iter().any(|s| !s.is_finite()) {
            return (false, 0.0);
        }
        let prob = self.detector.predict_f32(frame).clamp(0.0, 1.0);
        (prob >= self.threshold, prob)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_scores_below_speech_threshold() {
        let mut vad = VadDetector::new(0.50);
        let silence = [0.0f32; FRAME_SAMPLES];
        let (is_speech, prob) = vad.evaluate(&silence);
        assert!(!is_speech, "silence triggered VAD: prob={prob}");
        assert!(prob < 0.50);
    }
}
