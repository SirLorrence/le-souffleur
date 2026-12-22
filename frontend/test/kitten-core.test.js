import { test, before } from "node:test";
import assert from "node:assert/strict";
import { initWasm } from "../js/wasm.js";

before(() => initWasm());
import {
  fold,
  phonemesToIds,
  chunkIds,
  frameChunk,
  postprocess,
  wordSpansToTimings,
  encodePcm16Wav,
  parseNpy,
  readVoiceTable,
  styleRow,
  styleRowIndex,
  normalizeLoudness,
  rms,
  splitWords,
  CHUNK_TOKENS,
  CHUNK_SILENCE_SAMPLES,
  END_TOKEN,
} from "../js/tts/kitten-core.js";

test("fold matches the server fold table", () => {
  // \u026D->l, \u026B->l, \u0275->ø, \u03B5->ɛ, \u202F->space, tab->space,
  // \u00BF and \u00A1 dropped, and the four combining marks dropped.
  assert.equal(
    fold("\u026D\u026B\u0275\u03B5\u202F\t\u00BF\u00A1\u032A\u0329\u030D\u032Fx"),
    "ll\u00F8\u025B  x",
  );
  assert.equal(fold("\u0323a"), "\u0323a"); // untouched combining mark kept
});

test("phonemesToIds keeps vocab chars, drops others, NFD-normalizes", () => {
  const vocab = new Map([["h", 1], ["ə", 2], ["ˈ", 3], ["l", 4], ["o", 5], ["ʊ", 6], [" ", 16]]);
  assert.deepEqual(phonemesToIds("həlˈoʊ", vocab), [1, 2, 4, 3, 5, 6]);
  // unknown chars are dropped
  assert.deepEqual(phonemesToIds("hQəl", vocab), [1, 2, 4]);
});

test("chunkIds respects CHUNK_TOKENS", () => {
  const ids = Array.from({ length: CHUNK_TOKENS + 10 }, (_, i) => i);
  const chunks = chunkIds(ids);
  assert.equal(chunks.length, 2);
  assert.equal(chunks[0].length, CHUNK_TOKENS);
  assert.equal(chunks[1].length, 10);
});

test("frameChunk frames as [0, ...ids, END, 0]", () => {
  assert.deepEqual(frameChunk([7, 8]), [0, 7, 8, END_TOKEN, 0]);
});

test("postprocess trims lead/trail by durations and keeps sample count sane", () => {
  // 10 tokens, 4 samples per token -> 40 samples; durations all 4.
  const wave = new Float32Array(40).map((_, i) => (i < 4 ? 0 : 0.5)); // lead silence-ish
  const durations = Array(10).fill(4);
  const { samples, spans } = postprocess(wave, durations, true);
  assert.equal(spans.length, 10);
  // first chunk keeps its lead, trail trimmed: trail = (4-1)*spf = 3*1(spf=1) = 3
  assert.equal(samples.length, 37);
  for (const [s, e] of spans) {
    assert.ok(e >= s);
    assert.ok(e <= samples.length);
  }
});

test("postprocess on a non-first chunk trims the lead", () => {
  const wave = new Float32Array(40).fill(0.5);
  const durations = Array(10).fill(4);
  const { samples } = postprocess(wave, durations, false);
  // lead = (4-1)*1 = 3 samples trimmed, trail 3 trimmed
  assert.equal(samples.length, 34);
});

test("postprocess applies a fade-in (no hard click at the start)", () => {
  const wave = new Float32Array(48000).fill(0.5);
  const durations = Array(10).fill(4800);
  const { samples } = postprocess(wave, durations, true);
  assert.equal(samples[0], 0);
  assert.ok(Math.abs(samples[119] - 0.5 * (119 / 120)) < 1e-6);
});

test("wordSpansToTimings fills gaps from neighbours and converts to seconds", () => {
  const t = wordSpansToTimings([[0, 24000], null, [48000, 72000]], 72000, 24000);
  assert.deepEqual(t, [[0, 1], [1, 2], [2, 3]]);
});

test("wordSpansToTimings handles all-missing spans", () => {
  const t = wordSpansToTimings([null, null], 24000, 24000);
  assert.deepEqual(t, [[0, 1], [1, 1]]);
});

test("encodePcm16Wav writes a well-formed header", () => {
  const wav = encodePcm16Wav(Float32Array.of(0, 1, -1), 24000);
  assert.equal(String.fromCharCode(...wav.slice(0, 4)), "RIFF");
  assert.equal(String.fromCharCode(...wav.slice(8, 12)), "WAVE");
  assert.equal(new DataView(wav.buffer).getUint32(24, true), 24000);
  assert.equal(wav.length, 44 + 3 * 2);
  assert.equal(new DataView(wav.buffer).getInt16(44, true), 0);
  assert.equal(new DataView(wav.buffer).getInt16(46, true), 32767);
  assert.equal(new DataView(wav.buffer).getInt16(48, true), -32767);
});

test("parseNpy round-trips a v1 header", () => {
  const header = "{'descr': '<f4', 'fortran_order': False, 'shape': (2, 2), }";
  const padded = header + " ".repeat((16 - ((10 + header.length + 1) % 16)) % 16) + "\n";
  const headerBytes = new TextEncoder().encode(padded);
  const buf = new Uint8Array(10 + headerBytes.length + 16);
  buf.set([0x93, 0x4e, 0x55, 0x4d, 0x50, 0x59, 1, 0], 0);
  new DataView(buf.buffer).setUint16(8, headerBytes.length, true);
  buf.set(headerBytes, 10);
  const data = new Float32Array([1, 2, 3, 4]);
  new Uint8Array(buf.buffer).set(new Uint8Array(data.buffer), 10 + headerBytes.length);
  const { shape, data: parsed } = parseNpy(buf);
  assert.deepEqual(shape, [2, 2]);
  assert.deepEqual([...parsed], [1, 2, 3, 4]);
});

test("readVoiceTable + styleRow picks min(tokenLen-1, rows-1), clamped to 0", () => {
  const shape = [3, 256];
  const data = new Float32Array(3 * 256);
  data.fill(1, 0, 256);
  data.fill(2, 256, 512);
  data.fill(3, 512);
  const header = `{'descr': '<f4', 'fortran_order': False, 'shape': (${shape}), }`;
  const padded = header + " ".repeat((16 - ((10 + header.length + 1) % 16)) % 16) + "\n";
  const headerBytes = new TextEncoder().encode(padded);
  const buf = new Uint8Array(10 + headerBytes.length + data.byteLength);
  buf.set([0x93, 0x4e, 0x55, 0x4d, 0x50, 0x59, 1, 0], 0);
  new DataView(buf.buffer).setUint16(8, headerBytes.length, true);
  buf.set(headerBytes, 10);
  new Uint8Array(buf.buffer).set(new Uint8Array(data.buffer), 10 + headerBytes.length);
  const table = readVoiceTable(buf);
  assert.deepEqual([...styleRow(table, 1)], new Array(256).fill(1));
  assert.deepEqual([...styleRow(table, 3)], new Array(256).fill(3));
  assert.deepEqual([...styleRow(table, 999)], new Array(256).fill(3));
  assert.equal(styleRowIndex(0, 510), 0);
});

test("loudness matches server constants", () => {
  const quiet = new Float32Array(2400).fill(0.07);
  normalizeLoudness(quiet);
  assert.ok(Math.abs(rms(quiet) - 0.1) < 0.02);
  const silence = new Float32Array(100).fill(0);
  assert.equal(normalizeLoudness(silence), 1.0);
});

test("splitWords uses JS whitespace semantics", () => {
  assert.deepEqual(splitWords("  a\u00A0 b\tc\n"), ["a", "b", "c"]);
});
