//! WebAssembly bindings for the le souffleur extraction pipeline.
//!
//! Build with wasm-pack (see the "WASM build" section of the README); the
//! functions mirror the shared `souffleur-extract` library API and return the
//! same `{title, language, segments, outline}` JSON the server's `/extract`
//! endpoint produces.

use wasm_bindgen::prelude::*;

/// Turn an HTML document into the reader's `{title, language, segments,
/// outline}` JSON. Errors (e.g. nothing readable extracted) reject with a
/// string message.
#[wasm_bindgen]
pub fn extract_html(html: &str, source_url: Option<String>) -> Result<String, JsValue> {
    souffleur_extract::extract_html(html, source_url.as_deref())
        .map_err(|e| JsValue::from_str(&e))
}

/// Plain-text path: same JSON shape as `extract_html`, for pasted text with
/// no markup.
#[wasm_bindgen]
pub fn extract_text(text: &str) -> Result<String, JsValue> {
    souffleur_extract::extract_text(text).map_err(|e| JsValue::from_str(&e))
}
// --- Shared-crate bindings (crates/souffleur-shared) -----------------------
//
// Return plain JS values via JSON strings where shapes are structured; the
// frontend parses them. Float32Array in/out for sample buffers.

/// Syllable-weighted per-word `(start, end)` schedule for `text` over
/// `duration` seconds. Returns a JSON array of `[start, end]` pairs, or
/// `"null"` when there is nothing to schedule. Words are split with the same
/// whitespace rules as the server.
#[wasm_bindgen]
pub fn syllable_schedule(text: &str, duration: f64) -> String {
    match souffleur_shared::timing::syllable_schedule(text, duration) {
        Some(spans) => serde_json::to_string(&spans).unwrap_or_else(|_| "null".into()),
        None => "null".into(),
    }
}

/// JS `/\s+/`-equivalent word split. Returns a JSON array of the words.
#[wasm_bindgen]
pub fn split_words(text: &str) -> String {
    serde_json::to_string(&souffleur_shared::words::split_words_js(text))
        .unwrap_or_else(|_| "[]".into())
}

/// Map each token to its word index. `input` is JSON:
/// `{"ids": [...i64], "space_id": i64, "has_alnum": [bool, ...]}`.
/// Returns a JSON array of `number|null` (same length as `ids`), or `"null"`
/// when the token stream cannot be aligned to the words.
#[wasm_bindgen]
pub fn word_map(input: &str) -> Result<String, JsValue> {
    #[derive(serde::Deserialize)]
    struct In {
        ids: Vec<i64>,
        space_id: i64,
        has_alnum: Vec<bool>,
    }
    let parsed: In =
        serde_json::from_str(input).map_err(|e| JsValue::from_str(&format!("bad word_map input: {e}")))?;
    let out = souffleur_shared::words::word_map(&parsed.ids, parsed.space_id, &parsed.has_alnum);
    Ok(serde_json::to_string(&out).unwrap_or_else(|_| "null".into()))
}

/// Fill gaps and convert sample spans to seconds. `input` is JSON:
/// `{"spans": [[start, end] | null, ...], "audio_len": usize, "sample_rate": f64}`.
/// Returns a JSON array of `[start, end]` in seconds.
#[wasm_bindgen]
pub fn word_spans_to_timings(input: &str) -> Result<String, JsValue> {
    #[derive(serde::Deserialize)]
    struct In {
        spans: Vec<Option<(usize, usize)>>,
        audio_len: usize,
        sample_rate: f64,
    }
    let parsed: In =
        serde_json::from_str(input).map_err(|e| JsValue::from_str(&format!("bad spans input: {e}")))?;
    let out = souffleur_shared::words::word_spans_to_timings(
        parsed.spans,
        parsed.audio_len,
        parsed.sample_rate,
    );
    serde_json::to_string(&out).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Normalise to -20 dBFS RMS with a hard peak ceiling (same rule as the
/// server). Returns the normalised samples; gain of 1.0 for silence.
#[wasm_bindgen]
pub fn normalize_loudness(samples: &[f32]) -> Vec<f32> {
    let mut v = samples.to_vec();
    souffleur_shared::loudness::normalize_loudness(&mut v);
    v
}

/// Encode float samples as a PCM 16-bit mono WAV (44-byte header).
#[wasm_bindgen]
pub fn encode_pcm16_wav(samples: &[f32], sample_rate: u32) -> Vec<u8> {
    souffleur_shared::wav::encode_pcm16(samples, sample_rate)
}

/// Canonical arXiv HTML URL for an abs/pdf/html link, or undefined.
#[wasm_bindgen]
pub fn arxiv_html_url(url: &str) -> Option<String> {
    souffleur_shared::arxiv::arxiv_html_url(url)
}

/// HTML-source candidates for an arXiv URL, best first (server path only —
/// the ar5iv entry has no CORS headers and is unreachable from a browser).
#[wasm_bindgen]
pub fn arxiv_candidates(url: &str) -> Vec<String> {
    souffleur_shared::arxiv::candidates(url)
}
