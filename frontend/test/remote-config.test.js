// Tests for remote-config.js (tray/CLI ↔ browser sync mapping and HTTP).
import { test } from "node:test";
import assert from "node:assert/strict";

const URL = "../js/remote-config.js";
let counter = 0;
const fresh = () => import(`${URL}?t=${process.pid}-${counter++}`);

function mockFetch(handler) {
  const calls = [];
  globalThis.fetch = async (url, init) => {
    calls.push({ url, init });
    return handler(url, init);
  };
  return calls;
}

function clearGlobals() {
  delete globalThis.fetch;
}

const okJson = (obj) => ({ ok: true, json: async () => obj });

test("configVoiceToValue maps config ids to picker values", async () => {
  const { configVoiceToValue } = await fresh();
  assert.equal(configVoiceToValue("af_heart"), "kokoro-server:af_heart");
  assert.equal(configVoiceToValue("kitten:eleanor-en"), "kitten:eleanor-en");
  assert.equal(configVoiceToValue("  "), null);
  assert.equal(configVoiceToValue(""), null);
  assert.equal(configVoiceToValue(null), null);
});

test("valueToConfigVoice maps picker values back, rejects browser-only engines", async () => {
  const { valueToConfigVoice } = await fresh();
  assert.equal(valueToConfigVoice("kokoro-server:af_heart"), "af_heart");
  assert.equal(valueToConfigVoice("kitten:eleanor-en"), "kitten:eleanor-en");
  assert.equal(valueToConfigVoice("webspeech:Google US English"), null);
  assert.equal(valueToConfigVoice("kokoro-browser:af_heart"), null);
  assert.equal(valueToConfigVoice("kokoro-server:"), null);
  assert.equal(valueToConfigVoice(42), null);
});

test("value→config→value round-trips for server-backed engines", async () => {
  const { valueToConfigVoice, configVoiceToValue } = await fresh();
  for (const v of ["kokoro-server:af_heart", "kokoro-server:bm_george", "kitten:camille-fr"]) {
    assert.equal(configVoiceToValue(valueToConfigVoice(v)), v);
  }
});

test("fetchRemoteConfig parses speed and voice_id", async () => {
  const { fetchRemoteConfig } = await fresh();
  mockFetch(async () => okJson({ voice_id: "af_heart", speed: 1.25, enabled: true }));
  const cfg = await fetchRemoteConfig();
  assert.deepEqual(cfg, { speed: 1.25, voiceId: "af_heart" });
  clearGlobals();
});

test("fetchRemoteConfig returns null when the server is down", async () => {
  const { fetchRemoteConfig } = await fresh();
  mockFetch(async () => { throw new TypeError("fetch failed"); });
  assert.equal(await fetchRemoteConfig(), null);
  clearGlobals();
});

test("pushRemoteConfig sends only the provided fields", async () => {
  const { pushRemoteConfig } = await fresh();
  const calls = mockFetch(async () => okJson({ ok: true }));
  await pushRemoteConfig({ speed: 1.3 });
  assert.equal(calls.length, 1);
  assert.equal(calls[0].url, "/config");
  assert.deepEqual(JSON.parse(calls[0].init.body), { speed: 1.3 });

  await pushRemoteConfig({ voiceValue: "kitten:eleanor-en" });
  assert.deepEqual(JSON.parse(calls[1].init.body), { voice_id: "kitten:eleanor-en" });
  clearGlobals();
});

test("pushRemoteConfig skips browser-only voices without hitting the network", async () => {
  const { pushRemoteConfig } = await fresh();
  const calls = mockFetch(async () => okJson({ ok: true }));
  assert.equal(await pushRemoteConfig({ voiceValue: "webspeech:Samantha" }), false);
  assert.equal(calls.length, 0);
  clearGlobals();
});

test("startRemoteSync applies only when the remote config is fetchable", async () => {
  const { startRemoteSync } = await fresh();
  let calls = 0;
  mockFetch(async () => okJson({ voice_id: "af_heart", speed: 1.5 }));
  const sync = startRemoteSync(() => { calls += 1; }, 10);
  await new Promise((r) => setTimeout(r, 45));
  sync.stop();
  assert.ok(calls >= 1, "apply should have been called at least once");
  clearGlobals();
});

test("startRemoteSync keeps polling silently when the server is down", async () => {
  const { startRemoteSync } = await fresh();
  let calls = 0;
  mockFetch(async () => { throw new TypeError("down"); });
  const sync = startRemoteSync(() => { calls += 1; }, 10);
  await new Promise((r) => setTimeout(r, 45));
  sync.stop();
  assert.equal(calls, 0);
  clearGlobals();
});
