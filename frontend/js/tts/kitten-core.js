// kitten-core.js — pure helpers for the in-browser Kitten-TTS engine.
// Mirrors server/src/tts/kitten.rs; kept free of DOM/fetch/ORT so it can run
// under `node --test`. The pipeline: words -> phonemes (caller supplies the
// G2P) -> token ids -> [0] + ids + [10, 0] chunks -> ONNX -> PCM.

export { splitWords } from "./timing.js";

export const SAMPLE_RATE = 24000;
/// The graph's BERT encoder has 512 position embeddings; longer input fails in `/bert/Expand`.
export const MAX_GRAPH_TOKENS = 512;
/// Phoneme ids per chunk, leaving room for the `[0]` / `[10, 0]` framing tokens.
export const CHUNK_TOKENS = MAX_GRAPH_TOKENS - 3;
/// Silence inserted between chunks: 0.15 s at 24 kHz.
export const CHUNK_SILENCE_SAMPLES = 3600;
/// End token appended after the phoneme ids (token sequence `[0] + ids + [10, 0]`).
export const END_TOKEN = 10;

/** Characters folded before mapping to vocab ids (same list as the server). */
const FOLD = [
  ["\u032A", ""],
  ["\u0329", ""],
  ["\u030D", ""],
  ["\u032F", ""],
  ["\u026D", "l"],
  ["\u026B", "l"],
  ["\u0275", "\u00F8"],
  ["\u03B5", "\u025B"],
  ["\u202F", " "],
  ["\t", " "],
  ["\u00BF", ""],
  ["\u00A1", ""],
];

export function fold(s) {
  let out = s.normalize("NFD");
  for (const [from, to] of FOLD) {
    if (out.includes(from)) out = out.split(from).join(to);
  }
  return out;
}

/** Map folded phoneme text to vocab ids, dropping characters not in the vocab. */
export function phonemesToIds(phonemes, vocab) {
  const ids = [];
  const cleaned = fold(phonemes);
  const get = typeof vocab.get === "function" ? (k) => vocab.get(k) : (k) => vocab[k];
  for (const ch of cleaned) {
    const id = get(ch);
    if (id !== undefined) ids.push(id);
  }
  return ids;
}

/**
 * Build the token stream for `words` using per-word phoneme strings.
 * `phonemize(word)` is called per word (sync or async result expected; use
 * buildTokenStreamAsync for async G2P). Tokens are the JS whitespace-split
 * words of the caller's text — the same split the player uses — so word
 * indexes line up with the client's highlight spans.
 */

/** Split ids into chunks of at most `size` tokens. */
export function chunkIds(ids, size = CHUNK_TOKENS) {
  const out = [];
  for (let i = 0; i < ids.length; i += size) out.push(ids.slice(i, i + size));
  return out;
}

/**
 * Build the framed graph input for a chunk: [0] + ids + [END_TOKEN, 0].
 * Returns an Array of numbers (callers wrap in a typed array).
 */
export function frameChunk(chunk) {
  return [0, ...chunk, END_TOKEN, 0];
}

/**
 * Voice style row for a chunk of `tokenLen` tokens:
 * `min(tokenLen - 1, 509)` clamped into [0, rows-1].
 */
export function styleRowIndex(tokenLen, rows) {
  return Math.min(Math.max(tokenLen - 1, 0), rows - 1);
}

/**
 * Trim/fade a raw graph output the way the server does (kitten.rs
 * `postprocess`): trim lead/trail per the per-token durations, record each
 * graph token's sample span (in post-trim coordinates), then apply short
 * linear fades.
 * @returns {{samples: Float32Array, spans: Array<[number, number]>}}
 */
export function postprocess(wave, durations, isFirstChunk) {
  if (!wave.length || !durations.length) return { samples: wave, spans: [] };
  const durs = durations.map(Number);
  const total = durs.reduce((a, b) => a + Math.max(0, b), 0);
  const spf = Math.max(1, Math.round(wave.length / Math.max(total, 1)));
  const sat = (n) => Math.max(0, n);
  const lead = isFirstChunk ? 0 : sat(durs[0] - 1) * spf;
  const trail = sat(durs[durs.length - 1] - 1) * spf;
  const doTrim = lead + trail + spf < wave.length;
  let out = wave;
  let offset = 0;
  if (doTrim) {
    const end = trail > 0 ? wave.length - trail : wave.length;
    out = wave.slice(lead, end);
    offset = lead;
  }
  const spans = [];
  let cum = 0;
  const finalLen = out.length;
  for (const d of durs) {
    const start = clampInt(cum - offset, 0, finalLen);
    cum += Math.max(0, d) * spf;
    const end = clampInt(cum - offset, 0, finalLen);
    spans.push([start, end]);
  }
  const f = Math.min(120, Math.floor(out.length / 8));
  for (let i = 0; i < f; i++) {
    const g = i / f;
    out[i] *= g;
    out[out.length - 1 - i] *= g;
  }
  return { samples: out, spans };
}

function clampInt(v, lo, hi) {
  return v < lo ? lo : v > hi ? hi : v;
}

/**
 * Turn per-word token spans (sample offsets, may contain nulls for
 * punctuation-only words) into `{start, end}` seconds. Missing spans get the
 * gap between their neighbours, mirroring the server. Returns null when the
 * caller should fall back to the proportional schedule (no spans at all).
 */
export function wordSpansToTimings(wordSpans, audioLen, sampleRate = SAMPLE_RATE) {
  const spans = wordSpans.slice();
  for (let i = 0; i < spans.length; i++) {
    if (spans[i] == null) {
      let left = 0;
      for (let j = i - 1; j >= 0; j--) { if (spans[j]) { left = spans[j][1]; break; } }
      let right = audioLen;
      for (let j = i; j < spans.length; j++) { if (spans[j]) { right = spans[j][0]; break; } }
      spans[i] = [left, right];
    }
  }
  return spans.map(([s, e]) => [s / sampleRate, e / sampleRate]);
}

// ---- loudness (same constants as the server and the wasm shared build) ----

export const TARGET_RMS = 0.1;
export const MAX_PEAK = 0.98;
export const MIN_RMS = 1e-4;
export const MIN_GAIN = 0.2;
export const MAX_GAIN = 6.0;

export function rms(samples) {
  if (!samples.length) return 0;
  let sum = 0;
  for (let i = 0; i < samples.length; i++) sum += samples[i] * samples[i];
  return Math.sqrt(sum / samples.length);
}

export function normalizeLoudness(samples) {
  const current = rms(samples);
  if (current < MIN_RMS) return 1.0;
  let peak = 0;
  for (let i = 0; i < samples.length; i++) peak = Math.max(peak, Math.abs(samples[i]));
  let gain = Math.min(MAX_GAIN, Math.max(MIN_GAIN, TARGET_RMS / current));
  if (peak * gain > MAX_PEAK) gain = MAX_PEAK / peak;
  for (let i = 0; i < samples.length; i++) samples[i] *= gain;
  return gain;
}

// ---- WAV encoding ---------------------------------------------------------

/** Encode float samples in [-1, 1] as a PCM 16-bit mono WAV (44-byte header). */
export function encodePcm16Wav(samples, sampleRate) {
  const bytes = new Uint8Array(44 + samples.length * 2);
  const view = new DataView(bytes.buffer);
  const writeStr = (off, s) => { for (let i = 0; i < s.length; i++) view.setUint8(off + i, s.charCodeAt(i)); };
  writeStr(0, "RIFF");
  view.setUint32(4, 36 + samples.length * 2, true);
  writeStr(8, "WAVE");
  writeStr(12, "fmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, sampleRate, true);
  view.setUint32(28, sampleRate * 2, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  writeStr(36, "data");
  view.setUint32(40, samples.length * 2, true);
  let off = 44;
  for (let i = 0; i < samples.length; i++) {
    const s = Math.max(-1, Math.min(1, samples[i]));
    view.setInt16(off, (s * 32767) | 0, true);
    off += 2;
  }
  return bytes;
}

// ---- .npy parsing (voices_*.npz members) ----------------------------------

/**
 * Parse a .npy file buffer into { shape, data: Float32Array }. Only little-endian
 * little-endian f4 (the voice tables) is supported; anything else throws.
 */
export function parseNpy(bytes) {
  if (bytes[0] !== 0x93 || String.fromCharCode(...bytes.slice(1, 6)) !== "NUMPY") {
    throw new Error("not a .npy file");
  }
  const major = bytes[6];
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let headerLen;
  let headerStart;
  if (major === 1) { headerLen = view.getUint16(8, true); headerStart = 10; }
  else { headerLen = view.getUint32(8, true); headerStart = 12; }
  const header = new TextDecoder().decode(bytes.subarray(headerStart, headerStart + headerLen));
  const descr = /'descr':\s*'([^']+)'/.exec(header)?.[1];
  const fortran = /'fortran_order':\s*(True|False)/.exec(header)?.[1] === "True";
  const shape = /'shape':\s*\(([^)]*)\)/.exec(header)?.[1].split(",").map(s => parseInt(s.trim(), 10)).filter(n => !Number.isNaN(n));
  if (descr !== "<f4") throw new Error(`unsupported npy dtype: ${descr}`);
  if (fortran) throw new Error("fortran-order npy not supported");
  const data = new Float32Array(bytes.buffer.slice(bytes.byteOffset + headerStart + headerLen, bytes.byteOffset + bytes.byteLength));
  return { shape, data };
}

/** Load a voice (key) from the unzipped entries of voices_<lang>.npz. */
export function readVoiceTable(npyBytes) {
  const { shape, data } = parseNpy(npyBytes);
  if (shape.length !== 2 || shape[1] !== 256) {
    throw new Error(`unexpected voice table shape: [${shape}]`);
  }
  return { rows: shape[0], dim: 256, data };
}

/** Pick the style row for a chunk of `tokenLen` phoneme tokens. */
export function styleRow(table, tokenLen) {
  const row = styleRowIndex(tokenLen, table.rows);
  return table.data.subarray(row * table.dim, (row + 1) * table.dim);
}
