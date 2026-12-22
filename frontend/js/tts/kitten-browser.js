// tts/kitten-browser.js — Kitten-TTS 2 mini fully in the browser.
//
// Pipeline (mirror of server/src/tts/kitten.rs, per-word "path 2" phonemization):
//   words -> espeak-ng (WASM) or the misaki-en dictionary (English) -> fold ->
//   vocab ids -> [0] + ids + [10, 0] chunks of <=509 tokens -> ONNX graph
//   (input_ids i64, style f32[1,256], speed f32[1]) -> waveform + durations ->
//   trim/fades -> loudness-normalized PCM16 WAV.
//
// Model files come from the same Hugging Face repo the server-side installer
// downloads from, cached in the Cache API (~82 MB for the graph + per-voice
// style tables of ~5 MB). In the extension, the packaged files under
// models/kitten/ are used first and the Cache API is skipped; a web page
// always downloads from Hugging Face. Everything is vendored or fetched at
// runtime; the extension CSP is satisfied because no code is ever fetched
// from the network.
import { AudioEngine } from "./audio-engine.js";
import {
  SAMPLE_RATE,
  CHUNK_TOKENS,
  CHUNK_SILENCE_SAMPLES,
  END_TOKEN,
  chunkIds,
  frameChunk,
  normalizeLoudness,
  phonemesToIds,
  postprocess,
  splitWords,
  styleRow,
  wordSpansToTimings,
  readVoiceTable,
  encodePcm16Wav,
} from "./kitten-core.js";
import { unzipSync } from "../../vendor/fflate.mjs";

const MODEL_BASE = "https://huggingface.co/KittenML/kitten-tts-2-mini/resolve/main";
const CACHE_NAME = "souffleur-kitten-v1";

// espeak-ng voice names, matching server/src/tts/kitten.rs (`espeak_voice`).
const ESPEAK_VOICE = {
  en: "en-us",
  fr: "fr",
  de: "de",
  es: "es",
  it: "it",
  pt: "pt-br",
  ru: "ru",
  nl: "nl",
  tr: "tr",
  sv: "sv",
  da: "da",
  fi: "fi",
  hi: "hi",
  ko: "ko",
  ja: "ja",
  sw: "sw",
};

// Fetch with optional progress reporting. When `onProgress` is given, the
// body is read in chunks and `onProgress(received, total)` is called after
// each chunk; `total` is null when the response has no Content-Length.
// Without `onProgress` the response is returned unread (streamed).
async function fetchWithProgress(url, onProgress) {
  const resp = await fetch(url);
  if (!resp.ok) {
    throw new Error(`Couldn't fetch ${url} (HTTP ${resp.status}). Check your connection and try again.`);
  }
  if (!onProgress) return resp;
  const total = Number(resp.headers.get("content-length")) || null;
  if (!resp.body) { onProgress(null, total); return resp; }
  const reader = resp.body.getReader();
  const chunks = [];
  let received = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    chunks.push(value);
    received += value.length;
    onProgress(received, total);
  }
  return new Response(new Blob(chunks), {
    status: resp.status,
    statusText: resp.statusText,
    headers: resp.headers,
  });
}

async function cachedFetch(url, onProgress) {
  let cache = null;
  try {
    if (typeof caches !== "undefined") cache = await caches.open(CACHE_NAME);
  } catch (_) { /* cache unavailable (insecure context) — fall through */ }
  if (cache) {
    const hit = await cache.match(url);
    if (hit) return hit;
  }
  const resp = await fetchWithProgress(url, onProgress);
  if (cache) {
    try { await cache.put(url, resp.clone()); } catch (_) { /* quota — ignore, still usable */ }
  }
  return resp;
}

// Resolve a model file. In an extension context the packaged files under
// models/kitten/ are tried first (no Cache API for those); on any failure we
// fall back to Hugging Face. In a web page, always Hugging Face.
async function fetchModel(relPath, onProgress) {
  if (typeof chrome !== "undefined" && chrome.runtime?.getURL) {
    try {
      return await fetchWithProgress(chrome.runtime.getURL(`models/kitten/${relPath}`), onProgress);
    } catch (_) { /* packaged file missing or unreadable — use Hugging Face */ }
  }
  return cachedFetch(`${MODEL_BASE}/${relPath}`, onProgress);
}

const loadJson = async (relPath, onProgress) => (await fetchModel(relPath, onProgress)).json();
const loadBytes = async (relPath, onProgress) => new Uint8Array(await (await fetchModel(relPath, onProgress)).arrayBuffer());

// ---- espeak-ng (lazy, shared across voices) --------------------------------

let espeakPromise = null;
let espeakVoice = null;

function espeak() {
  if (!espeakPromise) {
    espeakPromise = (async () => {
      const mod = await import(new URL("../../vendor/espeak-ng/espeak-ng.js", import.meta.url).href);
      const factory = mod.default ?? mod;
      const m = await factory();
      return new m.eSpeakNGWorker();
    })();
  }
  return espeakPromise;
}

async function espeakPhonemes(text, lang) {
  const voice = ESPEAK_VOICE[lang] ?? lang;
  const worker = await espeak();
  if (espeakVoice !== voice) {
    worker.set_voice(voice);
    espeakVoice = voice;
  }
  const out = worker.synthesize_ipa(text);
  if (!out || typeof out.ipa !== "string") throw new Error("espeak-ng returned no phonemes");
  // Newlines separate sentences; the caller phonemizes word-by-word so there
  // is normally one line. Underscore separates phonemes within a word.
  return out.ipa.split("\n")[0].replace(/_/g, "").trim();
}

// ---- misaki (English) dictionary -------------------------------------------

let misakiPromise = null;
function misakiDict() {
  if (!misakiPromise) {
    misakiPromise = loadJson("g2p/cmu_misaki_us.json").then((obj) => new Map(Object.entries(obj)));
  }
  return misakiPromise;
}

/** Misaki-style lookup with light stemming. Returns null on miss. */
async function misakiLookup(word) {
  const dict = await misakiDict();
  const w = word.toLowerCase().replace(/[’‘]/g, "'");
  const candidates = [w];
  for (const suffix of ["'s", "s'", "s", "es", "ed", "ing", "ies"]) {
    if (w.endsWith(suffix) && w.length > suffix.length + 1) {
      const base = w.slice(0, -suffix.length);
      candidates.push(suffix === "ies" ? base + "y" : base);
      if (suffix === "ed" || suffix === "ing") candidates.push(base + "e");
    }
  }
  for (const c of candidates) {
    const hit = dict.get(c);
    if (hit) return hit;
  }
  return null;
}

/** Phonemize one whitespace-delimited word (English: misaki with espeak fallback). */
async function phonemizeWord(word, lang) {
  // Split leading/trailing punctuation off; those chars are literal vocab entries.
  const m = /^([^\p{L}\p{N}']*)([\p{L}\p{N}']+)?([^\p{L}\p{N}']*)$/u.exec(word);
  const [, pre = "", core = "", post = ""] = m ?? [];
  let body = "";
  if (core) {
    if (lang === "en") {
      body = (await misakiLookup(core)) ?? (await espeakPhonemes(core, "en"));
    } else {
      body = await espeakPhonemes(core, lang);
    }
  }
  return pre + body + post;
}

// ---- the engine ------------------------------------------------------------

export class KittenBrowserEngine extends AudioEngine {
  constructor() {
    super();
    this.id = "kitten-browser";
    this.label = "Kitten (in browser)";
    this.local = true;
    this._ready = null;
    this._voicesCfg = null;
    this._tables = new Map(); // lang -> Map(key -> {rows, dim, data})
  }

  static isSupported() {
    return typeof navigator !== "undefined" && typeof WebAssembly === "object" && !!(navigator.gpu || typeof WebAssembly !== "undefined");
  }

  async voices() {
    const cfg = await this._config();
    const out = [];
    for (const [lang, list] of Object.entries(cfg.voices ?? {})) {
      for (const v of list) {
        out.push({ id: `${v.key}-${lang}`, name: `${v.name} (${lang})`, lang, engine: "kitten" });
      }
    }
    return out;
  }

  _downloadProgress(label) {
    return (received, total) => {
      if (received == null) { this._status(`${label}…`); return; }
      const mb = (n) => (n / 1048576).toFixed(0);
      this._status(total
        ? `${label}… ${mb(received)} / ${mb(total)} MB`
        : `${label}… ${mb(received)} MB`);
    };
  }

  async _config() {
    if (!this._voicesCfg) this._voicesCfg = await loadJson("config.json");
    return this._voicesCfg;
  }

  /** Shared, cached engine state: config + vocab + ORT session. */
  async _ready_state() {
    if (!this._ready) {
      this._ready = (async () => {
        try {
          const [config, vocabJson, modelBytes] = await Promise.all([
            this._config(),
            loadJson("vocab.json"),
            loadBytes("kitten_tts_2_mini.onnx", this._downloadProgress("Downloading speech model")),
          ]);
        const ort = await import(new URL("../../vendor/ort-web/ort.webgpu.min.mjs", import.meta.url).href);
        ort.env.wasm.wasmPaths = new URL("../../vendor/ort-web/", import.meta.url).href;
        ort.env.logLevel = "error";
        if (typeof globalThis.crossOriginIsolated === "undefined" || !globalThis.crossOriginIsolated) {
          ort.env.wasm.numThreads = 1;
        }
        const session = await ort.InferenceSession.create(modelBytes, {
          executionProviders: navigator.gpu ? ["webgpu", "wasm"] : ["wasm"],
        });
        return { config, vocab: new Map(Object.entries(vocabJson)), session, ort };
        } finally {
          this._status(null);
        }
      })();
    }
    return this._ready;
  }

  /** Style table for (lang, key); parsed from the per-language npz on first use. */
  async _voiceTable(lang, key) {
    let perLang = this._tables.get(lang);
    if (!perLang) {
      let bytes;
      try {
        bytes = await loadBytes(`voices_${lang}.npz`, this._downloadProgress("Downloading voice"));
      } finally {
        this._status(null);
      }
      const files = unzipSync(bytes);
      perLang = new Map();
      for (const [name, data] of Object.entries(files)) {
        if (!name.endsWith(".npy")) continue;
        try {
          perLang.set(name.slice(0, -".npy".length), readVoiceTable(data));
        } catch (_) { /* skip unreadable member */ }
      }
      this._tables.set(lang, perLang);
    }
    const table = perLang.get(key);
    if (!table) throw new Error(`Voice '${key}' not found for language '${lang}'`);
    return table;
  }

  async load(sentence, voiceId) {
    const { vocab, session, ort } = await this._ready_state();
    const { key, lang } = parseVoiceId(voiceId);
    const table = await this._voiceTable(lang, key);

    const text = sentence.text.trim();
    if (!text) throw new Error("Nothing to speak");
    const words = splitWords(text);
    if (!words.length) throw new Error("Nothing to speak");

    // Per-word phonemization (espeak or misaki), joined by vocab space ids.
    const spaceId = vocab.get(" ");
    const ids = [];
    const tokenWord = [];
    for (let i = 0; i < words.length; i++) {
      const phonemes = await phonemizeWord(words[i], lang);
      for (const id of phonemesToIds(phonemes, vocab)) {
        ids.push(id);
        tokenWord.push(i);
      }
      if (i + 1 < words.length && spaceId !== undefined) {
        ids.push(spaceId);
        tokenWord.push(null);
      }
    }
    if (!ids.length) throw new Error("Nothing to speak (no phonemes produced).");

    const chunks = chunkIds(ids, CHUNK_TOKENS);
    const samples = [];
    const wordSpans = new Array(words.length).fill(null);
    let tokenPos = 0;
    let first = true;
    let durationsOk = true;

    for (const chunk of chunks) {
      if (!first) {
        for (let i = 0; i < CHUNK_SILENCE_SAMPLES; i++) samples.push(0);
      }
      const chunkBase = samples.length;
      const framed = BigInt64Array.from(frameChunk(chunk).map(BigInt));
      const style = styleRow(table, chunk.length);
      const feeds = {
        input_ids: new ort.Tensor("int64", framed, [1, framed.length]),
        style: new ort.Tensor("float32", Float32Array.from(style), [1, style.length]),
        speed: new ort.Tensor("float32", Float32Array.of(1), [1]),
      };
      const out = await session.run(feeds);
      // Output names are not guaranteed across ort builds; classify by dtype.
      let waveOut = null, durOut = null;
      for (const v of Object.values(out)) {
        const isInt = v.type === "int64" || v.type === "int32";
        if (isInt && !durOut) durOut = v.data; else if (!waveOut) waveOut = v.data;
      }
      if (!waveOut || !durOut) throw new Error("Kitten model returned unexpected outputs");
      const durations = Array.from(durOut, Number);
      const { samples: trimmed, spans } = postprocess(Float32Array.from(waveOut), durations, first);

      if (spans.length === chunk.length + 3) {
        for (let k = 0; k < chunk.length; k++) {
          const wi = tokenWord[tokenPos + k];
          if (wi == null) continue;
          const [s, e] = spans[k + 1];
          const gs = chunkBase + s, ge = chunkBase + e;
          const prev = wordSpans[wi];
          wordSpans[wi] = prev ? [Math.min(prev[0], gs), Math.max(prev[1], ge)] : [gs, ge];
        }
      } else {
        durationsOk = false;
      }
      tokenPos += chunk.length;
      for (let i = 0; i < trimmed.length; i++) samples.push(trimmed[i]);
      first = false;
    }

    const pcm = Float32Array.from(samples);
    normalizeLoudness(pcm);
    const bytes = encodePcm16Wav(pcm, SAMPLE_RATE);

    let timings = null;
    if (durationsOk) {
      const secs = wordSpansToTimings(wordSpans, pcm.length, SAMPLE_RATE);
      if (secs.length === words.length) {
        timings = secs.map(([start, end]) => ({ start, end }));
      }
    }
    return { url: URL.createObjectURL(new Blob([bytes], { type: "audio/wav" })), timings };
  }
}

function parseVoiceId(voiceId) {
  const bare = String(voiceId).replace(/^kitten:/, "");
  const idx = bare.lastIndexOf("-");
  if (idx <= 0) throw new Error(`Unknown Kitten voice: ${voiceId}`);
  return { key: bare.slice(0, idx), lang: bare.slice(idx + 1) };
}
