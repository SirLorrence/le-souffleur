// server-launcher.js — make sure the local le souffleur server is reachable.
//
// Chrome extensions cannot spawn processes, so the extension asks the native
// messaging host (com.souffleur.host, installed by `souffleur install`) to
// start souffleur-server when the probe fails. The web app has no
// chrome.runtime, so it simply reports up/down and callers fall back.
//
// Results are cached briefly so a burst of calls (engine list + first synth)
// triggers at most one native-host round trip.

const PROBE_TIMEOUT_MS = 1200;
const CACHE_MS = 15000;
const RETRY_DELAY_MS = 200;
const RETRIES = 10;

export const NATIVE_HOST = "com.souffleur.host";

const base = () => (typeof window !== "undefined" && window.SOUFFLEUR_BASE) || "";

// Port the local server listens on, derived from SOUFFLEUR_BASE (default 8000).
function serverPort() {
  try {
    const u = new URL(base() || "http://localhost:8000");
    return Number(u.port) || 8000;
  } catch (_) {
    return 8000;
  }
}

let cached = { at: 0, ok: false };
let inflight = null;

function nativeHostAvailable() {
  try {
    return (
      typeof chrome !== "undefined" &&
      !!chrome.runtime &&
      typeof chrome.runtime.sendNativeMessage === "function"
    );
  } catch (_) {
    return false; // sandboxed frame: accessing chrome.runtime throws
  }
}

export async function probeServer() {
  try {
    const ctl = new AbortController();
    const timer = setTimeout(() => ctl.abort(), PROBE_TIMEOUT_MS);
    try {
      const resp = await fetch(base() + "/tts/providers", { signal: ctl.signal });
      return resp.ok;
    } finally {
      clearTimeout(timer);
    }
  } catch (_) {
    return false;
  }
}

function askNativeHost() {
  return new Promise((resolve) => {
    try {
      chrome.runtime.sendNativeMessage(NATIVE_HOST, { cmd: "ensure-server", port: serverPort() }, (reply) => {
        if (chrome.runtime.lastError) return resolve(false); // host not installed / not allowed
        // The host itself probes the server before replying {ok:true}.
        resolve(!!reply && reply.ok === true);
      });
    } catch (_) {
      resolve(false);
    }
  });
}

// Ask the native host to (re)start the server, then re-probe. Only called when
// the direct probe already failed.
async function ensureViaNativeHost() {
  if (!nativeHostAvailable()) return false;
  const ok = await askNativeHost();
  if (!ok) return false;
  for (let i = 0; i < RETRIES; i++) {
    if (await probeServer()) return true;
    await new Promise((r) => setTimeout(r, RETRY_DELAY_MS));
  }
  return false;
}

/** True when the server answered /tts/providers (starting it first if we can). */
export async function serverAvailable({ force = false } = {}) {
  const now = Date.now();
  if (!force && now - cached.at < CACHE_MS) return cached.ok;
  if (inflight) return inflight;
  inflight = (async () => {
    let ok = await probeServer();
    if (!ok) ok = await ensureViaNativeHost();
    cached = { at: Date.now(), ok };
    return ok;
  })();
  try {
    return await inflight;
  } finally {
    inflight = null;
  }
}
