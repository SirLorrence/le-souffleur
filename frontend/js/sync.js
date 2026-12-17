// sync.js — Highlights the active sentence/word from engine word-index events.
export class Highlighter {
  constructor(reader) {
    this.reader = reader;
    this._words = [];
    this._active = -1;
  }

  beginSentence(segmentId) {
    this._clearWord();
    this._words = this.reader.wordElements(segmentId);
    this._active = -1;
    this.reader.markActiveSentence(segmentId);
  }

  setWord(i) {
    if (i === this._active || i < 0 || i >= this._words.length) return;
    this._clearWord();
    const el = this._words[i];
    if (el) {
      el.classList.add("active");
      el.scrollIntoView({ block: "center", behavior: "smooth" });
    }
    this._active = i;
  }

  _clearWord() {
    if (this._active >= 0 && this._words[this._active]) {
      this._words[this._active].classList.remove("active");
    }
  }

  stop() { this._clearWord(); this._active = -1; }
}