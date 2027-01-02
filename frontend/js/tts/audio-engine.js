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
    // Cache. The bound is set on the next line, so this Map must exist first.
    this._cache = new Map();
    // Cache bound. 24 is enough to hold a few ahead of the current sentence
    // without unbounded growth. Evicted entries revoke their object URL.
    this._cache.max = 24;
    // In-flight dedupe. The key is the cache key. When a sentence is fetched
    // twice before the first response arrives, the second speak() awaits the
    // same promise and both calls share one HTTP round trip.
    this._pending = new Map();
    // Adaptive fetch depth. We look ahead 3 sentences by default; the engine
    // widens or narrows it (down to 2, up to 4) as synthesis proves fast or
    // slow relative to each sentence's audio length.
    this._prefetchDepth = 3;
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

  // The current fetch-ahead depth seen by the player. The engine adapts this
  // from the synth-time-vs-duration ratio (see _adaptDepth), within 2..4.
  get prefetchDepth() { return this._prefetchDepth; }

  cacheKey(sentence, voiceId) { return this.id + "\u0000" + voiceId + "\u0000" + sentence.text; }

  // Least-recently-used eviction. Drops entries past the bound, oldest first,
  // revoking each entry's object URL to free memory. The `key` passed here is
  // never evicted (it was just set); `keyUrl` is revoked instead. We keep the
  // loop short instead of rotating: a single sentence is evicted per miss,
  // so this costs at most one revoke and one delete per load.
  _cacheEvict(key, keyUrl) {
    if (keyUrl && typeof revokeObjectURL === "function") revokeObjectURL(keyUrl);
    this._cache.delete(key);
    for (let i = 0; i < this._cache.max; i++) {
      const oldestKey = this._cache.keys().next().value;
      if (oldestKey === undefined) break; // nothing left to evict
      const oldestUrl = this._cache.get(oldestKey).url;
      this._cache.delete(oldestKey);
      if (oldestUrl && typeof revokeObjectURL === "function") revokeObjectURL(oldestUrl);
    }
  }

  // Adapt the fetch-ahead depth from the last synth-time-to-duration ratio.
  // Fast synthesis (synthMs << durationMs) leaves spare time to fetch further
  // ahead, so we widen (toward 4). Slow synthesis (synthMs near durationMs)
  // narrows (toward 2). The depth stays within the 2..4 range.
  _adaptDepth(synthMs, entry) {
    if (!entry) return;
    const durMs = (this._audio && this._audio.duration) * 1000 || 0;
    if (!durMs) return;
    const ratio = synthMs / durMs;
    if (ratio < 0.5 && this._prefetchDepth < 4) this._prefetchDepth++;
    else if (ratio > 0.8 && this._prefetchDepth > 2) this._prefetchDepth--;
  }

  /** Subclass must implement: Promise<{url: string, timings: {start,end}[]|null}> */
  async load(sentence, voiceId) { throw new Error("load() not implemented"); }

  async prefetch(sentence, voiceId) {
    const key = this.cacheKey(sentence, voiceId);
    if (this._cache.has(key) || this._pending.has(key)) return;
    this._pending.set(key, this.load(sentence, voiceId).then((e) => {
      this._cache.set(key, e);
      this._pending.delete(key);
      this._cacheEvict(key, e ? e.url : undefined);
    }).catch(() => {
      this._pending.delete(key);
    }));
  }

  async speak(sentence, opts) {
    await initWasm(); // proportionalSchedule needs the shared wasm build
    this._opts = opts;
    const key = this.cacheKey(sentence, opts.voiceId);
    let entry = this._cache.get(key);
    if (!entry) {
      // Reuse an in-flight load. Two speak() calls for the same key before the
      // first response arrives await the same promise and share one fetch.
      if (this._pending.has(key)) entry = await this._pending.get(key);
      else {
        const synthStart = Date.now();
        entry = this.load(sentence, opts.voiceId).then((e) => {
          this._cache.set(key, e);
          this._pending.delete(key);
          return e;
        }).catch(() => null);
        this._pending.set(key, entry);
        entry = await entry;
        this._adaptDepth(Date.now() - synthStart, entry);
        // The cache may have grown past the bound; evict the oldest and revoke
        // its URL. The URL we just set (`entry.url`) is already stored under key.
        this._cacheEvict(key, entry ? entry.url : undefined);
      }
    }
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