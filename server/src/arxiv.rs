//! Fetching for the arXiv extract path. The pure URL rewriting lives in
//! `souffleur_shared::arxiv` (shared with the WASM build); only the network
//! fetch stays here.

use reqwest::Client;
use souffleur_shared::arxiv::candidates;

/// Fetch the first candidate returning 200 with a non-empty body. Returns HTML.
pub async fn fetch_html(client: &Client, url: &str) -> Result<String, String> {
    for candidate in candidates(url) {
        if let Ok(resp) = client
            .get(&candidate)
            .header("User-Agent", "le-souffleur/0.1 (local reader)")
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(text) = resp.text().await {
                    if !text.is_empty() {
                        return Ok(text);
                    }
                }
            }
        }
    }
    Err("Could not fetch the page.".to_string())
}
