// Tests for server-launcher.js with mocked fetch/chrome.
// Each test re-imports the module with a unique query string so the module
// cache (15 s TTL) doesn't leak between tests.
import { test } from "node:test";
import assert from "node:assert/strict";

const URL = "../js/server-launcher.js";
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

function mockChrome(impl) {
  const calls = [];
  globalThis.chrome = {
    runtime: {
      lastError: undefined,
      sendNativeMessage(host, msg, cb) {
        calls.push({ host, msg });
        if (impl) impl(host, msg, cb);
        else cb({ ok: true });
      },
    },
  };
  return calls;
}

function clearGlobals() {
  delete globalThis.fetch;
  delete globalThis.chrome;
}

test("probeServer true when the server answers", async () => {
  const { probeServer } = await fresh();
  mockFetch(async () => ({ ok: true }));
  assert.equal(await probeServer(), true);
  clearGlobals();
});

test("probeServer false on network error", async () => {
  const { probeServer } = await fresh();
  mockFetch(async () => { throw new TypeError("fetch failed"); });
  assert.equal(await probeServer(), false);
  clearGlobals();
});

test("serverAvailable does not contact the native host when the server answers", async () => {
  const { serverAvailable } = await fresh();
  mockFetch(async () => ({ ok: true }));
  const hostCalls = mockChrome(() => { throw new Error("host must not be called"); });
  assert.equal(await serverAvailable(), true);
  assert.equal(hostCalls.length, 0);
  clearGlobals();
});

test("serverAvailable asks the native host to start the server, then succeeds on re-probe", async () => {
  const { serverAvailable, NATIVE_HOST } = await fresh();
  let calls = 0;
  mockFetch(async () => {
    calls += 1;
    if (calls === 1) throw new TypeError("connection refused");
    return { ok: true };
  });
  const hostCalls = mockChrome((host, msg, cb) => cb({ ok: true, started: true, port: 8000 }));
  assert.equal(await serverAvailable(), true);
  assert.equal(hostCalls.length, 1);
  assert.equal(hostCalls[0].host, NATIVE_HOST);
  assert.deepEqual(hostCalls[0].msg, { cmd: "ensure-server", port: 8000 });
  clearGlobals();
});

test("serverAvailable false when no native host is registered", async () => {
  const { serverAvailable } = await fresh();
  mockFetch(async () => { throw new TypeError("connection refused"); });
  globalThis.chrome = { runtime: {} }; // no sendNativeMessage -> no host
  assert.equal(await serverAvailable(), false);
  clearGlobals();
});

test("serverAvailable false when the host reports failure", async () => {
  const { serverAvailable } = await fresh();
  mockFetch(async () => { throw new TypeError("connection refused"); });
  mockChrome((host, msg, cb) => cb({ ok: false, error: "spawn failed" }));
  assert.equal(await serverAvailable(), false);
  clearGlobals();
});

test("serverAvailable false when sendNativeMessage reports an error (host missing)", async () => {
  const { serverAvailable } = await fresh();
  mockFetch(async () => { throw new TypeError("connection refused"); });
  globalThis.chrome = {
    runtime: {
      lastError: { message: "Specified native messaging host not found." },
      sendNativeMessage(host, msg, cb) { cb(undefined); },
    },
  };
  assert.equal(await serverAvailable(), false);
  clearGlobals();
});

test("result is cached for a burst of calls", async () => {
  const { serverAvailable } = await fresh();
  const calls = mockFetch(async () => ({ ok: true }));
  await serverAvailable();
  await serverAvailable();
  await serverAvailable();
  assert.equal(calls.length, 1);
  clearGlobals();
});
