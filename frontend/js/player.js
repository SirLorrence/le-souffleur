// player.js — sentence player over a pluggable TTS engine.
import { splitWords } from "./tts/timing.js";

export class Player {
  constructor(segments, { getEngine, getVoice, onSentenceStart, onWord, onProgress, onEnded, onBuffering }) {
    this.segments = segments;
    this.getEngine = getEngine;
    this.getVoice = getVoice;
    this.onSentenceStart = onSentenceStart || (() => {});
    this.onWord = onWord || (() => {});
    this.onProgress = onProgress || (() => {});
    this.onEnded = onEnded || (() => {});
    this.onBuffering = onBuffering || (() => {});

    this.index = 0;
    this.speed = 1.0;
    this._run = 0;
    this._playing = false;
    this._paused = false;
  }

  setSpeed(rate) {
    this.speed = rate;
    const engine = this.getEngine();
    if (engine && engine.setRate) engine.setRate(rate);
  }

  async playFrom(index) {
    if (index < 0 || index >= this.segments.length) return;
    const engine = this.getEngine();
    if (!engine) return;

    engine.stop();
    const run = ++this._run;
    this.index = index;
    this._playing = true;
    this._paused = false;

    const seg = this.segments[index];
    const sentence = { text: seg.text, words: splitWords(seg.text) };
    this.onBuffering(true);

    // Start filling the lookahead buffer immediately (not only once audio
    // starts), so sentences after the first are synthesizing while sentence
    // one is still loading or playing. In-flight dedupe keeps the onStart
    // call below from duplicating these.
    this._prefetch(index);

    engine
      .speak(sentence, {
        voiceId: this.getVoice(),
        rate: this.speed,
        onStart: () => {
          if (run !== this._run) return;
          this.onBuffering(false);
          this.onSentenceStart(seg);
          this._prefetch(index);
        },
        onWord: (i) => { if (run === this._run) this.onWord(seg, i); },
        onProgress: (f) => { if (run === this._run) this.onProgress(f); },
        onEnd: () => { if (run === this._run) this._advance(); },
        onError: (err) => {
          console.warn("speak failed", err);
          if (run === this._run) { this.onBuffering(false); this._advance(); }
        },
      })
      .catch((err) => {
        console.warn("speak failed", err);
        if (run === this._run) { this.onBuffering(false); this._advance(); }
      });
  }

  _prefetch(index) {
    const engine = this.getEngine();
    if (!engine || !engine.prefetch) return;
    // depth 2 by default; the engine may widen it when synthesis is fast
    // relative to the sentence length (see audio-engine prefetchDepth).
    const depth = engine.prefetchDepth || 2;
    for (let i = 1; i <= depth; i++) {
      const seg = this.segments[index + i];
      if (seg) engine.prefetch({ text: seg.text, words: splitWords(seg.text) }, this.getVoice());
    }
  }

  _advance() {
    if (!this._playing) return;
    if (this.index + 1 >= this.segments.length) {
      this._playing = false;
      this.onEnded();
      return;
    }
    this.playFrom(this.index + 1);
  }

  play() {
    if (this._paused) {
      this._paused = false;
      this._playing = true;
      this.getEngine().resume();
      return;
    }
    this.playFrom(this.index);
  }

  pause() {
    if (!this._playing) return;
    this._paused = true;
    this._playing = false;
    this.getEngine().pause();
  }

  isPaused() { return !this._playing; }

  stop() {
    this._run++;
    this._playing = false;
    this._paused = false;
    this.getEngine().stop();
  }

  next() { this.playFrom(Math.min(this.index + 1, this.segments.length - 1)); }
  prev() { this.playFrom(Math.max(this.index - 1, 0)); }
}