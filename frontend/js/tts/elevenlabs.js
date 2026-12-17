// tts/elevenlabs.js — ElevenLabs cloud engine via the Rust proxy (key stays server-side).
import { AudioEngine } from "./audio-engine.js";
import { wordsFromCharAlignment } from "./timing.js";

export class ElevenLabsEngine extends AudioEngine {
  constructor(voices) {
    super();
    this.id = "elevenlabs";
    this.label = "ElevenLabs (cloud)";
    this.local = false;
    this._voices = voices || [];
  }

  async voices() { return this._voices; }

  async load(sentence, voiceId) {
    const base = (typeof window !== "undefined" && window.SOUFFLEUR_BASE) || "";
    const resp = await fetch(base + "/tts/elevenlabs", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ text: sentence.text, voice_id: voiceId }),
    });
    if (!resp.ok) throw new Error(`ElevenLabs failed (${resp.status})`);
    const data = await resp.json();

    const bin = atob(data.audio_base64 || "");
    const bytes = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
    const url = URL.createObjectURL(new Blob([bytes], { type: "audio/mpeg" }));

    const timings = data.alignment ? wordsFromCharAlignment(sentence.text, data.alignment) : null;
    return { url, timings };
  }
}