// tts/kokoro-browser.js — Kokoro-82M inside the page (WebGPU).
// Web app only: the extension's MV3 CSP blocks remote imports.
import { AudioEngine } from "./audio-engine.js";
import { KokoroTTS } from "kokoro-js";

const MODEL_ID = "onnx-community/Kokoro-82M-v1.0-ONNX";
const VOICES = [
  { id: "af_heart", name: "Heart (US, female)", lang: "en-us" },
  { id: "af_bella", name: "Bella (US, female)", lang: "en-us" },
  { id: "am_michael", name: "Michael (US, male)", lang: "en-us" },
  { id: "bm_george", name: "George (UK, male)", lang: "en-gb" },
];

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
      this._tts = await KokoroTTS.from_pretrained(MODEL_ID, { dtype: "fp32", device: "webgpu" });
    }
    return this._tts;
  }

  async load(sentence, voiceId) {
    const tts = await this._model();
    const audio = await tts.generate(sentence.text, { voice: voiceId });
    const blob = audio.toBlob();   // transformers.js RawAudio -> WAV Blob
    return { url: URL.createObjectURL(blob), timings: null };
  }
}