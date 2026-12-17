// tts/timing.js — pure timing helpers (no DOM). Tested by frontend/test/timing.test.js.

/** Character offsets of every whitespace-separated word in `text`. */
export function wordStarts(text) {
  const starts = [];
  const re = /\S+/g;
  let m;
  while ((m = re.exec(text)) !== null) starts.push(m.index);
  return starts;
}

/** Index of the word containing `charIndex` in ascending `starts`, or -1. */
export function wordIndexAtChar(starts, charIndex) {
  let lo = 0;
  let hi = starts.length - 1;
  let ans = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (starts[mid] <= charIndex) {
      ans = mid;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  return ans;
}

/** Same split the reader uses to build word spans. */
export function splitWords(text) {
  return text.split(/\s+/).filter(Boolean);
}

/**
 * Spread `durationSec` across `words` by character length, with extra dwell
 * after punctuation. Used when an engine gives no timing data.
 * @param {string[]} words
 * @param {number} durationSec
 * @returns {{start:number,end:number}[]}
 */
export function proportionalSchedule(words, durationSec) {
  if (words.length === 0) return [];
  const weights = words.map((w) => {
    let weight = Math.max(w.replace(/[^\p{L}\p{N}]/gu, "").length, 1);
    if (/[,;:]$/.test(w)) weight += 2;
    if (/[.!?]["')\]]?$/.test(w)) weight += 4;
    return weight;
  });
  const total = weights.reduce((a, b) => a + b, 0);
  let t = 0;
  return weights.map((weight) => {
    const slot = { start: t, end: t + (weight / total) * durationSec };
    t = slot.end;
    return slot;
  });
}

/**
 * ElevenLabs character alignment -> per-word timings aligned to the words
 * from `splitWords(text)`. Returns null if alignment doesn't match the text.
 * @param {string} text
 * @param {{characters:string[], character_start_times_seconds:number[], character_end_times_seconds:number[]}} alignment
 * @returns {{start:number,end:number}[]|null}
 */
export function wordsFromCharAlignment(text, alignment) {
  if (!alignment || !Array.isArray(alignment.characters)) return null;
  const n = alignment.characters.length;
  if (n !== text.length) return null;
  const starts = wordStarts(text);
  if (starts.length === 0) return null;
  const out = [];
  for (let i = 0; i < starts.length; i++) {
    const from = starts[i];
    const to = (i + 1 < starts.length ? starts[i + 1] : n) - 1;
    const start = alignment.character_start_times_seconds[from];
    const end = alignment.character_end_times_seconds[to];
    if (typeof start !== "number" || typeof end !== "number") return null;
    out.push({ start, end });
  }
  return out;
}