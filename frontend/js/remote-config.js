// remote-config.js — keep the browser in step with ~/.config/souffleur/config.toml.
//
// The tray widget (souffleur-tray) and the `souffleur` CLI edit that file. The
// browser cannot read it, so the Rust server exposes it at /config (GET to
// read, POST with {"voice_id"?, "speed"?} to update). This module is the
// browser half of that sync: push on user action, poll to learn about
// tray-side changes. When both are installed, changing voice or speed in
// either one shows up in the other.
//
// Voice ids: the file stores the server routing id ("af_heart", or
// "kitten:<id>" for Kitten). The UIs use "<engineId>:<voiceId>"
// ("kokoro-server:af_heart", "kitten:<id>" — same string in that case).
// Web Speech and in-browser Kokoro voices have no server-side counterpart
// and are never pushed.
import { apiBase } from "./api.js";

const TIMEOUT_MS = 1500;

// chrome.storage.local, or null outside an extension context (the plain web app).
export function storageLocal() {
  try {
    if (typeof chrome !== "undefined" && chrome.storage && chrome.storage.local) {
      return chrome.storage.local;
    }
  } catch (_) { /* not an extension context */ }
  return null;
}

/** Server/config voice id → the <select> value the UIs use, or null for empty input. */
export function configVoiceToValue(voiceId) {
  if (typeof voiceId !== "string") return null;
  const v = voiceId.trim();
  if (!v) return null;
  if (v.startsWith("kitten:")) return v; // engineId "kitten" + ":" + id === the stored string
  return `kokoro-server:${v}`;
}

/** The <select> value → the server/config voice id, or null when not server-routable. */
export function valueToConfigVoice(value) {
  if (typeof value !== "string") return null;
  if (value.startsWith("kitten:")) return value;
  const prefix = "kokoro-server:";
  if (value.startsWith(prefix)) {
    const id = value.slice(prefix.length).trim();
    return id || null;
  }
  return null; // webspeech: / kokoro-browser: — browser-only engines, nothing to sync
}

async function request(path, init) {
  const ctrl = new AbortController();
  const timer = setTimeout(() => ctrl.abort(), TIMEOUT_MS);
  try {
    const resp = await fetch(apiBase() + path, { ...init, signal: ctrl.signal });
    if (!resp.ok) return null;
    return await resp.json().catch(() => null);
  } catch (_) {
    return null; // server unreachable or too slow — sync is best-effort
  } finally {
    clearTimeout(timer);
  }
}

/** → { speed: number|null, voiceId: string|null }, or null when the server is unreachable. */
export async function fetchRemoteConfig() {
  const j = await request("/config", { headers: { Accept: "application/json" } });
  if (!j || typeof j !== "object") return null;
  const speed = Number(j.speed);
  const voiceId = typeof j.voice_id === "string" && j.voice_id.trim() ? j.voice_id : null;
  return { speed: Number.isFinite(speed) ? speed : null, voiceId };
}

/** Push a user-initiated change. Fire-and-forget: resolves to true on success. */
export async function pushRemoteConfig({ speed, voiceValue } = {}) {
  const body = {};
  if (Number.isFinite(speed)) body.speed = speed;
  if (voiceValue !== undefined) {
    const voiceId = valueToConfigVoice(voiceValue);
    if (voiceId) body.voice_id = voiceId;
  }
  if (Object.keys(body).length === 0) return false;
  const j = await request("/config", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  return !!j;
}

// Persist the pill's prefs so extension contexts that cannot reach
// chrome.storage.local directly (the offscreen document) agree on the next session.
export async function persistPillSpeed(speed) {
  const store = storageLocal();
  if (store) { try { await store.set({ "pill.speed": speed }); } catch (_) { /* non-fatal */ } }
}
export async function persistPillVoice(value) {
  const store = storageLocal();
  if (store) { try { await store.set({ "pill.voice": value }); } catch (_) { /* non-fatal */ } }
}

/**
 * Poll /config and call `apply(cfg)` with every fetch that succeeds.
 * The caller decides what actually changed (it knows the current UI state),
 * which keeps this race-free without tracking last-applied values here.
 * Returns { stop } to end polling.
 */
export function startRemoteSync(apply, intervalMs = 2000) {
  let stopped = false;
  let inflight = false;
  const tick = async () => {
    if (stopped || inflight) return;
    inflight = true;
    try {
      const cfg = await fetchRemoteConfig();
      if (cfg) await apply(cfg);
    } catch (_) {
      // apply() must not take the poller down with it
    } finally {
      inflight = false;
    }
  };
  const id = setInterval(tick, intervalMs);
  tick();
  return { stop() { stopped = true; clearInterval(id); } };
}
