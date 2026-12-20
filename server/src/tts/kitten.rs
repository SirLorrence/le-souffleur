//! Kitten-TTS 2 mini, in-process.
//!
//! Pipeline (plan `the v4 rust plan (completed, removed; see NOTES.md and git history)`, fact sheet):
//! G2P (misaki-rs for English, espeak-rs 0.1 for every other language) ->
//! fold odd characters -> filter through `vocab.json` -> chunks of at most
//! 509 tokens -> `[0] + ids + [10, 0]` through the ONNX graph -> clip,
//! trim by graph durations, fade, join chunks with 0.15 s of silence.
//!
//! Model files live in `~/.cache/le-souffleur/kitten-tts-2-mini/`:
//! `config.json`, `vocab.json`, `kitten_tts_2_mini.onnx`, `voices_<lang>.npz`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use misaki_rs::{G2P, Language};
use serde::Serialize;

use super::TtsError;

pub const SAMPLE_RATE: u32 = 24000;
/// The graph's BERT encoder has 512 position embeddings; longer input fails in `/bert/Expand`.
const MAX_GRAPH_TOKENS: usize = 512;
/// Phoneme ids per chunk, leaving room for the `[0]` / `[10, 0]` framing tokens.
const CHUNK_TOKENS: usize = MAX_GRAPH_TOKENS - 3;
/// Silence inserted between chunks: 0.15 s at 24 kHz.
const CHUNK_SILENCE_SAMPLES: usize = 3600;
/// End token appended after the phoneme ids (token sequence `[0] + ids + [10, 0]`).
const END_TOKEN: i64 = 10;

/// One voice entry from `config.json` `voices`.
#[derive(serde::Deserialize)]
struct VoiceDef {
    key: String,
    name: String,
}

/// A voice as served by `GET /kitten/voices`.
#[derive(Serialize)]
pub struct VoiceInfo {
    pub id: String,
    pub name: String,
    pub lang: String,
    pub engine: &'static str,
}

/// espeak voice per Kitten language code (plan table, exact).
fn espeak_voice(lang: &str) -> Option<&'static str> {
    Some(match lang {
        // Plan table says "fr-fr", but the espeak-ng copy bundled inside
        // espeak-rs-sys 0.1.9 rejects that regional variant name via
        // espeak_SetVoiceByName (the newer system espeak-ng CLI accepts it).
        // "fr" works and is the same voice family. See NOTES.md.
        "fr" => "fr",
        "de" => "de",
        "es" => "es",
        "it" => "it",
        "pt" => "pt-br",
        "ru" => "ru",
        "nl" => "nl",
        "tr" => "tr",
        "sv" => "sv",
        "da" => "da",
        "fi" => "fi",
        "hi" => "hi",
        "ko" => "ko",
        "ja" => "ja",
        "sw" => "sw",
        "en" => "en-us",
        _ => return None,
    })
}

/// Characters folded before mapping to vocab ids (plan, exact list).
const FOLD: &[(&str, &str)] = &[
    ("\u{032a}", ""),
    ("\u{0329}", ""),
    ("\u{030d}", ""),
    ("\u{032f}", ""),
    ("\u{026d}", "l"),
    ("\u{026b}", "l"),
    ("\u{0275}", "\u{00f8}"),
    ("\u{03b5}", "\u{025b}"),
    ("\u{202f}", " "),
    ("\t", " "),
    ("\u{00bf}", ""),
    ("\u{00a1}", ""),
];

fn fold(s: &str) -> String {
    let mut out = s.to_string();
    for (from, to) in FOLD {
        if out.contains(from) {
            out = out.replace(from, to);
        }
    }
    out
}

/// One voice's style table: float32 `[510, 256]`, indexed by token count.
struct VoiceTable {
    rows: usize,
    dim: usize,
    data: Vec<f32>,
}

impl VoiceTable {
    /// Style row for a chunk of `token_len` tokens: `min(token_len - 1, rows - 1)`.
    fn style_row(&self, token_len: usize) -> &[f32] {
        let last = self.rows.saturating_sub(1);
        let row = token_len.saturating_sub(1).min(last);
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
    /// vocab character -> token id, from `kitten-tts-2-mini/vocab.json`.
    vocab: HashMap<String, i64>,
    /// Known language codes (config.json `languages` keys).
    languages: Vec<String>,
    /// Voice keys per language code (config.json `voices`).
    voices: HashMap<String, Vec<VoiceDef>>,
    /// Style tables, lazy-loaded per voice, keyed by `<key>-<lang>`.
    tables: Mutex<HashMap<String, Arc<VoiceTable>>>,
}

static SLOT: super::EngineSlot<Engine> = super::EngineSlot::new();
static G2P_US: OnceLock<G2P> = OnceLock::new();

fn cache_dir() -> Result<PathBuf, TtsError> {
    let home = std::env::var("HOME").map_err(|_| TtsError::Engine("HOME is not set".into()))?;
    Ok(PathBuf::from(home).join(".cache/le-souffleur/kitten-tts-2-mini"))
}

/// Whether `voices_<lang>.npz` exists in the Kitten cache dir.
fn npz_exists(lang: &str) -> bool {
    cache_dir()
        .map(|d| d.join(format!("voices_{lang}.npz")).exists())
        .unwrap_or(false)
}

/// A Kitten language is *available* when it is listed in `config.json`, its
/// `voices_<lang>.npz` exists in the cache dir, and the shared language
/// filter (`super::filter_allows`) allows it. This gates both the served
/// voice list (`voices()`) and synthesis (`synthesize()`). A missing filter
/// file means every language passes the filter part; an empty/all-comments
/// file means none do.
fn language_available(eng: &Engine, lang: &str) -> bool {
    eng.languages.iter().any(|l| l == lang) && npz_exists(lang) && super::filter_allows(lang)
}

fn load_engine(device: souffleur_server::config::Device) -> Result<Engine, TtsError> {
    let dir = cache_dir()?;
    let config_path = dir.join("config.json");
    let vocab_path = dir.join("vocab.json");
    let onnx_path = dir.join("kitten_tts_2_mini.onnx");
    for path in [&config_path, &vocab_path, &onnx_path] {
        if !path.exists() {
            return Err(TtsError::Engine(format!(
                "missing model file: {} (download the KittenML/kitten-tts-2-mini \
                 files from https://huggingface.co/KittenML/kitten-tts-2-mini/)",
                path.display()
            )));
        }
    }

    let config: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(&config_path)
            .map_err(|e| TtsError::Engine(format!("read config.json: {e}")))?,
    )
        .map_err(|e| TtsError::Engine(format!("config.json: {e}")))?;
    let languages: Vec<String> = config
        .get("languages")
        .and_then(|v| v.as_object())
        .map(|m| m.keys().cloned().collect())
        .ok_or_else(|| TtsError::Engine("config.json: no languages".into()))?;
    let voices: HashMap<String, Vec<VoiceDef>> = serde_json::from_value(
        config.get("voices").cloned().unwrap_or(serde_json::Value::Object(
            serde_json::Map::new(),
        )),
    )
    .map_err(|e| TtsError::Engine(format!("config.json voices: {e}")))?;

    let vocab: HashMap<String, i64> =
        serde_json::from_str(
            &std::fs::read_to_string(&vocab_path)
                .map_err(|e| TtsError::Engine(format!("read vocab.json: {e}")))?,
        )
            .map_err(|e| TtsError::Engine(format!("vocab.json: {e}")))?;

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

    Ok(Engine {
        env,
        session: Mutex::new(session),
        vocab,
        languages,
        voices,
        tables: Mutex::new(HashMap::new()),
    })
}

fn engine(device: souffleur_server::config::Device) -> Result<Arc<Engine>, TtsError> {
    SLOT.get(device, load_engine)
}

/// Load (once) the style table for voice `<key>` of language `lang`, from
/// `voices_<lang>.npz`. Every voice key in the file is a float32 `[510, 256]`
/// style table; we keep the one the voice id names.
fn voice_table(eng: &Engine, lang: &str, key: &str) -> Result<Arc<VoiceTable>, TtsError> {
    let cache_key = format!("{key}-{lang}");
    {
        let tables = eng
            .tables
            .lock()
            .map_err(|_| TtsError::Engine("voice table mutex poisoned".into()))?;
        if let Some(t) = tables.get(&cache_key) {
            return Ok(Arc::clone(t));
        }
    }
    let path = cache_dir()?.join(format!("voices_{lang}.npz"));
    if !path.exists() {
        return Err(TtsError::Engine(format!("missing voice file: {}", path.display())));
    }
    let mut archive =
        npyz::npz::NpzArchive::open(&path).map_err(|e| TtsError::Engine(e.to_string()))?;
    let npy = archive
        .by_name(key)
        .map_err(|e| TtsError::Engine(e.to_string()))?
        .ok_or_else(|| TtsError::UnknownVoice(format!("{key}-{lang}")))?;
    let shape: Vec<usize> = npy.shape().iter().map(|&d| d as usize).collect();
    if shape.len() < 2 {
        return Err(TtsError::Engine(format!("voice '{key}': unexpected shape {shape:?}")));
    }
    let rows = shape[0];
    let dim: usize = shape[1..].iter().product();
    let data: Vec<f32> = npy.into_vec().map_err(|e| TtsError::Engine(e.to_string()))?;
    if data.len() != rows * dim {
        return Err(TtsError::Engine(format!(
            "voice '{key}': shape {shape:?} but {} floats",
            data.len()
        )));
    }
    let table = Arc::new(VoiceTable { rows, dim, data });
    eng.tables
        .lock()
        .map_err(|_| TtsError::Engine("voice table mutex poisoned".into()))?
        .insert(cache_key, Arc::clone(&table));
    Ok(table)
}

/// G2P for one Kitten language: misaki-rs for English, espeak-rs otherwise.
fn phonemize(lang: &str, text: &str) -> Result<String, TtsError> {
    if lang == "en" {
        let g2p = G2P_US.get_or_init(|| G2P::new(Language::EnglishUS));
        let (phonemes, _tokens) = g2p
            .g2p(text)
            .map_err(|e| TtsError::Engine(format!("G2P failed: {e}")))?;
        return Ok(phonemes);
    }
    let voice = espeak_voice(lang)
        .ok_or_else(|| TtsError::Engine(format!("no espeak voice for language '{lang}'")))?;
    // espeak drops the space that followed any clause punctuation it emits
    // ("monde. Ceci" -> "mɔ̃d.səsˌi"), which would merge neighboring words and
    // break per-word alignment. So split the text at clause boundaries
    // (keeping the punctuation with its clause) and phonemize each segment
    // separately, then rejoin with single spaces. Segments are short enough
    // that intra-clause liaison/sandhi is preserved.
    let mut parts: Vec<String> = Vec::new();
    for seg in split_clauses(text) {
        if !seg.chars().any(|c| c.is_alphanumeric()) {
            continue; // pure punctuation: no words to align
        }
        let sentences = espeak_rs::text_to_phonemes(seg, voice, None, true, false)
            .map_err(|e| TtsError::Engine(format!("espeak G2P failed: {e}")))?;
        let joined = sentences.join(" ");
        if !joined.trim().is_empty() {
            parts.push(joined);
        }
    }
    Ok(parts.join(" "))
}


/// Split `text` into clause segments at runs of clause punctuation and line
/// breaks. Punctuation stays attached to the clause it ends, so every
/// segment contains only the words of one clause. See `phonemize`.
fn split_clauses(text: &str) -> Vec<&str> {
    let mut segments = Vec::new();
    let mut start = 0usize;
    let mut chars = text.char_indices().peekable();
    // A boundary char only closes a clause when what follows cannot be part of
    // the same word/token — otherwise we would split inside `Node.js`,
    // `1,000`, `3.14`, URLs, etc., and the G2P output would get phantom word
    // groups (which wrecks word alignment).
    let continues_token = |next: Option<char>| match next {
        Some(n) => n.is_alphanumeric(),
        None => false,
    };
    let is_boundary = |c: char, next: Option<char>| -> bool {
        match c {
            '\n' | '\r' => true,
            '.' | '!' | '?' | ',' | ';' => !continues_token(next),
            // ':' also separates URL/port segments (http://, host:8000) — keep those whole.
            ':' => !continues_token(next) && next != Some('/'),
            _ => false,
        }
    };
    let is_trailer = |c: char| matches!(c, '.' | '!' | '?' | ',' | ';' | ':' | '"' | ')' | '»' | '\'' | '\u{2019}' | '\u{201D}');
    while let Some((i, c)) = chars.next() {
        let next = chars.peek().map(|&(_, n)| n);
        if is_boundary(c, next) {
            let mut end = i + c.len_utf8();
            while let Some(&(j, c2)) = chars.peek() {
                if is_trailer(c2) {
                    end = j + c2.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }
            segments.push(&text[start..end]);
            start = end;
        }
    }
    if start < text.len() {
        segments.push(&text[start..]);
    }
    segments
}

/// Synthesize `text` with a Kitten voice id (`kitten:<key>-<lang>`).
///
/// Returns (samples in [-1.0, 1.0], sample rate, per-word timings). The
/// timings are `Some` when the model's per-token durations line up exactly
/// with the whitespace-separated words of `text` (one `(start, end)` pair in
/// seconds per word); `None` otherwise, in which case the client falls back
/// to its approximate schedule.
pub fn synthesize(text: &str, voice_id: &str, speed: f32) -> Result<(Vec<f32>, u32, Option<Vec<(f64, f64)>>), TtsError> {
    if text.trim().is_empty() {
        return Err(TtsError::NothingToSpeak);
    }

    let device = super::selected_device();
    let eng = engine(device)?;

    // Voice id: strip `kitten:`, split at the LAST hyphen for the lang.
    let bare = voice_id.strip_prefix("kitten:").unwrap_or(voice_id);
    let Some((key, lang)) = bare.rsplit_once('-') else {
        return Err(TtsError::UnknownVoice(voice_id.to_string()));
    };
    if !eng.languages.iter().any(|l| l == lang) {
        return Err(TtsError::UnknownVoice(voice_id.to_string()));
    }
    // The language is filtered out by the installer selection, or its voice
    // table is missing: refuse to synthesize before doing any work.
    if !language_available(&eng, lang) {
        return Err(TtsError::UnknownVoice(voice_id.to_string()));
    }
    let key_ok = eng
        .voices
        .get(lang)
        .map(|vs| vs.iter().any(|v| v.key == key))
        .unwrap_or(false);
    if !key_ok {
        return Err(TtsError::UnknownVoice(voice_id.to_string()));
    }

    // Words are split with JS `\s` semantics because the client (which owns
    // the highlight index space) splits the same text exactly that way in JS.
    let words = split_words_js(text);
    let has_alnum: Vec<bool> = words.iter().map(|w| w.chars().any(|c| c.is_alphanumeric())).collect();
    let n_words = words.len();

    // Path 1: phonemize the whole text (best prosody: liaison, cross-word
    // sandhi). Word boundaries are recovered from space tokens in the phoneme
    // stream, which fails when the G2P inserts or drops spaces/tokens in
    // surprising places (e.g. "Node.js" phonemized as "nˈOd dˈɑt ...", or
    // numerals EXPANDED into many words: "$5.99" -> "five dollars and ninety nine cents").
    // Path 2 (fallback): phonemize each word separately and stitch the streams
    // together with our own boundary markers. Boundary alignment is exact by
    // construction, at the cost of losing cross-word phonology.
    let space_id = eng.vocab.get(" ").copied();
    let ids = encode_whole_text(&eng, lang, text)?;
    let (ids, token_word) = match space_id.and_then(|sid| word_map(&ids, sid, &has_alnum)) {
        Some(map) => (ids, map),
        // Whole-text alignment failed (G2P inserted/dropped tokens, e.g.
        // numeral expansion): re-encode word by word, which aligns exactly.
        None => encode_per_word(&eng, lang, text)?,
    };
    if ids.is_empty() {
        return Err(TtsError::NothingToSpeak);
    }
    let mut word_spans: Vec<Option<(usize, usize)>> = vec![None; n_words];
    let mut durations_ok = true;

    // Chunks of at most CHUNK_TOKENS tokens, joined with silence.
    let mut samples: Vec<f32> = Vec::new();
    let mut first = true;
    let mut token_pos = 0usize; // index of the chunk's first token in `ids`
    for chunk in ids.chunks(CHUNK_TOKENS) {
        if !first {
            samples.extend(std::iter::repeat(0.0f32).take(CHUNK_SILENCE_SAMPLES));
        }
        let chunk_base = samples.len(); // where this chunk's audio lands
        let (chunk_samples, spans) = run_chunk(&eng, lang, key, chunk, first, speed)?;
        // spans[j] covers graph token j of this chunk, in chunk-local sample
        // coordinates; the chunk is framed as [0] + ids + [END, 0], so there
        // are ids.len() + 3 graph tokens and ids token k is graph token k+1.
        if spans.len() == chunk.len() + 3 {
            for (k, _) in chunk.iter().enumerate() {
                if let Some(wi) = token_word[token_pos + k] {
                    let (s, e) = spans[k + 1];
                    let (gs, ge) = (chunk_base + s, chunk_base + e);
                    let (ws, we) = word_spans[wi].unwrap_or((gs, ge));
                    word_spans[wi] = Some((ws.min(gs), we.max(ge)));
                }
            }
        } else {
            durations_ok = false;
        }
        token_pos += chunk.len();
        samples.extend(chunk_samples);
        first = false;
    }

    let timings = if durations_ok {
        let sr = SAMPLE_RATE as f64;
        // Words the G2P produced no tokens for (punctuation-only words like
        // "—" when the G2P drops them) get the gap between their neighbours,
        // so every word gets a real, ordered span.
        let audio_end = samples.len();
        for i in 0..word_spans.len() {
            if word_spans[i].is_none() {
                let left = word_spans[..i].iter().rev().flatten().next().map(|&(_, e)| e).unwrap_or(0);
                let right = word_spans[i..].iter().flatten().next().map(|&(s, _)| s).unwrap_or(audio_end);
                word_spans[i] = Some((left, right));
            }
        }
        Some(
            word_spans
                .into_iter()
                .map(|ws| {
                    let (s, e) = ws.expect("gaps filled");
                    (s as f64 / sr, e as f64 / sr)
                })
                .collect(),
        )
    } else {
        None
    };

    Ok((samples, SAMPLE_RATE, timings))
}

/// Push the vocab ids for (already folded) phonemes of one text unit.
/// "(" and ")" map to the id of ","; characters not in the vocab are dropped.
fn push_phoneme_ids(eng: &Engine, folded: &str, ids: &mut Vec<i64>) {
    let comma_id = eng.vocab.get(",").copied();
    for c in folded.chars() {
        let id = if c == '(' || c == ')' {
            comma_id
        } else {
            eng.vocab.get(&c.to_string()).copied()
        };
        if let Some(id) = id {
            ids.push(id);
        }
    }
}

/// Path 1: phonemize the whole text at once (best prosody). Returns the id
/// stream; word boundaries are recovered later by `word_map`.
fn encode_whole_text(eng: &Engine, lang: &str, text: &str) -> Result<Vec<i64>, TtsError> {
    let phonemes = phonemize(lang, text)?;
    let folded = fold(&phonemes);
    let mut ids = Vec::new();
    push_phoneme_ids(eng, &folded, &mut ids);
    Ok(ids)
}

/// Path 2 (fallback): phonemize each word separately and stitch the streams
/// together with our own single-space boundary tokens. Boundaries are exact
/// by construction; the returned map assigns every content token to its word
/// index (`None` for the inserted boundary spaces).
fn encode_per_word(eng: &Engine, lang: &str, text: &str) -> Result<(Vec<i64>, Vec<Option<usize>>), TtsError> {
    let space_id = eng.vocab.get(" ").copied();
    let words = split_words_js(text);
    let mut ids = Vec::new();
    let mut map: Vec<Option<usize>> = Vec::new();
    for (wi, w) in words.iter().enumerate() {
        let phonemes = phonemize(lang, w)?;
        let folded = fold(&phonemes);
        let before = ids.len();
        push_phoneme_ids(eng, &folded, &mut ids);
        map.resize(before, None);
        map.extend(std::iter::repeat(Some(wi)).take(ids.len() - before));
        if wi + 1 < words.len() {
            if let Some(sp) = space_id {
                ids.push(sp);
                map.push(None);
            }
        }
    }
    Ok((ids, map))
}

/// Map each id token to the whitespace-separated word of the original text it
/// belongs to.
///
/// Kitten's phoneme stream separates words with space tokens (id 16 in the
/// mini model's vocab). A maximal run of space tokens is a word boundary —
/// but only when content precedes it (leading/trailing runs are not
/// boundaries).
///
/// `has_alnum[i]` says whether word `i` contains any alphanumeric character.
/// G2P often emits zero phonemes for punctuation-only words (e.g. a lone em
/// dash dropped entirely), so strictly requiring one group per word would
/// needlessly reject the whole alignment. Instead:
///   * one group per word          -> direct map (covers G2P giving a token
///                                    to the punctuation word itself);
///   * one group per alnum word    -> punctuation-only words get no tokens;
///   * anything else               -> `None`, and the client falls back.
fn word_map(ids: &[i64], space_id: i64, has_alnum: &[bool]) -> Option<Vec<Option<usize>>> {
    let n_words = has_alnum.len();
    let n_content = has_alnum.iter().filter(|&&b| b).count();
    // Pass 1: count groups (maximal runs of non-space tokens).
    let mut n_groups = 0usize;
    let mut in_space_run = false;
    let mut seen_content = false;
    for &id in ids {
        if id == space_id {
            in_space_run = true;
            continue;
        }
        if in_space_run {
            if seen_content {
                n_groups += 1;
            }
            in_space_run = false;
        }
        seen_content = true;
    }
    if seen_content {
        n_groups += 1;
    }
    // Decide how groups map onto words.
    let group_to_word: Vec<usize> = if n_groups == n_words {
        (0..n_words).collect()
    } else if n_groups == n_content {
        (0..n_words).filter(|&i| has_alnum[i]).collect()
    } else {
        return None;
    };
    // Pass 2: assign token -> word.
    let mut out = vec![None; ids.len()];
    let mut group = 0usize;
    let mut in_space_run = false;
    let mut seen_content = false;
    for (i, &id) in ids.iter().enumerate() {
        if id == space_id {
            in_space_run = true;
            continue;
        }
        if in_space_run {
            if seen_content {
                group += 1;
            }
            in_space_run = false;
        }
        seen_content = true;
        out[i] = Some(group_to_word[group]);
    }
    Some(out)
}

/// Split exactly like JS `text.split(/\s+/)` (then `filter(Boolean)`), so the
/// server counts words the same way the web client does. Rust's
/// `str::split_whitespace` disagrees with JS `\s` on some code points (e.g.
/// U+0085 vs U+FEFF), which would silently desync the two word counts.
fn split_words_js(text: &str) -> Vec<&str> {
    fn is_js_space(c: char) -> bool {
        matches!(c,
            '\t' | '\n' | '\x0B' | '\x0C' | '\r' | ' ' | '\u{A0}'
            | '\u{1680}' | '\u{2000}'..='\u{200A}' | '\u{2028}' | '\u{2029}'
            | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}')
    }
    text.split(is_js_space).filter(|s| !s.is_empty()).collect()
}

fn run_chunk(
    eng: &Engine,
    lang: &str,
    key: &str,
    ids: &[i64],
    is_first_chunk: bool,
    speed: f32,
) -> Result<(Vec<f32>, Vec<(usize, usize)>), TtsError> {
    let table = voice_table(eng, lang, key)?;

    // Graph token sequence: [0] + ids + [10, 0].
    let tokens: Vec<i64> = std::iter::once(0i64)
        .chain(ids.iter().copied())
        .chain([END_TOKEN, 0i64])
        .collect();

    let style_row = table.style_row(ids.len());
    let style = ndarray::Array2::<f32>::from_shape_vec((1, style_row.len()), style_row.to_vec())
        .map_err(|e| TtsError::Engine(e.to_string()))?;
    let tokens_arr =
        ndarray::Array2::<i64>::from_shape_vec((1, tokens.len()), tokens)
            .map_err(|e| TtsError::Engine(e.to_string()))?;
    let speed = ndarray::Array1::<f32>::from_vec(vec![speed]);

    let mut session = eng
        .session
        .lock()
        .map_err(|_| TtsError::Engine("ORT session mutex poisoned".into()))?;
    let outputs = session
        .run(ort::inputs![
            "input_ids" => ort::value::Tensor::from_array(tokens_arr)
                .map_err(|e| TtsError::Engine(e.to_string()))?,
            "style" => ort::value::Tensor::from_array(style)
                .map_err(|e| TtsError::Engine(e.to_string()))?,
            "speed" => ort::value::Tensor::from_array(speed)
                .map_err(|e| TtsError::Engine(e.to_string()))?,
        ])
        .map_err(|e| TtsError::Engine(format!("ONNX inference failed: {e}")))?;

    let waveform: Vec<f32> = outputs["waveform"]
        .try_extract_array::<f32>()
        .map_err(|e| TtsError::Engine(e.to_string()))?
        .iter()
        .map(|x| x.clamp(-1.0, 1.0))
        .collect();
    let durations: Vec<i64> = outputs["durations"]
        .try_extract_array::<i64>()
        .map_err(|e| TtsError::Engine(e.to_string()))?
        .iter()
        .copied()
        .collect();

    Ok(postprocess(waveform, &durations, is_first_chunk))
}

/// Trim leading/trailing samples using the graph's per-token durations, then
/// apply the short linear fades. Also reports each graph token's sample span
/// in the returned audio: `spans[j]` is the `(start, end)` sample range of
/// graph token `j`. Pure function; unit-tested below.
fn postprocess(
    mut w: Vec<f32>,
    durations: &[i64],
    is_first_chunk: bool,
) -> (Vec<f32>, Vec<(usize, usize)>) {
    if w.is_empty() || durations.is_empty() {
        return (w, Vec::new());
    }
    let total: i64 = durations.iter().sum();
    let spf = ((w.len() as f64) / (total.max(1) as f64)).round().max(1.0) as usize;
    let lead = if is_first_chunk {
        0
    } else {
        (durations[0].saturating_sub(1) as usize) * spf
    };
    let trail = (durations[durations.len() - 1].saturating_sub(1) as usize) * spf;
    let do_trim = lead + trail + spf < w.len();
    if do_trim {
        w = if trail > 0 {
            w[lead..w.len() - trail].to_vec()
        } else {
            w[lead..].to_vec()
        };
    }
    // Per-graph-token sample spans, in the final (post-trim) coordinates.
    let offset = if do_trim { lead } else { 0 };
    let final_len = w.len();
    let mut spans = Vec::with_capacity(durations.len());
    let mut cum = 0usize;
    for &d in durations {
        let start = cum.saturating_sub(offset).min(final_len);
        cum += (d.max(0) as usize) * spf;
        let end = cum.saturating_sub(offset).min(final_len);
        spans.push((start, end));
    }
    // Linear fade in over the first f samples, fade out over the last f.
    let f = 120.min(w.len() / 8);
    let n = w.len();
    for i in 0..f {
        let g = i as f32 / f as f32;
        w[i] *= g;
        w[n - 1 - i] *= g;
    }
    (w, spans)
}

/// The Kitten voice list, as served by `GET /kitten/voices`:
/// `[{"id":"<key>-<lang>","name":"<name> (<lang>)","lang","engine"}]`.
pub fn voices() -> Result<Vec<VoiceInfo>, TtsError> {
    let eng = SLOT.get_cached(super::selected_device(), load_engine)?;
    let mut langs: Vec<&String> = eng.languages.iter().collect();
    langs.sort();
    let mut out = Vec::new();
    for lang in langs {
        if !language_available(&eng, lang) {
            continue;
        }
        let Some(defs) = eng.voices.get(lang) else { continue };
        for d in defs {
            out.push(VoiceInfo {
                id: format!("{}-{}", d.key, lang),
                name: format!("{} ({})", d.name, lang),
                lang: lang.to_string(),
                engine: "kitten",
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_row_clamps_at_last_row() {
        let t = VoiceTable { rows: 510, dim: 2, data: vec![0.0; 1020] };
        assert_eq!(t.style_row(1), &t.data[0..2]);
        assert_eq!(t.style_row(5), &t.data[8..10]);
        assert_eq!(t.style_row(510), &t.data[1018..1020]);
        assert_eq!(t.style_row(9999), &t.data[1018..1020]); // clamped to 509
    }

    #[test]
    fn fold_replaces_known_characters() {
        let folded = fold("\u{026d}\u{026b}\u{0275}\u{03b5}\u{202f}\t\u{00bf}\u{00a1}\u{032a}\u{0329}\u{030d}\u{032f}x");
        assert_eq!(folded, "ll\u{00f8}\u{025b}  x");
    }

    #[test]
    fn postprocess_trims_and_fades() {
        // 10 tokens, each duration 4 -> total 40; 80 samples -> spf = 2.
        let durations = vec![4i64; 10];
        let w: Vec<f32> = (0..80).map(|i| i as f32 / 80.0).collect();
        // First chunk: no lead trim, trail = (4-1)*2 = 6.
        let (out, spans) = postprocess(w.clone(), &durations, true);
        assert_eq!(out.len(), 80 - 6);
        // Non-first chunk also drops lead = (4-1)*2 = 6.
        let (out2, _) = postprocess(w, &durations, false);
        assert_eq!(out2.len(), 80 - 12);
        // Fade: first sample is 0, last sample is 0.
        assert_eq!(out[0], 0.0);
        let last = out.len() - 1;
        assert_eq!(out[last], 0.0);
        // Spans: one per graph token, contiguous, covering the final audio.
        assert_eq!(spans.len(), 10);
        assert_eq!(spans[0].0, 0);
        assert_eq!(spans[9].1, out.len());
        for j in 1..spans.len() {
            assert_eq!(spans[j].0, spans[j - 1].1);
        }
    }

    #[test]
    fn postprocess_no_trim_when_too_short() {
        let durations = vec![4i64; 10]; // total 40 -> spf >= 1
        let w = vec![0.5f32; 5];
        let (out, spans) = postprocess(w, &durations, false);
        assert_eq!(out.len(), 5); // lead+trail+spf >= len, nothing trimmed
        assert_eq!(spans.len(), 10);
        // No trim: spans are the raw cumulative positions, clamped to length.
        // spf floors at 1, so token 0 (duration 4) covers [0, 4).
        assert_eq!(spans[0], (0, 4.min(5)));
    }

    #[test]
    fn word_map_segments_on_space_runs() {
        // ids: c1 S S c2 c3 S c4 -> 3 words, boundaries after each run.
        let ids = vec![100, 16, 16, 101, 102, 16, 103];
        let alnum = [true, true, true];
        let map = word_map(&ids, 16, &alnum).unwrap();
        assert_eq!(
            map,
            vec![Some(0), None, None, Some(1), Some(1), None, Some(2)]
        );
        assert!(word_map(&ids, 16, &[true, true, true, true]).is_none()); // too few boundaries
    }

    #[test]
    fn word_map_rejects_mismatched_counts() {
        let ids = vec![100, 101, 16, 102];
        assert!(word_map(&ids, 16, &[true, true]).is_some()); // 2 words, 2 groups
        assert!(word_map(&ids, 16, &[true, true, true]).is_none()); // 3 words, only 2 groups
        assert!(word_map(&ids, 16, &[true, false]).is_some()); // n_groups == n_words -> direct map even if one is punct-only
        assert!(word_map(&[16, 16, 100, 16], 16, &[true]).is_some()); // leading run ignored
    }

    #[test]
    fn word_map_allows_zero_token_words() {
        // "a — b": G2P dropped the dash entirely -> 2 content groups for 3 words.
        let ids = vec![100, 16, 101];
        let map = word_map(&ids, 16, &[true, false, true]).unwrap();
        assert_eq!(map, vec![Some(0), None, Some(2)]); // dash word gets no tokens
        // G2P kept the dash as a token -> 3 groups for 3 words.
        let ids = vec![100, 16, 200, 16, 101];
        let map = word_map(&ids, 16, &[true, false, true]).unwrap();
        assert_eq!(map, vec![Some(0), None, Some(1), None, Some(2)]);
        // More groups than alnum words with punctuation present and even
        // one-to-one impossible -> None.
        let ids = vec![100, 16, 300, 16, 200, 16, 101]; // 4 groups, 2 content words
        assert!(word_map(&ids, 16, &[true, false, true]).is_none());
    }

    #[test]
    fn split_words_js_matches_js_semantics() {
        assert_eq!(split_words_js("a  b\u{A0}c"), ["a", "b", "c"]); // nbsp splits
        assert_eq!(split_words_js("a\u{FEFF}b"), ["a", "b"]); // JS \s matches FEFF
        assert_eq!(split_words_js("a\u{85}b"), ["a\u{85}b"]); // JS \s does NOT split NEL
        assert_eq!(split_words_js("  lead  trail "), ["lead", "trail"]);
        assert_eq!(split_words_js("\u{2028}x\u{2029}y"), ["x", "y"]);
    }

    #[test]
    fn split_clauses_keeps_intraword_punctuation() {
        assert_eq!(split_clauses("Node.js is great."), vec!["Node.js is great."]);
        assert_eq!(split_clauses("3.14 and 1,000 today."), vec!["3.14 and 1,000 today."]);
        assert_eq!(split_clauses("http://x.io/a?b=1 ok."), vec!["http://x.io/a?b=1 ok."]);
        assert_eq!(split_clauses("Dr. Smith works."), vec!["Dr.", " Smith works."]);
        assert_eq!(split_clauses("Hello, world. Yes!"), vec!["Hello,", " world.", " Yes!"]);
    }
}
