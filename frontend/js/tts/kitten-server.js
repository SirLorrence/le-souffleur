// tts/kitten-server.js — Kitten-TTS 2 through the same /synthesize endpoint.
// Voice ids are "<key>-<language>" (e.g. eleanor-en); the "kitten:" prefix is
// what routes to the Kitten engine in the sidecar (app/main.py).
import { AudioEngine } from "./audio-engine.js";
import { synthesizeUrl } from "../api.js";

export class KittenServerEngine extends AudioEngine {
  constructor(voices) {
    super();
    this.id = "kitten";
    this.label = "Kitten-TTS 2 (local)";
    this.local = true;
    this._voices = voices || [];
  }

  async voices() { return this._voices; }

  async load(sentence, voiceId) {
    const url = await synthesizeUrl(sentence.text, `kitten:${voiceId}`);
    return { url, timings: null }; // Kitten has no word timestamps: proportional highlight
  }
}