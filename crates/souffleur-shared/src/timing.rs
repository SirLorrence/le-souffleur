//! Per-word highlight schedules: spread an utterance's duration across its
//! words by syllable weight, with extra dwell after punctuation. Shared by
//! the server (fallback timing for Kokoro) and the browser (same fallback),
//! so a page highlighted with the server down matches one with it up.

use crate::words::split_words_js;

/// Per-word `(start, end)` seconds spread across the whitespace-separated
/// words of `text`. Weights are syllable counts with extra dwell after
/// punctuation. Returns `None` when there is nothing to schedule.
///
/// Words are split with JS `\s` semantics (`split_words_js`) so the browser
/// and the server agree on what a "word" is.
pub fn syllable_schedule(text: &str, duration: f64) -> Option<Vec<(f64, f64)>> {
    let words = split_words_js(text);
    if words.is_empty() || duration <= 0.0 {
        return None;
    }
    let weights: Vec<f64> = words.iter().map(|w| word_weight(w)).collect();
    let total: f64 = weights.iter().sum();
    if total <= 0.0 {
        return None;
    }
    let mut t = 0.0f64;
    let mut out = Vec::with_capacity(words.len());
    for w in &weights {
        let slot = duration * (w / total);
        out.push((t, t + slot));
        t += slot;
    }
    Some(out)
}

/// Weight of one word: syllable count, plus dwell after clause/sentence
/// punctuation (a comma roughly doubles a short word's slot; terminal
/// punctuation quadruples it).
pub fn word_weight(word: &str) -> f64 {
    let mut w = syllable_count(word) as f64;
    if ends_with_punct(word, &[',', ';', ':']) {
        w += 2.0;
    } else if ends_with_sentence_punct(word) {
        w += 4.0;
    }
    w
}

pub fn ends_with_punct(word: &str, puncts: &[char]) -> bool {
    word.chars().last().is_some_and(|c| puncts.contains(&c))
}

/// Sentence-final punctuation, tolerating one trailing quote/bracket
/// (`dog."` / `dog.)'`).
pub fn ends_with_sentence_punct(word: &str) -> bool {
    let trimmed = word.trim_end_matches(['"', '\'', ')', ']', '}', '\u{2019}', '\u{201d}', '»']);
    trimmed.chars().last().is_some_and(|c| matches!(c, '.' | '!' | '?'))
}

/// Syllable estimate for one word: count maximal runs of vowel letters
/// (aeiouy). A floor of 1 keeps punctuation-only tokens from collapsing the
/// schedule. This is a heuristic, not a linguistic count.
pub fn syllable_count(word: &str) -> usize {
    let w: String = word
        .chars()
        .filter(|c| c.is_alphabetic())
        .collect::<String>()
        .to_lowercase();
    if w.is_empty() {
        return 1;
    }
    let is_vowel = |c: char| "aeiouy".contains(c);
    let mut count = 0usize;
    let mut in_vowel = false;
    for c in w.chars() {
        if is_vowel(c) {
            if !in_vowel {
                count += 1;
                in_vowel = true;
            }
        } else {
            in_vowel = false;
        }
    }
    count.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syllable_count_counts_vowel_groups() {
        assert_eq!(syllable_count("the"), 1);
        assert_eq!(syllable_count("hello"), 2);
        assert_eq!(syllable_count("bee"), 1);
        assert_eq!(syllable_count("beautiful"), 3); // eau + i + u
        assert_eq!(syllable_count("rhythm"), 1); // y counts as a vowel
        assert_eq!(syllable_count("!!!"), 1); // floor of 1
    }

    #[test]
    fn word_weight_adds_punctuation_dwell() {
        assert_eq!(word_weight("cat"), 1.0);
        assert_eq!(word_weight("cat,"), 3.0); // +2 for the comma
        assert_eq!(word_weight("cat."), 5.0); // +4 for sentence-final period
        assert_eq!(word_weight("cat!\""), 5.0); // trailing quote tolerated
        assert_eq!(word_weight("cat:"), 3.0);
    }

    #[test]
    fn syllable_schedule_is_contiguous_and_spans_duration() {
        let s = syllable_schedule("one two three four.", 4.0).unwrap();
        assert_eq!(s.len(), 4);
        assert_eq!(s[0].0, 0.0);
        assert!((s[3].1 - 4.0).abs() < 1e-9);
        for w in s.windows(2) {
            assert!((w[1].0 - w[0].1).abs() < 1e-9);
        }
        // sentence-final word gets the most time (1 syllable + 4 dwell)
        for w in &s[..3] {
            assert!(s[3].1 - s[3].0 > w.1 - w.0);
        }
        assert_eq!(syllable_schedule("", 1.0), None);
        assert_eq!(syllable_schedule("hi", 0.0), None);
    }
}
