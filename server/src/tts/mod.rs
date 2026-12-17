//! TTS engine dispatch.
//!
//! P1 (plan `docs/plans/2026-12-17-rust-engine.md`): every voice id without
//! the `kitten:` prefix is a Kokoro voice and is served in-process by
//! [`kokoro`]. P2 adds the `kitten:` arm here; until then, `main.rs` keeps
//! routing `kitten:` ids to the Python sidecar.

pub mod kokoro;
pub mod wav;

use std::fmt;

#[derive(Debug, Clone)]
pub enum TtsError {
    /// The voice id is not in the loaded voice table.
    UnknownVoice(String),
    /// The text is empty or produced no speakable phonemes.
    NothingToSpeak,
    /// Engine failure (G2P, ONNX inference, model files missing).
    Engine(String),
}

impl fmt::Display for TtsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TtsError::UnknownVoice(id) => write!(f, "Unknown voice: {}", id),
            TtsError::NothingToSpeak => write!(f, "Nothing to speak"),
            TtsError::Engine(msg) => write!(f, "TTS engine error: {}", msg),
        }
    }
}

impl std::error::Error for TtsError {}

/// Synthesize `text` with `voice_id`. Returns (samples in [-1.0, 1.0],
/// sample rate in Hz).
pub fn synthesize(text: &str, voice_id: &str) -> Result<(Vec<f32>, u32), TtsError> {
    if voice_id.starts_with("kitten:") {
        // P2 adds the Kitten arm. In P1 `main.rs` never sends kitten: ids here.
        return Err(TtsError::Engine(
            "kitten: voices are not served by the Rust engine yet".to_string(),
        ));
    }
    kokoro::synthesize(text, voice_id)
}