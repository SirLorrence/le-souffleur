// tts/kitten-server.js — Kitten-TTS 2 through the /synthesize-timing endpoint.
// Voice ids are "<key>-<language>" (e.g. eleanor-en); the "kitten:" prefix is
// what routes to the Kitten engine in the server.
import { AudioEngine } from "./audio-engine.js";
import { synthesize } from "../api.js";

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
    return synthesize(sentence.text, `kitten:${voiceId}`);
  }
}
