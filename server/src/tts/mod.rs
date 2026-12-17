//! TTS engine dispatch.
//!
//! Plan `docs/plans/2026-12-17-rust-engine.md`: voice ids with the `kitten:`
//! prefix are Kitten-TTS voices ([`kitten`]); every other id is a Kokoro
//! voice ([`kokoro`). Both engines run in-process.

pub mod kitten;
pub mod kokoro;
pub mod wav;

use std::fmt;
use std::sync::OnceLock;

/// ONNX Runtime allows only one environment per process: ort 2.0.0-rc.15
/// rejects the second `ort::init().build()` with "only one environment is
/// allowed per process". Both engines share this single environment.
static ORT_ENV: OnceLock<Result<ort::environment::Environment, TtsError>> = OnceLock::new();

fn init_ort_env() -> Result<ort::environment::Environment, TtsError> {
    ort::init().build().map_err(|e| TtsError::Engine(e.to_string()))
}

/// The process-wide ORT environment, created on first use.
pub fn ort_env() -> Result<&'static ort::environment::Environment, TtsError> {
    ORT_ENV.get_or_init(init_ort_env).as_ref().map_err(Clone::clone)
}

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
        return kitten::synthesize(text, voice_id);
    }
    kokoro::synthesize(text, voice_id)
}