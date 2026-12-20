//! Word-splitting and token→word alignment shared by the server (Kitten) and
//! the browser (future in-browser Kitten). The client splits text with JS
//! `/\s+/` and the server must agree exactly on where the words are, or the
//! highlight drifts.

/// Split exactly like JS `text.split(/\s+/)` (then `filter(Boolean)`), so the
/// server counts words the same way the web client does. Rust's
/// `str::split_whitespace` disagrees with JS `\s` on some code points (e.g.
/// U+0085 vs U+FEFF), which would silently desync the two word counts.
pub fn split_words_js(text: &str) -> Vec<&str> {
    fn is_js_space(c: char) -> bool {
        matches!(c,
            '\t' | '\n' | '\x0B' | '\x0C' | '\r' | ' ' | '\u{A0}'
            | '\u{1680}' | '\u{2000}'..='\u{200A}' | '\u{2028}' | '\u{2029}'
            | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}')
    }
    text.split(is_js_space).filter(|s| !s.is_empty()).collect()
}

/// Map each id token to the whitespace-separated word of the original text it
/// belongs to.
///
/// Kitten's phoneme stream separates words with space tokens (id 16 in the
/// mini model's vocab). A maximal run of space tokens is a word boundary —
/// but only when content precedes it (leading/trailing runs are not
/// boundaries).
///
/// `has_alnum[i]` says whether word `i` contains any alphanumeric character.
/// G2P often emits zero phonemes for punctuation-only words (e.g. a lone em
/// dash dropped entirely), so strictly requiring one group per word would
/// needlessly reject the whole alignment. Instead:
///   * one group per word          -> direct map (covers G2P giving a token
///                                    to the punctuation word itself);
///   * one group per alnum word    -> punctuation-only words get no tokens;
///   * anything else               -> `None`, and the client falls back.
pub fn word_map(ids: &[i64], space_id: i64, has_alnum: &[bool]) -> Option<Vec<Option<usize>>> {
    let n_words = has_alnum.len();
    let n_content = has_alnum.iter().filter(|&&b| b).count();
    // Pass 1: count groups (maximal runs of non-space tokens).
    let mut n_groups = 0usize;
    let mut in_space_run = false;
    let mut seen_content = false;
    for &id in ids {
        if id == space_id {
            in_space_run = true;
            continue;
        }
        if in_space_run {
            if seen_content {
                n_groups += 1;
            }
            in_space_run = false;
        }
        seen_content = true;
    }
    if seen_content {
        n_groups += 1;
    }
    // Decide how groups map onto words.
    let group_to_word: Vec<usize> = if n_groups == n_words {
        (0..n_words).collect()
    } else if n_groups == n_content {
        (0..n_words).filter(|&i| has_alnum[i]).collect()
    } else {
        return None;
    };
    // Pass 2: assign token -> word.
    let mut out = vec![None; ids.len()];
    let mut group = 0usize;
    let mut in_space_run = false;
    let mut seen_content = false;
    for (i, &id) in ids.iter().enumerate() {
        if id == space_id {
            in_space_run = true;
            continue;
        }
        if in_space_run {
            if seen_content {
                group += 1;
            }
            in_space_run = false;
        }
        seen_content = true;
        out[i] = Some(group_to_word[group]);
    }
    Some(out)
}

/// Fill the gaps (words the G2P produced no tokens for, e.g. a lone em dash)
/// with the span between their neighbours, so every word gets a real,
/// ordered span; then convert sample offsets to seconds.
pub fn word_spans_to_timings(
    spans: Vec<Option<(usize, usize)>>,
    audio_len: usize,
    sample_rate: f64,
) -> Vec<(f64, f64)> {
    let mut spans = spans;
    let audio_end = audio_len;
    for i in 0..spans.len() {
        if spans[i].is_none() {
            let left = spans[..i].iter().flatten().next_back().map(|&(_, e)| e).unwrap_or(0);
            let right = spans[i..].iter().flatten().next().map(|&(s, _)| s).unwrap_or(audio_end);
            spans[i] = Some((left, right));
        }
    }
    spans
        .into_iter()
        .map(|ws| {
            let (s, e) = ws.expect("gaps filled");
            (s as f64 / sample_rate, e as f64 / sample_rate)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_map_segments_on_space_runs() {
        // ids: word0(2 tok) 16  word1(1 tok) 16  word2(3 tok)
        let ids = [10, 11, 16, 20, 16, 30, 31, 32];
        let map = word_map(&ids, 16, &[true, true, true]).unwrap();
        assert_eq!(map, vec![Some(0), Some(0), None, Some(1), None, Some(2), Some(2), Some(2)]);
    }

    #[test]
    fn word_map_rejects_mismatched_counts() {
        // Three word groups but four alnum words asked for -> None.
        let ids = [10, 16, 20, 16, 30];
        assert_eq!(word_map(&ids, 16, &[true, true, true, true]), None);
    }

    #[test]
    fn word_map_allows_zero_token_words() {
        // Word 1 is punctuation-only (no alnum), G2P drops it: two groups for
        // two alnum words out of three words.
        let ids = [10, 16, 20];
        let map = word_map(&ids, 16, &[true, false, true]).unwrap();
        assert_eq!(map, vec![Some(0), None, Some(2)]);
    }

    #[test]
    fn split_words_js_matches_js_semantics() {
        assert_eq!(split_words_js("a  b\tc\nd"), vec!["a", "b", "c", "d"]);
        assert_eq!(split_words_js("  x\u{FEFF}y  "), vec!["x", "y"]);
        assert_eq!(split_words_js(""), Vec::<&str>::new());
    }

    #[test]
    fn word_spans_fill_gaps_and_converts() {
        // word 1 (punctuation) has no span; must get (end of w0, start of w2).
        let spans = vec![Some((0, 240)), None, Some((480, 720))];
        let t = word_spans_to_timings(spans, 720, 24000.0);
        assert_eq!(t, vec![(0.0, 0.01), (0.01, 0.02), (0.02, 0.03)]);
    }

    #[test]
    fn word_spans_edges_use_audio_bounds() {
        let spans = vec![None, Some((240, 480))];
        let t = word_spans_to_timings(spans, 480, 240.0);
        assert_eq!(t, vec![(0.0, 1.0), (1.0, 2.0)]);
    }
}
