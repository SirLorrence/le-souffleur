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