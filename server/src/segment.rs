//! Port of `backend/app/segment.py`: sentence splitting and citation stripping.
//!
//! A citation marker is one or more comma-separated digit groups in brackets:
//! `[12]`, `[3, 4]`. The leading `\s*` swallows the preceding space.

use std::sync::OnceLock;

fn citation_re() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| {
        regex::Regex::new(r"\s*\[\d+(?:\s*,\s*\d+)*\]").expect("valid citation regex")
    })
}

pub fn strip_citations(text: &str) -> String {
    citation_re().replace_all(text, "").into_owned()
}

/// Split into sentences with sentencex ("en"), trimming each and dropping
/// empties — the old pysbd behaviour.
pub fn split_sentences(text: &str) -> Vec<String> {
    sentencex::segment("en", text)
        .into_iter()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn citations_are_removed_with_their_leading_space() {
        assert_eq!(strip_citations("A sentence [12]."), "A sentence.");
        assert_eq!(strip_citations("Multi [3, 4] gone [7] done."), "Multi gone done.");
        assert_eq!(strip_citations("No citations here."), "No citations here.");
    }

    #[test]
    fn sentences_are_split_and_trimmed() {
        let s = split_sentences("First sentence. Second one here.");
        assert_eq!(s, vec!["First sentence.", "Second one here."]);
    }
}