use serde::{Deserialize, Serialize};

/// Rejects common Whisper/Parakeet non-speech hallucinations and looping artifacts.
pub fn is_hallucination(
    text: &str,
    avg_prob: f32,
    no_speech_prob: f32,
    suppress_nst: bool,
) -> bool {
    if avg_prob < 0.10 {
        return true;
    }
    if no_speech_prob >= 0.60 && avg_prob < 0.75 {
        return true;
    }

    let trimmed = text.trim();
    if trimmed.is_empty() {
        return true;
    }

    // Vulkan backend sometimes emits U+2026 ellipsis instead of ASCII "...".
    let normalized = trimmed.replace('\u{2026}', "...");

    if is_repetitive_artifact(&normalized) {
        return true;
    }

    // Only dots, dashes, and whitespace.
    if normalized.chars().all(|c| matches!(c, '.' | '-' | ' ')) {
        return true;
    }

    // Repeated prefix loop (e.g., "Thank you. Thank you. Thank you. Thank you.")
    if has_repeated_prefix_loop(&normalized) {
        return true;
    }

    let lower = normalized.to_ascii_lowercase();

    if suppress_nst {
        const KNOWN_NST: &[&str] = &[
            "[blank_audio]",
            "(silence)",
            "(music)",
            "[music]",
            "(background noise)",
            "[noise]",
            "[laughter]",
            "[laughing]",
            "(laughter)",
            "(laughing)",
            "[singing]",
            "(singing)",
            "(applause)",
            "[applause]",
            "(crowd)",
            "[crowd]",
        ];
        if KNOWN_NST.contains(&lower.as_str()) {
            return true;
        }
    }

    if avg_prob < 0.45 {
        const LOW_CONF_SPAM: &[&str] = &[
            "thanks for watching",
            "like and subscribe",
            "subscribe to the channel",
            "see you next time",
        ];
        if LOW_CONF_SPAM.iter().any(|p| lower.contains(p)) {
            return true;
        }
    }

    // Acoustic-confidence-gated CTA suppression: genuine streamer sign-offs
    // survive because greedy decoding (temperature_inc = 0.0) keeps real speech
    // well above these cutoffs while hallucinated CTAs score low.
    let acoustically_weak = avg_prob < 0.55 && no_speech_prob >= 0.50;
    if acoustically_weak {
        const CTA_PHRASES: &[&str] = &[
            "thanks for watching",
            "please subscribe",
            "subscribe and like",
            "hit that like",
        ];
        if CTA_PHRASES.iter().any(|p| lower.contains(p)) {
            return true;
        }
        if lower.matches("thanks for watching").count() >= 2 {
            return true;
        }
    }

    false
}

/// Detects sustained single-char runs, repeating compact motifs, or runaway short-word loops.
pub fn is_repetitive_artifact(text: &str) -> bool {
    let compact: Vec<char> = text
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if compact.is_empty() {
        return false;
    }

    // Sustained vowel/character run (>= 10 identical chars).
    let mut run = 1usize;
    for w in compact.windows(2) {
        if w[0] == w[1] {
            run += 1;
            if run >= 10 {
                return true;
            }
        } else {
            run = 1;
        }
    }

    // Repeating compact pattern (>= 4 reps covering >= 75%).
    if compact.len() >= 8 {
        let max_unit = (compact.len() / 4).min(24);
        for unit_len in 1..=max_unit {
            let unit = &compact[..unit_len];
            let mut reps = 0usize;
            let mut offset = 0usize;
            while offset + unit_len <= compact.len() && &compact[offset..offset + unit_len] == unit
            {
                reps += 1;
                offset += unit_len;
            }
            if reps >= 4 && offset * 100 / compact.len() >= 75 {
                return true;
            }
        }
    }

    // Short-word vocalization loops ("ha ha ha ha" or "ba da da da ...").
    let words = lowercase_alpha_words(text);
    if has_runaway_short_word_loop(&words) {
        return true;
    }
    if words.len() >= 4 && words[0].len() <= 3 && words.iter().all(|w| w == &words[0]) {
        return true;
    }

    false
}

fn has_repeated_prefix_loop(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() < 8 {
        return false;
    }
    let max_tok = (bytes.len() / 4).min(40);
    for tok in 2..=max_tok {
        let unit = &bytes[..tok];
        let mut count = 0usize;
        let mut p = 0usize;
        while p + tok <= bytes.len() && &bytes[p..p + tok] == unit {
            count += 1;
            p += tok;
        }
        if count >= 4 && count * tok * 100 / bytes.len() >= 75 {
            return true;
        }
    }
    false
}

fn lowercase_alpha_words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphabetic() {
            cur.push(ch.to_ascii_lowercase());
        } else if !cur.is_empty() {
            words.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words
}

fn has_runaway_short_word_loop(words: &[String]) -> bool {
    let mut run = 0usize;
    for (i, w) in words.iter().enumerate() {
        if w.len() > 3 {
            run = 0;
            continue;
        }
        run = if i > 0 && w == &words[i - 1] {
            run + 1
        } else {
            1
        };
        if run >= 8 {
            return true;
        }
    }
    false
}

/// Cleans leading/trailing whitespace and capitalizes the first ASCII character.
pub fn normalize_caption_text(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut chars = trimmed.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::with_capacity(trimmed.len());
    out.push(first.to_ascii_uppercase());
    out.push_str(chars.as_str());
    out
}

/// LocalAgreement-2 prefix smoother for rolling live partial captions.
/// Keeps words stable across consecutive partial decodes so viewers don't see
/// jittery mid-sentence rewriting.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct PartialStabilizer {
    prev_words: Vec<String>,
    committed_count: usize,
}

impl PartialStabilizer {
    pub fn reset(&mut self) {
        self.prev_words.clear();
        self.committed_count = 0;
    }

    /// Feed the latest decoded hypothesis for the active utterance.
    /// Returns the stabilized display text (committed prefix + current tentative tail).
    pub fn update(&mut self, hypothesis: &str) -> String {
        let words: Vec<String> = hypothesis
            .split_whitespace()
            .map(ToOwned::to_owned)
            .collect();
        if words.is_empty() {
            return String::new();
        }
        if self.prev_words.is_empty() {
            self.prev_words = words;
            return normalize_caption_text(&self.prev_words.join(" "));
        }

        let common = self
            .prev_words
            .iter()
            .zip(words.iter())
            .take_while(|(a, b)| a.eq_ignore_ascii_case(b))
            .count();

        if common > self.committed_count {
            self.committed_count = common;
        }

        // Preserve stable prefix words from previous pass when new pass agrees on length.
        let mut out = Vec::with_capacity(words.len());
        let stable_len = self
            .committed_count
            .min(self.prev_words.len())
            .min(words.len());
        for w in &self.prev_words[..stable_len] {
            out.push(w.as_str());
        }
        for w in &words[stable_len..] {
            out.push(w.as_str());
        }

        let display = normalize_caption_text(&out.join(" "));
        self.prev_words = words;
        display
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_silence_hallucinations_and_loops() {
        assert!(is_hallucination("[BLANK_AUDIO]", 0.9, 0.1, true));
        assert!(!is_hallucination("[laughter]", 0.9, 0.1, false));
        assert!(is_hallucination("... ... ...", 0.9, 0.1, true));
        assert!(is_hallucination(
            "Thank you. Thank you. Thank you. Thank you.",
            0.9,
            0.1,
            true
        ));
        assert!(is_hallucination("ha ha ha ha", 0.9, 0.1, true));
        assert!(is_hallucination("aaaaaaaaaaaa", 0.9, 0.1, true));
        assert!(is_hallucination("Thanks for watching!", 0.35, 0.2, true));
        assert!(is_hallucination("Thanks for watching!", 0.50, 0.65, true));
    }

    #[test]
    fn preserves_real_streamer_speech() {
        assert!(!is_hallucination(
            "Thanks for watching, everyone!",
            0.88,
            0.15,
            true
        ));
        assert!(!is_hallucination("No, no, no!", 0.92, 0.05, true));
        assert!(!is_hallucination(
            "Let's push B site right now.",
            0.91,
            0.02,
            true
        ));
    }

    #[test]
    fn local_agreement_stabilizes_partial_prefix() {
        let mut s = PartialStabilizer::default();
        assert_eq!(s.update("hello world this is"), "Hello world this is");
        assert_eq!(
            s.update("hello world this is a test"),
            "Hello world this is a test"
        );
        s.reset();
        assert_eq!(s.update("fresh utterance"), "Fresh utterance");
    }
}
