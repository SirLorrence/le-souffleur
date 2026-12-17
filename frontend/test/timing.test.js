import { test } from "node:test";
import assert from "node:assert/strict";
import {
  wordStarts, wordIndexAtChar, proportionalSchedule, wordsFromCharAlignment, splitWords,
} from "../js/tts/timing.js";

test("wordStarts returns char offsets", () => {
  assert.deepEqual(wordStarts("one two three"), [0, 4, 8]);
  assert.deepEqual(wordStarts("  lead  trail "), [2, 8]);
  assert.deepEqual(wordStarts(""), []);
});

test("wordIndexAtChar finds the containing word", () => {
  const s = [0, 4, 8];
  assert.equal(wordIndexAtChar(s, 0), 0);
  assert.equal(wordIndexAtChar(s, 3), 0);
  assert.equal(wordIndexAtChar(s, 4), 1);
  assert.equal(wordIndexAtChar(s, 99), 2);
  assert.equal(wordIndexAtChar(s, -1), -1);
});

test("splitWords splits on whitespace", () => {
  assert.deepEqual(splitWords(" a  b "), ["a", "b"]);
});

// --- ported from the old sync.test.js (wordSchedule -> proportionalSchedule) ---

test("schedule has one slot per word", () => {
  assert.equal(proportionalSchedule(["one", "two", "three"], 3).length, 3);
});

test("schedule starts at zero and ends at duration", () => {
  const s = proportionalSchedule(["one", "two", "three"], 3);
  assert.equal(s[0].start, 0);
  assert.ok(Math.abs(s.at(-1).end - 3) < 1e-9);
});

test("schedule is monotonic and contiguous", () => {
  const s = proportionalSchedule(["alpha", "b", "gamma", "d"], 4);
  for (let i = 0; i < s.length; i++) {
    assert.ok(s[i].end >= s[i].start);
    if (i > 0) assert.ok(Math.abs(s[i].start - s[i - 1].end) < 1e-9);
  }
});

test("longer words get more time than shorter words", () => {
  const s = proportionalSchedule(["a", "elephant"], 2);
  assert.ok(s[1].end - s[1].start > s[0].end - s[0].start);
});

test("a sentence-final period adds extra dwell time", () => {
  const plain = proportionalSchedule(["cat", "cat"], 2);
  const ended = proportionalSchedule(["cat", "cat."], 2);
  assert.ok(ended[1].end - ended[1].start > plain[1].end - plain[1].start);
});

test("empty word list returns empty schedule", () => {
  assert.deepEqual(proportionalSchedule([], 3), []);
});

// --- ElevenLabs alignment ---

test("wordsFromCharAlignment maps char times to word spans", () => {
  const text = "ab cd";
  const alignment = {
    characters: ["a", "b", " ", "c", "d"],
    character_start_times_seconds: [0, 0.1, 0.2, 0.3, 0.4],
    character_end_times_seconds: [0.1, 0.2, 0.3, 0.4, 0.5],
  };
  assert.deepEqual(wordsFromCharAlignment(text, alignment), [
    { start: 0, end: 0.3 },
    { start: 0.3, end: 0.5 },
  ]);
});

test("wordsFromCharAlignment returns null on length mismatch", () => {
  const alignment = {
    characters: ["a"],
    character_start_times_seconds: [0],
    character_end_times_seconds: [1],
  };
  assert.equal(wordsFromCharAlignment("ab cd", alignment), null);
});