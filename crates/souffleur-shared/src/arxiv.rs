//! arXiv URL rewriting: turn an abs/pdf/html link into the canonical HTML URL.
//! The network fetch lives with the caller (reqwest on the server; `fetch`
//! in the browser). Note: arxiv.org sends `Access-Control-Allow-Origin: *`,
//! so browsers may fetch the HTML directly; the ar5iv mirror does not.

/// If `url` is an arxiv abs/pdf/html link, return the canonical arxiv HTML URL.
pub fn arxiv_html_url(url: &str) -> Option<String> {
    for marker in ["arxiv.org/abs/", "arxiv.org/pdf/", "arxiv.org/html/"] {
        if let Some(pos) = url.find(marker) {
            let rest = &url[pos + marker.len()..];
            let end = rest.find(['?', '#']).unwrap_or(rest.len());
            let id = rest[..end].strip_suffix(".pdf").unwrap_or(&rest[..end]);
            if id.is_empty() {
                return None;
            }
            return Some(format!("https://arxiv.org/html/{id}"));
        }
    }
    None
}

/// HTML-source candidates to try in order: arxiv HTML, ar5iv, then the original.
/// Server-side helper — the browser cannot use the ar5iv entry (no CORS headers).
pub fn candidates(url: &str) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(html) = arxiv_html_url(url) {
        out.push(html.clone()); // official arxiv HTML first
        out.push(html.replace("https://arxiv.org/html/", "https://ar5iv.labs.arxiv.org/html/"));
    }
    out.push(url.to_string());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abs_url_rewrites_to_html() {
        assert_eq!(
            arxiv_html_url("https://arxiv.org/abs/1706.03762").as_deref(),
            Some("https://arxiv.org/html/1706.03762")
        );
    }

    #[test]
    fn pdf_url_strips_suffix() {
        assert_eq!(
            arxiv_html_url("https://arxiv.org/pdf/1706.03762.pdf").as_deref(),
            Some("https://arxiv.org/html/1706.03762")
        );
    }

    #[test]
    fn query_and_fragment_are_trimmed() {
        assert_eq!(
            arxiv_html_url("https://arxiv.org/abs/2401.00001v2?foo=bar#sec").as_deref(),
            Some("https://arxiv.org/html/2401.00001v2")
        );
    }

    #[test]
    fn non_arxiv_returns_none() {
        assert!(arxiv_html_url("https://example.com/paper").is_none());
    }

    #[test]
    fn candidates_includes_ar5iv_and_original() {
        let c = candidates("https://arxiv.org/abs/1234.5678");
        assert!(c.iter().any(|u| u.contains("ar5iv.labs.arxiv.org")));
        assert!(c.iter().any(|u| u == "https://arxiv.org/abs/1234.5678"));
    }
}
