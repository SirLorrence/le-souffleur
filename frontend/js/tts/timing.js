// tts/timing.js — pure timing helpers (no DOM). Tested by frontend/test/timing.test.js.
//
// The proportional schedule lives in the shared wasm build (crates/souffleur-shared,
// syllable-weighted — the same schedule the server uses when an engine cannot
// report per-word timings). Call `initWasm()` once at startup (app.js does);
// `proportionalSchedule` throws if called before it resolves.
import { wasmModule } from "../wasm.js";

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
 * Spread `durationSec` across `words` by syllable weight (shared wasm
 * implementation, identical to the server's fallback schedule). Requires a
 * prior `await initWasm()`.
 * @param {string[]} words
 * @param {number} durationSec
 * @returns {{start:number,end:number}[]}
 */
export function proportionalSchedule(words, durationSec) {
  if (words.length === 0) return [];
  const mod = wasmModule();
  const json = mod.syllable_schedule(words.join(" "), durationSec);
  const parsed = JSON.parse(json);
  if (!parsed) return [];
  return parsed.map(([start, end]) => ({ start, end }));
}

/**
 * Validate a server-provided timing array for the words of a sentence.
 * Returns `[{start, end}, ...]` with finite numbers and `start <= end`,
 * or null when the value is missing, malformed, or empty. The client then
 * falls back to the proportional schedule.
 * @param {unknown} value
 * @returns {{start:number,end:number}[]|null}
 */
export function sanitizeTimings(value) {
  if (!Array.isArray(value) || value.length === 0) return null;
  const out = [];
  for (const t of value) {
    if (!t || typeof t !== "object") return null;
    const { start, end } = t;
    if (typeof start !== "number" || typeof end !== "number") return null;
    if (!Number.isFinite(start) || !Number.isFinite(end)) return null;
    if (end < start) return null;
    out.push({ start, end });
  }
  return out;
}
