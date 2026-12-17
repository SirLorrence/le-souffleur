//! Shared article-extraction pipeline for le souffleur.
//!
//! Turns pasted text or an HTML document into the reader's
//! `{title, language, segments, outline}` JSON. No axum, no tokio, no ONNX —
//! this crate compiles to `wasm32-unknown-unknown` (see the `wasm` member).
//!
//! Public API is deliberately minimal:
//! - [`extract_html`] — HTML path (what `POST /extract` serves for url/html)
//! - [`extract_text`] — plain-text path (what `POST /extract` serves for text)

mod extract;
mod segment;

pub use extract::{extract_html, extract_text};