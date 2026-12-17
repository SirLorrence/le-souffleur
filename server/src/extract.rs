//! Port of `backend/app/extract.py`: turn pasted text or a fetched page into
//! `{title, language, segments, outline}` for the reader.
//!
//! HTML readability uses dom_smoothie in Markdown text mode (this replaces
//! trafilatura's markdown output); the markdown -> segments/outline port is a
//! line-for-line translation of the Python `markdown_to_segments`.

use std::sync::OnceLock;

use dom_smoothie::{Config, Readability, TextMode};
use serde::Serialize;
use serde_json::{json, Value};

use crate::segment;

const REFERENCE_WORDS: [&str; 4] = [
    "references",
    "bibliography",
    "acknowledgements",
    "acknowledgments",
];

/// One reader segment: the frontend keys off `id`, `text`, `paraIndex`,
/// `sectionIndex`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Segment {
    id: usize,
    text: String,
    para_index: usize,
    section_index: usize,
}

/// One outline entry: `{sectionIndex, title}`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OutlineEntry {
    section_index: usize,
    title: String,
}

fn heading_re() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| regex::Regex::new(r"^(#{1,6})\s+(.*)$").expect("valid heading regex"))
}

fn image_re() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| {
        regex::Regex::new(r"!\[[^\]]*\]\([^)]*\)").expect("valid image regex")
    })
}

fn link_re() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| {
        // Link text may itself contain escaped brackets (e.g. the citation
        // marker `[\[1\]](#cite_note-1)`), so allow `\.` escapes in the text.
        regex::Regex::new(r"\[((?:\\.|[^\]\\])*)\]\((?:[^()]|\([^()]*\))*\)")
            .expect("valid link regex")
    })
}

/// dom_smoothie's markdown mode keeps images and links (`![alt](url)`,
/// `[text](url)`) and HTML entities; trafilatura's markdown output kept
/// neither. The reader speaks every segment aloud, so drop the link syntax
/// (keeping the link text) and decode the basic entities.
fn clean_markdown(markdown: &str) -> String {
    let no_images = image_re().replace_all(markdown, "");
    let no_links = link_re().replace_all(&no_images, "$1");
    no_links
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
}

/// The first whitespace-separated word, lowercased, with every character that
/// is not a-z removed, compared against the four reference words.
fn is_reference_heading(title: &str) -> bool {
    match title.split_whitespace().next() {
        Some(word) => {
            let cleaned: String = word
                .chars()
                .flat_map(|c| c.to_lowercase())
                .filter(|c| c.is_ascii_lowercase())
                .collect();
            REFERENCE_WORDS.contains(&cleaned.as_str())
        }
        None => false,
    }
}

/// Parse markdown into (segments, outline). Headings (`# ..`) start sections and
/// populate the outline; content before the first heading is section 0.
/// Everything from a References/Bibliography heading onward is dropped.
pub(crate) fn markdown_to_segments(markdown: &str) -> (Vec<Segment>, Vec<OutlineEntry>) {
    let mut segments: Vec<Segment> = Vec::new();
    let mut outline: Vec<OutlineEntry> = Vec::new();
    let mut seg_id: usize = 0;
    let mut para_index: usize = 0;
    let mut current_section: usize = 0;
    let mut seen_heading = false;

    for raw in markdown.split('\n') {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(caps) = heading_re().captures(line) {
            // level = number of leading '#'
            let level = caps
                .get(1)
                .map_or(0, |m| m.as_str().chars().count());
            let title = caps.get(2).map_or("", |m| m.as_str()).trim();
            if is_reference_heading(title) {
                break;
            }
            // A leading top-level (#) heading is the document title, not a
            // navigable section -- skip it from the outline. Later headings
            // (including subsequent H1s) become sections.
            if !seen_heading && level == 1 {
                seen_heading = true;
                continue;
            }
            seen_heading = true;
            current_section = outline.len() + 1;
            outline.push(OutlineEntry {
                section_index: current_section,
                title: title.to_string(),
            });
            continue;
        }
        let stripped = segment::strip_citations(line);
        for sentence in segment::split_sentences(&stripped) {
            segments.push(Segment {
                id: seg_id,
                text: sentence,
                para_index,
                section_index: current_section,
            });
            seg_id += 1;
        }
        para_index += 1;
    }

    (segments, outline)
}

fn result(title: String, markdown: &str) -> Value {
    let (segments, outline) = markdown_to_segments(markdown);
    json!({
        "title": title,
        "language": "en",
        "segments": segments,
        "outline": outline,
    })
}

/// Title for a pasted-text request: the first line truncated to 80 chars, or
/// "Pasted text" when the text is blank.
fn text_title(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return "Pasted text".to_string();
    }
    trimmed
        .split('\n')
        .next()
        .unwrap_or("")
        .chars()
        .take(80)
        .collect()
}

fn extract_from_text(text: &str) -> Value {
    result(text_title(text), text)
}

fn extract_from_html(html: &str, source_url: Option<&str>) -> Result<Value, String> {
    const COULD_NOT: &str = "Could not extract readable content from the page.";
    let cfg = Config {
        text_mode: TextMode::Markdown,
        ..Default::default()
    };
    let mut reader = Readability::new(html, source_url, Some(cfg))
        .map_err(|_| COULD_NOT.to_string())?;
    let article: dom_smoothie::Article = reader.parse().map_err(|_| COULD_NOT.to_string())?;
    let markdown = clean_markdown(&article.text_content.to_string());
    if markdown.trim().is_empty() {
        return Err(COULD_NOT.to_string());
    }
    let title = {
        let t = article.title.trim();
        if !t.is_empty() {
            t.to_string()
        } else if let Some(u) = source_url.map(str::trim).filter(|u| !u.is_empty()) {
            u.to_string()
        } else {
            "Untitled".to_string()
        }
    };
    Ok(result(title, &markdown))
}

/// Entry point for POST /extract. Mirrors the Python `extract()`: non-empty
/// `text` wins, then non-empty `html`. Returns the response body on success or
/// the 422 `detail` message on failure.
pub fn extract(
    text: Option<&str>,
    html: Option<&str>,
    source_url: Option<&str>,
) -> Result<Value, String> {
    if let Some(text) = text {
        if !text.trim().is_empty() {
            return Ok(extract_from_text(text));
        }
    }
    if let Some(html) = html {
        if !html.trim().is_empty() {
            return extract_from_html(html, source_url);
        }
    }
    Err("Provide url, text, or html".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_heading_stops_segmenting() {
        let md = "# Doc\n\nIntro sentence.\n\n## Part One\n\nBody here.\n\n## References\n\nDropped.";
        let (segments, outline) = markdown_to_segments(md);
        assert_eq!(outline.len(), 1);
        assert_eq!(outline[0].title, "Part One");
        // The References heading and its body are gone.
        assert!(segments.iter().all(|s| s.text != "Dropped."));
    }

    #[test]
    fn clean_markdown_drops_images_and_links() {
        let md = "see [![](https://x/img.png)](https://x/file.png) and [text](https://y) &amp; more";
        assert_eq!(clean_markdown(md), "see  and text & more");
    }

    #[test]
    fn clean_markdown_unwraps_escaped_citation_links() {
        // dom_smoothie escapes citation brackets; the link wrapper must go too.
        let md = "Release 30 September 2008[\\[1\\]](#cite_note-1) tail";
        assert_eq!(clean_markdown(md), "Release 30 September 2008\\[1\\] tail");
    }

    #[test]
    fn leading_h1_is_not_a_section() {
        let md = "# Title\n\nBody.\n\n## Real\n\nMore.";
        let (_, outline) = markdown_to_segments(md);
        assert_eq!(outline.len(), 1);
        assert_eq!(outline[0].section_index, 1);
    }
}