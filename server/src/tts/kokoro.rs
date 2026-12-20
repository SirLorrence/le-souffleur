//! Kokoro-1.0, in-process.
//!
//! Pipeline (plan `the v4 rust plan (completed, removed; see NOTES.md and git history)`, fact sheet):
//! misaki-rs G2P -> filter phonemes through the token table -> chunks of at
//! most 510 phonemes -> `[0] + ids + [0]` through the ONNX graph -> float32
//! samples joined with short silences between chunks.
//!
//! Model files live in `~/.cache/le-souffleur/` (see the plan's Preconditions
//! for the download URL). The session and the voice table load once, behind
//! `OnceLock`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use misaki_rs::{G2P, Language};

use super::TtsError;

pub const SAMPLE_RATE: u32 = 24000;
/// Maximum phonemes per graph call.
const CHUNK_PHONEMES: usize = 510;
/// Silence inserted between chunks, in seconds.
const CHUNK_SILENCE_SECS: f64 = 0.15;

/// One voice's style table: float32 `[rows, 256]`, indexed by token count.
struct VoiceTable {
    rows: usize,
    dim: usize,
    data: Vec<f32>,
}

impl VoiceTable {
    /// Style row for a chunk of `token_len` phoneme ids:
    /// `min(token_len, rows) - 1`.
    fn style_row(&self, token_len: usize) -> &[f32] {
        let row = token_len.min(self.rows).saturating_sub(1);
        &self.data[row * self.dim..(row + 1) * self.dim]
    }
}

struct Engine {
    /// Shared process-wide ORT environment (see `super::ort_env`).
    #[allow(dead_code)]
    env: &'static ort::environment::Environment,
    /// `Session::run` takes `&mut self`; a mutex serializes concurrent
    /// requests through the graph.
    session: Mutex<ort::session::Session>,
    /// char -> token id, from `server/assets/kokoro_vocab.json`.
    vocab: HashMap<String, i64>,
    voices: HashMap<String, VoiceTable>,
}

static SLOT: super::EngineSlot<Engine> = super::EngineSlot::new();
static G2P_US: OnceLock<G2P> = OnceLock::new();
static G2P_GB: OnceLock<G2P> = OnceLock::new();

fn cache_dir() -> Result<PathBuf, TtsError> {
    let home = std::env::var("HOME").map_err(|_| TtsError::Engine("HOME is not set".into()))?;
    Ok(PathBuf::from(home).join(".cache/le-souffleur"))
}

fn load_engine(device: souffleur_server::config::Device) -> Result<Engine, TtsError> {
    let cache = cache_dir()?;
    let onnx_path = cache.join("kokoro-v1.0.onnx");
    let voices_path = cache.join("voices-v1.0.bin");
    for path in [&onnx_path, &voices_path] {
        if !path.exists() {
            return Err(TtsError::Engine(format!(
                "missing model file: {} (download from \
                 https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/)",
                path.display()
            )));
        }
    }

    let env = super::ort_env()?;
    let providers = super::execution_providers(device);
    let mut builder =
        ort::session::Session::builder(&env).map_err(|e| TtsError::Engine(e.to_string()))?;
    if !providers.is_empty() {
        builder = builder
            .with_execution_providers(providers)
            .map_err(|e| TtsError::Engine(e.to_string()))?;
    }
    let session = builder
        .commit_from_file(&onnx_path)
        .map_err(|e| TtsError::Engine(e.to_string()))?;

    let vocab: HashMap<String, i64> =
        serde_json::from_str(include_str!("../../assets/kokoro_vocab.json"))
            .map_err(|e| TtsError::Engine(format!("kokoro_vocab.json: {e}")))?;

    // The voice table is a numpy .npz zip; each entry is float32 [rows, 256].
    let mut archive =
        npyz::npz::NpzArchive::open(&voices_path).map_err(|e| TtsError::Engine(e.to_string()))?;
    let names: Vec<String> = archive.array_names().map(str::to_string).collect();
    let mut voices = HashMap::with_capacity(names.len());
    for name in names {
        let npy = archive
            .by_name(&name)
            .map_err(|e| TtsError::Engine(e.to_string()))?
            .ok_or_else(|| TtsError::Engine(format!("voice '{}' vanished", name)))?;
        // The shipped table is [510, 1, 256] per voice (the plan's fact sheet
        // says [rows, 256]); accept any shape and treat the trailing axes as
        // one flat row of `dim` floats.
        let shape: Vec<usize> = npy.shape().iter().map(|&d| d as usize).collect();
        if shape.is_empty() {
            return Err(TtsError::Engine(format!("voice '{name}': empty style table")));
        }
        let rows = shape[0];
        let dim: usize = shape[1..].iter().product();
        let data: Vec<f32> = npy.into_vec().map_err(|e| TtsError::Engine(e.to_string()))?;
        if data.len() != rows * dim {
            return Err(TtsError::Engine(format!(
                "voice '{name}': shape {shape:?} but {} floats",
                data.len()
            )));
        }
        voices.insert(name, VoiceTable { rows, dim, data });
    }

    Ok(Engine { env, session: Mutex::new(session), vocab, voices })
}

fn engine(device: souffleur_server::config::Device) -> Result<std::sync::Arc<Engine>, TtsError> {
    SLOT.get(device, load_engine)
}

/// misaki-rs G2P instances are pure data (hash maps, regexes); build one per
/// language and keep it for the process lifetime.
fn g2p_for(voice_id: &str) -> &'static G2P {
    if voice_id.starts_with("bm_") {
        G2P_GB.get_or_init(|| G2P::new(Language::EnglishGB))
    } else {
        G2P_US.get_or_init(|| G2P::new(Language::EnglishUS))
    }
}

/// Synthesize `text` with a Kokoro voice id (`af_*`, `am_*`, `bm_*`, ...).
pub fn synthesize(text: &str, voice_id: &str, speed: f32) -> Result<(Vec<f32>, u32, Option<Vec<(f64, f64)>>), TtsError> {
    if text.trim().is_empty() {
        return Err(TtsError::NothingToSpeak);
    }

    // Kokoro v1.0 is English-only; if English was deselected in the installer
    // (so its voice list and engine are hidden), refuse rather than synthesize
    // into a missing model.
    if !super::filter_allows("en") {
        return Err(TtsError::UnknownVoice(voice_id.to_string()));
    }

    let device = super::selected_device();
    let eng = engine(device)?;
    let table = eng
        .voices
        .get(voice_id)
        .ok_or_else(|| TtsError::UnknownVoice(voice_id.to_string()))?;

    let (phonemes, _tokens) = g2p_for(voice_id)
        .g2p(text)
        .map_err(|e| TtsError::Engine(format!("G2P failed: {e}")))?;

    // Keep only phoneme characters that are keys of the token table.
    let ids: Vec<i64> = phonemes
        .chars()
        .filter_map(|c| eng.vocab.get(&c.to_string()).copied())
        .collect();
    if ids.is_empty() {
        return Err(TtsError::NothingToSpeak);
    }

    // Split into chunks of at most CHUNK_PHONEMES phonemes.
    let mut samples: Vec<f32> = Vec::new();
    let mut first = true;
    for chunk in ids.chunks(CHUNK_PHONEMES) {
        if !first {
            let silence = (CHUNK_SILENCE_SECS * SAMPLE_RATE as f64) as usize;
            samples.extend(std::iter::repeat(0.0f32).take(silence));
        }
        first = false;
        samples.extend(run_chunk(&eng, table, chunk, speed)?);
    }

    // Kokoro's graph emits no per-token durations, so we cannot give real
    // alignment. Spread the audio across words by syllable count (a better
    // proxy for spoken length than letter count). Returns None only for
    // degenerate input; the client also falls back gracefully.
    let duration = samples.len() as f64 / SAMPLE_RATE as f64;
    let timings = syllable_schedule(text, duration);

    Ok((samples, SAMPLE_RATE, timings))
}

/// Per-word `(start, end)` seconds spread across the whitespace-separated
/// words of `text`. Weights are syllable counts with extra dwell after
/// punctuation (mirrors the client's letter-count heuristic, but in
/// pronounced-syllable units, which track Kokoro's rendering more closely).
/// Returns `None` when there is nothing to schedule.
fn syllable_schedule(text: &str, duration: f64) -> Option<Vec<(f64, f64)>> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() || duration <= 0.0 {
        return None;
    }
    let weights: Vec<f64> = words.iter().map(|w| word_weight(w)).collect();
    let total: f64 = weights.iter().sum();
    if total <= 0.0 {
        return None;
    }
    let mut t = 0.0f64;
    let mut out = Vec::with_capacity(words.len());
    for w in &weights {
        let slot = duration * (w / total);
        out.push((t, t + slot));
        t += slot;
    }
    Some(out)
}

/// Weight of one word: syllable count, plus dwell after clause/sentence
/// punctuation (a comma roughly doubles a short word's slot; terminal
/// punctuation quadruples it).
fn word_weight(word: &str) -> f64 {
    let mut w = syllable_count(word) as f64;
    if ends_with_punct(word, &[',', ';', ':']) {
        w += 2.0;
    } else if ends_with_sentence_punct(word) {
        w += 4.0;
    }
    w
}

fn ends_with_punct(word: &str, puncts: &[char]) -> bool {
    word.chars().last().is_some_and(|c| puncts.contains(&c))
}

/// Sentence-final punctuation, tolerating one trailing quote/bracket
/// (`dog."` / `dog.)'`).
fn ends_with_sentence_punct(word: &str) -> bool {
    let trimmed = word.trim_end_matches(['"', '\'', ')', ']', '}', '\u{2019}', '\u{201d}', '»']);
    trimmed.chars().last().is_some_and(|c| matches!(c, '.' | '!' | '?'))
}

/// Syllable estimate for one word: count maximal runs of vowel letters
/// (aeiouy). A floor of 1 keeps punctuation-only tokens from collapsing the
/// schedule. This is a heuristic, not a linguistic count.
fn syllable_count(word: &str) -> usize {
    let w: String = word
        .chars()
        .filter(|c| c.is_alphabetic())
        .collect::<String>()
        .to_lowercase();
    if w.is_empty() {
        return 1;
    }
    let is_vowel = |c: char| "aeiouy".contains(c);
    let mut count = 0usize;
    let mut in_vowel = false;
    for c in w.chars() {
        if is_vowel(c) {
            if !in_vowel {
                count += 1;
                in_vowel = true;
            }
        } else {
            in_vowel = false;
        }
    }
    count.max(1)
}

fn run_chunk(
    eng: &Engine,
    table: &VoiceTable,
    ids: &[i64],
    speed: f32,
) -> Result<Vec<f32>, TtsError> {
    // Graph token sequence: [0] + ids + [0].
    let tokens: Vec<i64> = std::iter::once(0i64)
        .chain(ids.iter().copied())
        .chain(std::iter::once(0i64))
        .collect();

    let style_row = table.style_row(ids.len());
    let style = ndarray::Array2::<f32>::from_shape_vec((1, style_row.len()), style_row.to_vec())
        .map_err(|e| TtsError::Engine(e.to_string()))?;
    let tokens_arr =
        ndarray::Array2::<i64>::from_shape_vec((1, tokens.len()), tokens)
            .map_err(|e| TtsError::Engine(e.to_string()))?;
    let speed = ndarray::Array1::<f32>::from_vec(vec![speed]);

    // The guard lives for the whole function; one request at a time through
    // the graph.
    let mut session = eng
        .session
        .lock()
        .map_err(|_| TtsError::Engine("ORT session mutex poisoned".into()))?;
    let outputs = session
        .run(ort::inputs![
            "tokens" => ort::value::Tensor::from_array(tokens_arr)
                .map_err(|e| TtsError::Engine(e.to_string()))?,
            "style" => ort::value::Tensor::from_array(style)
                .map_err(|e| TtsError::Engine(e.to_string()))?,
            "speed" => ort::value::Tensor::from_array(speed)
                .map_err(|e| TtsError::Engine(e.to_string()))?,
        ])
        .map_err(|e| TtsError::Engine(format!("ONNX inference failed: {e}")))?;

    let view = outputs["audio"]
        .try_extract_array::<f32>()
        .map_err(|e| TtsError::Engine(e.to_string()))?;
    Ok(view.iter().copied().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_row_is_min_token_len_minus_one() {
        let t = VoiceTable { rows: 10, dim: 2, data: vec![0.0; 20] };
        assert_eq!(t.style_row(0), &t.data[0..2]); // saturating_sub keeps row 0
        assert_eq!(t.style_row(1), &t.data[0..2]);
        assert_eq!(t.style_row(5), &t.data[8..10]);
        assert_eq!(t.style_row(999), &t.data[16..18]); // clamped to last row
    }

    #[test]
    fn syllable_count_counts_vowel_groups() {
        assert_eq!(syllable_count("the"), 1);
        assert_eq!(syllable_count("hello"), 2);
        assert_eq!(syllable_count("bee"), 1);
        assert_eq!(syllable_count("beautiful"), 3); // eau + i + u
        assert_eq!(syllable_count("rhythm"), 1); // y counts as a vowel
        assert_eq!(syllable_count("!!!"), 1); // floor of 1
    }

    #[test]
    fn word_weight_adds_punctuation_dwell() {
        assert_eq!(word_weight("cat"), 1.0);
        assert_eq!(word_weight("cat,"), 3.0); // +2 for the comma
        assert_eq!(word_weight("cat."), 5.0); // +4 for sentence-final period
        assert_eq!(word_weight("cat!\""), 5.0); // trailing quote tolerated
        assert_eq!(word_weight("cat:"), 3.0);
    }

    #[test]
    fn syllable_schedule_is_contiguous_and_spans_duration() {
        let s = syllable_schedule("one two three four.", 4.0).unwrap();
        assert_eq!(s.len(), 4);
        assert_eq!(s[0].0, 0.0);
        assert!((s[3].1 - 4.0).abs() < 1e-9);
        for w in s.windows(2) {
            assert!((w[1].0 - w[0].1).abs() < 1e-9);
        }
        // sentence-final word gets the most time (1 syllable + 4 dwell)
        for w in &s[..3] {
            assert!(s[3].1 - s[3].0 > w.1 - w.0);
        }
        assert_eq!(syllable_schedule("", 1.0), None);
        assert_eq!(syllable_schedule("hi", 0.0), None);
    }

    #[test]
    fn empty_text_is_nothing_to_speak() {
        // Voice lookup happens after the emptiness check, so this error does
        // not depend on the model being present.
        let err = super::super::kokoro::synthesize("", "af_heart", 1.0).unwrap_err();
        assert!(matches!(err, TtsError::NothingToSpeak));
    }
}
