// tts/kokoro-server.js — Kokoro through the existing /synthesize endpoint.
import { AudioEngine } from "./audio-engine.js";
import { synthesizeUrl } from "../api.js";

export class KokoroServerEngine extends AudioEngine {
  constructor(voices) {
    super();
    this.id = "kokoro-server";
    this.label = "Kokoro (local server)";
    this.local = true;
    this._voices = voices || [];
  }

  async voices() { return this._voices; }

  async load(sentence, voiceId) {
    const url = await synthesizeUrl(sentence.text, voiceId);
    return { url, timings: null }; // v1: proportional highlight
  }
}