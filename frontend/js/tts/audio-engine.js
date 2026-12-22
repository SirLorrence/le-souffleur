// tts/audio-engine.js — shared base for engines that return playable audio.
import { proportionalSchedule } from "./timing.js";
import { initWasm } from "../wasm.js";

export class AudioEngine {
  constructor() {
    this._audio = null;
    this._raf = 0;
    this._opts = null;
    this._timings = null;
    this._words = [];
    this._lastWord = -1;
    this._cache = new Map();
    this.onStatus = null;
  }

  _status(msg) { if (typeof this.onStatus === "function") this.onStatus(msg); }

  get audio() {
    if (!this._audio) {
      this._audio = new Audio();
      this._audio.preload = "auto";
      this._audio.addEventListener("ended", () => this._finish());
    }
    return this._audio;
  }

  cacheKey(sentence, voiceId) { return this.id + "\u0000" + voiceId + "\u0000" + sentence.text; }

  /** Subclass must implement: Promise<{url: string, timings: {start,end}[]|null}> */
  async load(sentence, voiceId) { throw new Error("load() not implemented"); }

  async prefetch(sentence, voiceId) {
    const key = this.cacheKey(sentence, voiceId);
    if (this._cache.has(key)) return;
    try { this._cache.set(key, await this.load(sentence, voiceId)); } catch (_) { /* silent */ }
  }

  async speak(sentence, opts) {
    await initWasm(); // proportionalSchedule needs the shared wasm build
    this._opts = opts;
    const key = this.cacheKey(sentence, opts.voiceId);
    let entry = this._cache.get(key);
    if (!entry) { entry = await this.load(sentence, opts.voiceId); this._cache.set(key, entry); }
    if (this._opts !== opts) return; // superseded while loading

    this._words = sentence.words;
    // Use the server's per-word timings only when they line up exactly with
    // this sentence's words; otherwise fall back to the proportional schedule.
    this._timings =
      entry.timings && entry.timings.length === this._words.length ? entry.timings : null;
    this._lastWord = -1;

    const a = this.audio;
    a.src = entry.url;
    a.playbackRate = opts.rate ?? 1;
    await a.play();
    if (this._opts !== opts) return;
    if (opts.onStart) opts.onStart();
    this._loop();
  }

  _loop() {
    const a = this.audio;
    const o = this._opts;
    if (!o) return;
    const dur = a.duration || 0;
    const t = a.currentTime;
    const schedule = this._timings || proportionalSchedule(this._words, dur);
    let idx = -1;
    for (let i = 0; i < schedule.length; i++) {
      if (t >= schedule[i].start && t < schedule[i].end) { idx = i; break; }
    }
    if (idx === -1 && schedule.length && t >= schedule[schedule.length - 1].end) {
      idx = schedule.length - 1;
    }
    if (idx !== -1 && idx !== this._lastWord) { this._lastWord = idx; o.onWord(idx); }
    o.onProgress(dur ? Math.min(1, t / dur) : 0);
    if (!a.paused && !a.ended) this._raf = requestAnimationFrame(() => this._loop());
  }

  _finish() {
    cancelAnimationFrame(this._raf);
    const o = this._opts;
    this._opts = null;
    if (o) o.onEnd();
  }

  pause() { if (this._audio) { this._audio.pause(); cancelAnimationFrame(this._raf); } }
  resume() { if (this._audio) this._audio.play().then(() => { if (this._opts) this._loop(); }); }
  stop() {
    cancelAnimationFrame(this._raf);
    this._opts = null;
    if (this._audio) { this._audio.pause(); try { this._audio.currentTime = 0; } catch (_) {} }
  }
  setRate(rate) { if (this._audio) this._audio.playbackRate = rate; }
}