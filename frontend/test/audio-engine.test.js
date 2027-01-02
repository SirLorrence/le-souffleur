// Unit tests for tts/audio-engine.js — the shared base AudioEngine class.
// These only exercise the constructor and cacheKey, so they need no wasm and
// no browser Audio element.
import { test } from "node:test";
import assert from "node:assert/strict";
import { AudioEngine } from "../js/tts/audio-engine.js";

// A minimal subclass that implements the one abstract point the base touches
// in the constructor path: load(). It resolves to a fake entry so cacheKey
// bookkeeping has something to store.
class DummyEngine extends AudioEngine {
  constructor() {
    super();
    this.id = "dummy";
    this.label = "Dummy";
  }
  async load() {
    return { url: "blob:dummy", timings: null };
  }
}

test("constructor initializes _cache as a Map with a bound", () => {
  const e = new DummyEngine();
  assert.ok(e._cache instanceof Map, "the constructor must create the cache Map");
  assert.equal(e._cache.max, 24);
});

test("constructor sets the in-flight dedupe Map and defaults", () => {
  const e = new DummyEngine();
  assert.ok(e._pending instanceof Map);
  assert.deepEqual(e._words, []);
  assert.equal(e._lastWord, -1);
});

test("cacheKey joins engine id and voice id with the separator", () => {
  const e = new DummyEngine();
  const key = e.cacheKey({ text: "hello world" }, "voice-1");
  assert.equal(key, "dummy\u0000voice-1\u0000hello world");
});

test("load() is abstract and throws for the base class", () => {
  const e = new AudioEngine();
  return assert.rejects(() => e.load({ text: "x" }, "v"), /not implemented/);
});
