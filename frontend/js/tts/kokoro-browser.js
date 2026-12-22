// tts/kokoro-browser.js — Kokoro-82M inside the page (WebGPU).
// The web app resolves "kokoro-js" through its import map (CDN). The extension
// sets globalThis.SOUFFLEUR_KOKORO_URL to its vendored copy instead, because
// the MV3 CSP forbids remote module imports. When the extension also sets
// SOUFFLEUR_ORT_URL, onnxruntime is pointed at the vendored JSEP wasm files
// instead of the CDN default.
import { AudioEngine } from "./audio-engine.js";
import { initWasm } from "../wasm.js";

const MODEL_ID = "onnx-community/Kokoro-82M-v1.0-ONNX";
const VOICES = [
  { id: "af_heart", name: "Heart (US, female)", lang: "en-us" },
  { id: "af_bella", name: "Bella (US, female)", lang: "en-us" },
  { id: "am_michael", name: "Michael (US, male)", lang: "en-us" },
  { id: "bm_george", name: "George (UK, male)", lang: "en-gb" },
];

let modulePromise = null;

function loadKokoro() {
  if (!modulePromise) {
    const specifier =
      (typeof globalThis !== "undefined" && globalThis.SOUFFLEUR_KOKORO_URL) || "kokoro-js";
    const p = import(specifier).then((mod) => {
      const runtime = typeof globalThis !== "undefined" ? globalThis : {};
      if (runtime.SOUFFLEUR_ORT_URL && mod.env) {
        // Point onnxruntime at the vendored JSEP files. kokoro-js re-exports
        // a facade with only a wasmPaths accessor (sets onnx.wasm.wasmPaths
        // internally); the full transformers.js env nests it instead.
        const e = mod.env;
        if (e.backends?.onnx?.wasm) e.backends.onnx.wasm.wasmPaths = runtime.SOUFFLEUR_ORT_URL;
        else e.wasmPaths = runtime.SOUFFLEUR_ORT_URL;
      }
      return mod;
    });
    modulePromise = p;
    // If the load fails, allow a later retry instead of caching the rejection.
    p.catch(() => {
      if (modulePromise === p) modulePromise = null;
    });
  }
  return modulePromise;
}

export class KokoroBrowserEngine extends AudioEngine {
  constructor() {
    super();
    this.id = "kokoro-browser";
    this.label = "Kokoro (in browser)";
    this.local = true;
    this._tts = null;
  }

  static isSupported() {
    return typeof navigator !== "undefined" && !!navigator.gpu;
  }

  async voices() { return VOICES; }   // static list — does NOT load the model

  async _model() {
    if (!this._tts) {
      const { KokoroTTS } = await loadKokoro();
      this._tts = await KokoroTTS.from_pretrained(MODEL_ID, { dtype: "fp32", device: "webgpu" });
    }
    return this._tts;
  }

  async load(sentence, voiceId) {
    const tts = await this._model();
    const audio = await tts.generate(sentence.text, { voice: voiceId });
    // Match the server pipeline: normalise to -20 dBFS RMS before playback,
    // then encode PCM16 WAV via the shared wasm build.
    const wasm = await initWasm();
    const raw = audio?.audio instanceof Float32Array ? audio.audio : Float32Array.from(audio?.audio ?? []);
    wasm.normalize_loudness(raw);
    const samples = raw;
    const bytes = wasm.encode_pcm16_wav(samples, audio.sampling_rate || 24000);
    const blob = new Blob([bytes], { type: "audio/wav" });
    return { url: URL.createObjectURL(blob), timings: null };
  }
}
