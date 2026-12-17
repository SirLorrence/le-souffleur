// tts/webspeech.js — Web Speech API engine (system voices; no audio buffer).
import { wordStarts, wordIndexAtChar } from "./timing.js";

export class WebSpeechEngine {
  constructor() {
    this.id = "webspeech";
    this.label = "System voices";
    this.local = true;
    this._voices = null;
    this._rate = 1;
  }

  static isSupported() {
    return (
      typeof window !== "undefined" &&
      "speechSynthesis" in window &&
      typeof SpeechSynthesisUtterance !== "undefined"
    );
  }

  async voices() {
    if (this._voices) return this._voices;
    const synth = window.speechSynthesis;
    let list = synth.getVoices();
    if (!list.length) {
      list = await new Promise((resolve) => {
        const done = () => resolve(synth.getVoices());
        synth.addEventListener("voiceschanged", done, { once: true });
        setTimeout(() => {
          synth.removeEventListener("voiceschanged", done);
          resolve(synth.getVoices());
        }, 1500);
      });
    }
    this._voices = list.map((v) => ({ id: v.voiceURI, name: v.name, lang: v.lang, _voice: v }));
    return this._voices;
  }

  async speak(sentence, opts) {
    const synth = window.speechSynthesis;
    synth.cancel();
    // Chrome drops an utterance queued in the same tick as cancel().
    await new Promise((r) => setTimeout(r, 60));
    const u = new SpeechSynthesisUtterance(sentence.text);
    const v = (await this.voices()).find((x) => x.id === opts.voiceId);
    if (v && v._voice) u.voice = v._voice;
    u.rate = opts.rate ?? 1;
    const starts = wordStarts(sentence.text);
    let last = -1;
    u.onstart = () => { if (opts.onStart) opts.onStart(); };
    u.onboundary = (e) => {
      if (e.name && e.name !== "word") return;
      const i = wordIndexAtChar(starts, e.charIndex);
      if (i >= 0 && i !== last) { last = i; opts.onWord(i); }
    };
    u.onend = () => opts.onEnd();
    u.onerror = (e) => {
      const code = e && e.error;
      if (code === "canceled" || code === "interrupted") return;
      opts.onError(new Error(code || "speech error"));
    };
    synth.speak(u);
  }

  pause() { window.speechSynthesis.pause(); }
  resume() { window.speechSynthesis.resume(); }
  stop() { window.speechSynthesis.cancel(); }
  setRate(rate) { this._rate = rate; } // utterance.rate is fixed at speak() time — applies next sentence
}