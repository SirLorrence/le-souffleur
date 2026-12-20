// tts/kokoro-server.js — Kokoro through the /synthesize-timing endpoint.
import { AudioEngine } from "./audio-engine.js";
import { synthesize } from "../api.js";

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
    return synthesize(sentence.text, voiceId);
  }
}
