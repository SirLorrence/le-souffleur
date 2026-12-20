//! TTS engine dispatch.
//!
//! Plan `the v4 rust plan (completed, removed; see NOTES.md and git history)`: voice ids with the `kitten:`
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

/// Execution providers selected by `SOUFFLEUR_DEVICE`. Empty means CPU default.
pub fn execution_providers() -> Vec<ort::ep::ExecutionProviderDispatch> {
    let device = match std::env::var("SOUFFLEUR_DEVICE") {
        Ok(v) => v.trim().to_ascii_lowercase(),
        Err(_) => return Vec::new(),
    };
    match device.as_str() {
        #[cfg(feature = "cuda")]
        "cuda" => vec![
            ort::ep::CUDA::default().build(),
            ort::ep::CPU::default().build(),
        ],
        "cpu" => Vec::new(),
        other => {
            eprintln!("souffleur: warning: unknown SOUFFLEUR_DEVICE {other:?}; using CPU");
            Vec::new()
        }
    }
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

/// Target loudness for every synthesised utterance: -20 dBFS RMS. Kokoro,
/// Kitten EN and Kitten FR land 13 dB apart natively, so we equalise here
/// rather than per engine.
const TARGET_RMS: f32 = 0.1;
/// Hard ceiling after gain. No sample may exceed this.
const MAX_PEAK: f32 = 0.98;
/// Below this RMS a clip is silence — never amplify noise into audio.
const MIN_RMS: f32 = 1e-4;
/// Gain clamp so a near-silent clip is not blasted. |+/-15.6 dB|.
const MIN_GAIN: f32 = 0.2;
const MAX_GAIN: f32 = 6.0;

fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

/// Bring `samples` to TARGET_RMS, limiting peak to MAX_PEAK. Returns the gain applied.
/// Silence (or near-silence) is returned untouched.
fn normalize_loudness(samples: &mut [f32]) -> f32 {
    let current = rms(samples);
    if current < MIN_RMS {
        return 1.0;
    }
    let peak = samples.iter().fold(0.0f32, |acc, s| acc.max(s.abs()));
    let mut gain = (TARGET_RMS / current).clamp(MIN_GAIN, MAX_GAIN);
    if peak * gain > MAX_PEAK {
        gain = MAX_PEAK / peak;
    }
    for s in samples.iter_mut() {
        *s *= gain;
    }
    gain
}

/// Synthesize `text` with `voice_id`. Returns (samples in [-1.0, 1.0],
/// sample rate in Hz). The audio is loudness-normalised.
pub fn synthesize(text: &str, voice_id: &str, speed: f32) -> Result<(Vec<f32>, u32), TtsError> {
    let (samples, sample_rate, _timings) = synthesize_timed(text, voice_id, speed)?;
    Ok((samples, sample_rate))
}

/// Like [`synthesize`], but also returns per-word `(start, end)` timings in
/// seconds when the engine can provide them. Kitten reports real timings from
/// the model's per-token durations; Kokoro reports a syllable-weighted
/// schedule; both may be `None`, in which case the client falls back to its
/// approximate proportional schedule.
pub fn synthesize_timed(
    text: &str,
    voice_id: &str,
    speed: f32,
) -> Result<(Vec<f32>, u32, Option<Vec<(f64, f64)>>), TtsError> {
    let (mut samples, sample_rate, timings) = if voice_id.starts_with("kitten:") {
        kitten::synthesize(text, voice_id, speed)?
    } else {
        kokoro::synthesize(text, voice_id, speed)?
    };
    normalize_loudness(&mut samples);
    Ok((samples, sample_rate, timings))
}

/// The language availability filter, shared by the Kokoro and Kitten engines.
///
/// The installer offers to download only selected languages. When the user
/// selects a subset, the installer writes a small text file listing the
/// chosen codes; everything else is hidden from every voice list and the
/// engines refuse to synthesize it.
///
/// The file lives at `$HOME/.cache/le-souffleur/languages` (the cache ROOT,
/// which governs both engines). Its format: UTF-8, one language code per
/// line, `#`-prefixed lines are comments, blank lines are ignored, codes are
/// compared exactly (case-sensitive) after trimming.
///
/// Semantics:
/// * File absent → no filtering (everything available; the default).
/// * File present but empty/all-comments → nothing is available. An empty
///   selection deliberately hides every local voice.
///
/// An I/O/read failure fails open (returns `None`), matching the no-filter default.

/// Path of the filter file, in the cache root (`$HOME/.cache/le-souffleur/`).
fn language_filter_path() -> std::path::PathBuf {
    let home = match std::env::var("HOME") {
        Ok(h) => h,
        Err(_) => return std::path::PathBuf::from("/tmp/le-souffleur-languages"),
    };
    std::path::PathBuf::from(home).join(".cache/le-souffleur").join("languages")
}

/// Parse the raw contents of the filter file into a list of language codes.
///
/// Pure: trims each line, drops blank lines and lines whose trimmed content
/// starts with `#`. Codes are returned verbatim (case-sensitive), in file
/// order.
pub(crate) fn parse_language_filter(contents: &str) -> Vec<String> {
    contents
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_string)
        .collect()
}

/// The selected languages, or `None` if the filter file is absent.
///
/// Reads `$HOME/.cache/le-souffleur/languages`. On a read I/O error it prints
/// a warning and returns `None` (fail open to no-filter). The parsed list is
/// `Some` even when empty (empty/all-comments = nothing available).
pub(crate) fn language_filter() -> Option<Vec<String>> {
    let path = language_filter_path();
    match std::fs::read_to_string(&path) {
        Ok(contents) => Some(parse_language_filter(&contents)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => {
            eprintln!(
                "souffleur: warning: cannot read language filter {} ({}); continuing without a filter",
                path.display(), e
            );
            None
        }
    }
}

/// Whether the language filter (if any) allows the given language code.
///
/// Returns `true` when no filter file is present, and otherwise when the code
/// is listed. An empty/all-comments filter lists nothing, so this is `false`
/// for every language.
pub(crate) fn filter_allows(lang: &str) -> bool {
    match language_filter() {
        None => true,
        Some(list) => list.iter().any(|l| l == lang),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_clip_is_boosted_towards_target() {
        // 0.05 RMS sine -> gains up, lands near TARGET_RMS, no clipping.
        let mut s: Vec<f32> = (0..24_000).map(|i| (i as f32 * 0.1).sin() * 0.0707).collect();
        let before = rms(&s);
        normalize_loudness(&mut s);
        assert!(rms(&s) > before * 1.4);
        assert!(s.iter().all(|x| x.abs() <= MAX_PEAK));
    }

    #[test]
    fn loud_clip_is_attenuated() {
        let mut s: Vec<f32> = (0..24_000).map(|i| (i as f32 * 0.1).sin() * 0.5).collect();
        normalize_loudness(&mut s);
        assert!((rms(&s) - TARGET_RMS).abs() < 0.02);
        assert!(s.iter().all(|x| x.abs() <= MAX_PEAK));
    }

    #[test]
    fn silence_is_unchanged() {
        let mut s = vec![0.0f32; 1_000];
        let g = normalize_loudness(&mut s);
        assert_eq!(g, 1.0);
        assert!(s.iter().all(|&x| x == 0.0));
    }

    #[test]
    fn peak_ceiling_wins_over_rms_target() {
        // Sparse loud transients: RMS gain would breach MAX_PEAK, ceiling must clamp.
        let mut s = vec![0.0f32; 10_000];
        for i in (0..10_000).step_by(1000) {
            s[i] = 0.9;
        }
        normalize_loudness(&mut s);
        assert!(s.iter().all(|x| x.abs() <= MAX_PEAK));
    }

    #[test]
    fn near_silence_is_not_blasted() {
        let mut s = vec![1e-6f32; 2_000];
        let g = normalize_loudness(&mut s);
        assert_eq!(g, 1.0);
    }

    #[test]
    fn parse_drops_blanks_and_comments() {
        // Trims lines, drops blanks and `#`-comment lines, keeps code order.
        let contents = "\nen\n# a comment\n\n  de  \nes\n   \n#comment\n";
        assert_eq!(
            parse_language_filter(contents),
            vec!["en".to_string(), "de".to_string(), "es".to_string()]
        );
    }

    #[test]
    fn parse_empty_is_empty_list() {
        // An empty file or a file with only comments parses to an empty list;
        // `filter_allows` then hides every language (deliberate).
        assert!(parse_language_filter("").is_empty());
        assert!(parse_language_filter("# only a comment\n\n").is_empty());
    }

    #[test]
    fn parse_is_case_sensitive() {
        // 'EN' and 'en' are distinct codes; neither is a comment line.
        assert_eq!(parse_language_filter("EN\nen"), vec!["EN".to_string(), "en".to_string()]);
    }
}
