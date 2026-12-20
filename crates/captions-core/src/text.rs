use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TextCase {
    #[default]
    Normal,
    Uppercase,
    Lowercase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ProfanityMode {
    FullReplace,
    #[default]
    Asterisk,
    Cartoon,
    FirstDash,
    RandomSymbols,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfanitySettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub mode: ProfanityMode,
    #[serde(default = "default_replacement")]
    pub custom_replacement: String,
    #[serde(default)]
    pub extra_words: Vec<String>,
}

fn default_replacement() -> String {
    "[REDACTED]".to_string()
}

impl Default for ProfanitySettings {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: ProfanityMode::Asterisk,
            custom_replacement: default_replacement(),
            extra_words: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WordFilterRule {
    pub find: String,
    pub replace: String,
}

const BUILTIN_PROFANITY_ROOTS: &[&str] = &[
    "fuck",
    "shit",
    "bitch",
    "cunt",
    "cock",
    "dick",
    "piss",
    "arse",
    "twat",
    "wank",
    "slut",
    "whore",
    "prick",
    "damn",
    "crap",
    "hell",
    "turd",
    "poop",
    "bastard",
    "asshole",
    "douchebag",
    "motherfucker",
];

const KNOWN_SUFFIXES: &[&str] = &[
    "ing", "ings", "ingly", "ed", "er", "ers", "est", "s", "es", "ly", "head", "wad", "face",
    "wit", "tard",
];

const STOPWORDS: &[&str] = &[
    "a",
    "an",
    "and",
    "the",
    "to",
    "of",
    "for",
    "in",
    "on",
    "with",
    "im",
    "i'm",
    "ive",
    "i've",
    "hes",
    "he's",
    "shes",
    "she's",
    "theyre",
    "they're",
    "were",
    "we're",
    "youre",
    "you're",
    "oh",
    "ooh",
    "ah",
    "uh",
    "um",
    "hey",
    "okay",
    "ok",
    "alright",
    "alrighty",
    "thanks",
    "thank",
    "watching",
    "please",
    "subscribe",
    "like",
    "share",
];

#[derive(Debug, Clone, Default)]
pub struct TextProcessor {
    rules: Vec<WordFilterRule>,
    vocab_entries: Vec<String>,
    profanity: ProfanitySettings,
    text_case: TextCase,
    rng_state: u64,
}

impl TextProcessor {
    pub fn new(
        rules: Vec<WordFilterRule>,
        vocabulary: &str,
        profanity: ProfanitySettings,
        text_case: TextCase,
    ) -> Self {
        Self {
            rules,
            vocab_entries: parse_vocabulary_entries(vocabulary),
            profanity,
            text_case,
            rng_state: 0x9E37_79B9_7F4A_7C15,
        }
    }

    pub fn build_whisper_prompt(&self) -> String {
        if self.vocab_entries.is_empty() {
            return String::new();
        }
        let mut parts = Vec::new();
        for entry in &self.vocab_entries {
            if !entry.is_empty() && entry.len() <= 48 {
                parts.push(entry.as_str());
                if parts.len() >= 8 {
                    break;
                }
            }
        }
        if parts.is_empty() {
            String::new()
        } else {
            format!("Preferred names and spellings: {}", parts.join("; "))
        }
    }

    /// Runs: 1) word-edge replacements -> 2) fuzzy vocabulary correction ->
    /// 3) second replacement pass -> 4) 5-mode suffix-aware profanity filter.
    pub fn apply(&mut self, input: &str) -> String {
        if input.is_empty() {
            return String::new();
        }
        let mut out = apply_rules(input, &self.rules);
        if !self.vocab_entries.is_empty() {
            out = apply_vocabulary_corrections(&out, &self.vocab_entries);
            out = apply_rules(&out, &self.rules);
        }
        out = apply_profanity(&out, &self.profanity, &mut self.rng_state);
        match self.text_case {
            TextCase::Normal => out,
            TextCase::Uppercase => out.to_uppercase(),
            TextCase::Lowercase => out.to_lowercase(),
        }
    }
}

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '\'' || c == '-'
}

fn apply_rules(text: &str, rules: &[WordFilterRule]) -> String {
    let mut current = text.to_string();
    for rule in rules {
        if !rule.find.is_empty() {
            current = replace_all_word_ci(&current, &rule.find, &rule.replace);
        }
    }
    current
}

fn replace_all_word_ci(text: &str, find: &str, replace: &str) -> String {
    let t_lower = text.to_ascii_lowercase();
    let f_lower = find.to_ascii_lowercase();
    if f_lower.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut pos = 0usize;
    let t_bytes = text.as_bytes();
    while pos < text.len() {
        let Some(rel) = t_lower[pos..].find(&f_lower) else {
            out.push_str(&text[pos..]);
            break;
        };
        let found = pos + rel;
        let end = found + f_lower.len();
        let left_ok = found == 0 || !is_word_char(t_bytes[found - 1] as char);
        let right_ok = end >= t_bytes.len() || !is_word_char(t_bytes[end] as char);
        if left_ok && right_ok {
            out.push_str(&text[pos..found]);
            out.push_str(replace);
            pos = end;
        } else {
            // Advance safely on a UTF-8 char boundary.
            let next_char_len = text[found..].chars().next().map_or(1, char::len_utf8);
            out.push_str(&text[pos..found + next_char_len]);
            pos = found + next_char_len;
        }
    }
    out
}

fn normalize_phrase(s: &str) -> String {
    let mut out = String::new();
    let mut last_space = false;
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_space = false;
        } else if !last_space && !out.is_empty() {
            out.push(' ');
            last_space = true;
        }
    }
    out.trim().to_string()
}

fn sanitize_vocab_entry(entry: &str) -> String {
    let trimmed = entry.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let stopwords: HashSet<&str> = STOPWORDS.iter().copied().collect();
    let mut raw_tokens = Vec::new();
    let mut cur = String::new();
    for ch in trimmed.chars() {
        if ch.is_ascii_alphanumeric() || ch == '\'' || ch == '-' {
            cur.push(ch);
        } else if !cur.is_empty() {
            raw_tokens.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        raw_tokens.push(cur);
    }
    if raw_tokens.is_empty() {
        return String::new();
    }

    let preferred: Vec<&String> = raw_tokens
        .iter()
        .filter(|tok| {
            let norm = normalize_phrase(tok);
            !norm.is_empty()
                && !stopwords.contains(norm.as_str())
                && tok.chars().any(|c| c.is_ascii_uppercase())
        })
        .collect();

    let source: Vec<&str> = if preferred.is_empty() {
        raw_tokens.iter().map(String::as_str).collect()
    } else {
        preferred.into_iter().map(String::as_str).collect()
    };

    let mut kept = Vec::new();
    for tok in source {
        let norm = normalize_phrase(tok);
        if norm.len() < 2 || stopwords.contains(norm.as_str()) {
            continue;
        }
        kept.push(tok.trim_end_matches(['.', '!', '?', ',', ';', ':']));
        if kept.len() >= 3 {
            break;
        }
    }
    kept.join(" ").trim().to_string()
}

pub fn parse_vocabulary_entries(vocab: &str) -> Vec<String> {
    let mut entries = Vec::new();
    for line in vocab.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if t.contains(',') {
            for part in t.split(',') {
                let s = sanitize_vocab_entry(part);
                if !s.is_empty() {
                    entries.push(s);
                }
            }
        } else {
            let s = sanitize_vocab_entry(t);
            if !s.is_empty() {
                entries.push(s);
            }
        }
    }
    entries
}

fn levenshtein(a: &str, b: &str) -> usize {
    let ac: Vec<char> = a.chars().collect();
    let bc: Vec<char> = b.chars().collect();
    if ac.is_empty() {
        return bc.len();
    }
    if bc.is_empty() {
        return ac.len();
    }
    let mut prev: Vec<usize> = (0..=bc.len()).collect();
    let mut curr = vec![0usize; bc.len() + 1];
    for (i, &ca) in ac.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &cb) in bc.iter().enumerate() {
            let cost = usize::from(ca != cb);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[bc.len()]
}

fn soundex(s: &str) -> String {
    let norm = normalize_phrase(s);
    let mut chars = norm.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let code = |c: char| -> char {
        match c {
            'b' | 'f' | 'p' | 'v' => '1',
            'c' | 'g' | 'j' | 'k' | 'q' | 's' | 'x' | 'z' => '2',
            'd' | 't' => '3',
            'l' => '4',
            'm' | 'n' => '5',
            'r' => '6',
            _ => '0',
        }
    };
    let mut out = String::with_capacity(4);
    out.push(first.to_ascii_uppercase());
    let mut last = code(first);
    for ch in chars {
        if !ch.is_ascii_alphabetic() {
            continue;
        }
        let c = code(ch);
        if c != '0' && c != last {
            out.push(c);
            if out.len() == 4 {
                break;
            }
        }
        last = c;
    }
    while out.len() < 4 {
        out.push('0');
    }
    out
}

fn bigram_dice(a: &str, b: &str) -> f64 {
    let ab: Vec<u8> = a.bytes().collect();
    let bb: Vec<u8> = b.bytes().collect();
    if ab.len() < 2 || bb.len() < 2 {
        return 0.0;
    }
    let mut ga: Vec<[u8; 2]> = ab.windows(2).map(|w| [w[0], w[1]]).collect();
    let mut gb: Vec<[u8; 2]> = bb.windows(2).map(|w| [w[0], w[1]]).collect();
    ga.sort_unstable();
    gb.sort_unstable();
    let (mut i, mut j, mut overlap) = (0usize, 0usize, 0usize);
    while i < ga.len() && j < gb.len() {
        match ga[i].cmp(&gb[j]) {
            std::cmp::Ordering::Equal => {
                overlap += 1;
                i += 1;
                j += 1;
            }
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
        }
    }
    (2.0 * overlap as f64) / (ga.len() + gb.len()) as f64
}

fn vocab_similarity(candidate: &str, target: &str) -> f64 {
    let max_len = candidate.len().max(target.len());
    if max_len == 0 {
        return 0.0;
    }
    let mut score = 1.0 - (levenshtein(candidate, target) as f64 / max_len as f64);
    if candidate.len() <= 12 && target.len() <= 12 && soundex(candidate) == soundex(target) {
        score += 0.18;
    }
    if bigram_dice(candidate, target) >= 0.50 {
        score += 0.16;
    }
    let cc: String = candidate.chars().filter(|c| !c.is_whitespace()).collect();
    let tc: String = target.chars().filter(|c| !c.is_whitespace()).collect();
    if cc != candidate || tc != target {
        let cm = cc.len().max(tc.len());
        if cm > 0 {
            let cs = 1.0 - (levenshtein(&cc, &tc) as f64 / cm as f64);
            if cs >= 0.72 {
                score = score.max(cs + 0.12);
            }
        }
    }
    if candidate.as_bytes().first() == target.as_bytes().first() {
        score += 0.04;
    }
    score.min(1.0)
}

fn apply_vocabulary_corrections(text: &str, entries: &[String]) -> String {
    let mut tokens: Vec<String> = text.split_whitespace().map(ToOwned::to_owned).collect();
    if tokens.is_empty() {
        return text.to_string();
    }
    for entry in entries {
        let entry_norm = normalize_phrase(entry);
        let entry_span = entry.split_whitespace().count();
        if entry_norm.is_empty() || entry_span == 0 {
            continue;
        }
        let min_span = entry_span.saturating_sub(1).max(1);
        let max_span = (entry_span + 1).min(tokens.len());
        let mut best: Option<(f64, usize, usize)> = None;

        for span in min_span..=max_span {
            for i in 0..=tokens.len().saturating_sub(span) {
                let cand_joined = tokens[i..i + span].join(" ");
                let cand_norm = normalize_phrase(&cand_joined);
                if cand_norm.is_empty() || cand_norm == entry_norm {
                    continue;
                }
                let score = vocab_similarity(&cand_norm, &entry_norm);
                let threshold = if span == 1 { 0.62 } else { 0.68 };
                if score >= threshold && best.is_none_or(|(bs, _, _)| score > bs) {
                    best = Some((score, i, span));
                }
            }
        }

        if let Some((_, pos, span)) = best {
            let mut replacement = entry.clone();
            if let Some(last_ch) = tokens[pos + span - 1].chars().last() {
                if matches!(last_ch, '.' | '!' | '?' | ',' | ';' | ':')
                    && !replacement.ends_with(['.', '!', '?', ',', ';', ':'])
                {
                    replacement.push(last_ch);
                }
            }
            tokens.splice(pos..pos + span, std::iter::once(replacement));
        }
    }
    tokens.join(" ")
}

fn next_rand(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    x
}

fn random_symbols(count: usize, rng: &mut u64) -> String {
    const SYMBOLS: &[char] = &['@', '#', '$', '%', '&', '!', '?'];
    let mut out = String::with_capacity(count);
    let mut prev = '\0';
    for _ in 0..count {
        let mut ch = SYMBOLS[(next_rand(rng) as usize) % SYMBOLS.len()];
        if count > 1 {
            while ch == prev {
                ch = SYMBOLS[(next_rand(rng) as usize) % SYMBOLS.len()];
            }
        }
        out.push(ch);
        prev = ch;
    }
    out
}

fn match_profanity_root(word_lower: &str, root: &str) -> bool {
    if root.len() < 4 || !word_lower.starts_with(root) {
        return false;
    }
    if word_lower.len() == root.len() {
        return true;
    }
    let suffix = &word_lower[root.len()..];
    KNOWN_SUFFIXES.contains(&suffix)
}

fn apply_profanity(text: &str, settings: &ProfanitySettings, rng: &mut u64) -> String {
    if !settings.enabled || text.is_empty() {
        return text.to_string();
    }
    let mut roots: Vec<String> = BUILTIN_PROFANITY_ROOTS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    for extra in &settings.extra_words {
        let r = extra.trim().to_ascii_lowercase();
        if r.len() >= 4 {
            roots.push(r);
        }
    }

    let mut out = String::with_capacity(text.len());
    let mut word = String::new();

    let flush = |w: &str, out: &mut String, rng: &mut u64| {
        if w.is_empty() {
            return;
        }
        let lower = w.to_ascii_lowercase();
        if let Some(root) = roots.iter().find(|r| match_profanity_root(&lower, r)) {
            let first = w.chars().next().unwrap_or('*').to_ascii_uppercase();
            let orig_suffix = if w.len() > root.len() {
                &w[root.len()..]
            } else {
                ""
            };
            match settings.mode {
                ProfanityMode::FullReplace => out.push_str(&settings.custom_replacement),
                ProfanityMode::Asterisk => {
                    out.push(first);
                    for _ in 1..w.len() {
                        out.push('*');
                    }
                }
                ProfanityMode::Cartoon => {
                    out.push(first);
                    out.push_str("@#$");
                    out.push_str(orig_suffix);
                }
                ProfanityMode::FirstDash => {
                    out.push(first);
                    out.push_str("---");
                    out.push_str(orig_suffix);
                }
                ProfanityMode::RandomSymbols => {
                    out.push(first);
                    out.push_str(&random_symbols(3, rng));
                    out.push_str(orig_suffix);
                }
            }
        } else {
            out.push_str(w);
        }
    };

    for ch in text.chars() {
        if ch.is_ascii_alphabetic() {
            word.push(ch);
        } else {
            flush(&word, &mut out, rng);
            word.clear();
            out.push(ch);
        }
    }
    flush(&word, &mut out, rng);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_edge_ci_replacement_preserves_substrings() {
        let mut proc = TextProcessor::new(
            vec![WordFilterRule {
                find: "cod".into(),
                replace: "Call of Duty".into(),
            }],
            "",
            ProfanitySettings::default(),
            TextCase::Normal,
        );
        assert_eq!(
            proc.apply("Playing CoD and coding"),
            "Playing Call of Duty and coding"
        );
    }

    #[test]
    fn fuzzy_vocabulary_fixes_misheard_streamer_name() {
        let mut proc = TextProcessor::new(
            Vec::new(),
            "MarekCodex\nPlexus Forge",
            ProfanitySettings::default(),
            TextCase::Normal,
        );
        assert_eq!(proc.apply("Welcome Marek Kodex!"), "Welcome MarekCodex!");
    }

    #[test]
    fn profanity_filter_modes_work_with_suffixes() {
        let mut p = ProfanitySettings {
            enabled: true,
            mode: ProfanityMode::Asterisk,
            custom_replacement: "[BLEEP]".into(),
            extra_words: vec!["heck".into()],
        };
        let mut proc = TextProcessor::new(Vec::new(), "", p.clone(), TextCase::Normal);
        assert_eq!(
            proc.apply("What the fucking heck?"),
            "What the F****** H***?"
        );
        p.mode = ProfanityMode::FullReplace;
        let mut proc2 = TextProcessor::new(Vec::new(), "", p, TextCase::Normal);
        assert_eq!(proc2.apply("Damn it"), "[BLEEP] it");
    }

    #[test]
    fn text_case_applies_after_filters_and_profanity() {
        let p = ProfanitySettings {
            enabled: true,
            mode: ProfanityMode::FullReplace,
            custom_replacement: "[bleep]".into(),
            extra_words: Vec::new(),
        };
        let mut upper = TextProcessor::new(
            vec![WordFilterRule {
                find: "gg".into(),
                replace: "good game".into(),
            }],
            "",
            p.clone(),
            TextCase::Uppercase,
        );
        assert_eq!(upper.apply("gg damn"), "GOOD GAME [BLEEP]");

        let mut lower = TextProcessor::new(
            vec![WordFilterRule {
                find: "gg".into(),
                replace: "Good Game".into(),
            }],
            "",
            p,
            TextCase::Lowercase,
        );
        assert_eq!(lower.apply("GG Damn"), "good game [bleep]");
    }
}
