// offscreen.js — hidden player host for the pill (reason: AUDIO_PLAYBACK).
// One Player per tab. Content scripts talk to us via background.js relays
// (messages carry tabId; background fills it from sender.tab.id).

// Offscreen documents are hidden, so requestAnimationFrame may never fire —
// the audio engines drive their word clock with it, so back it with timers.
window.requestAnimationFrame = (cb) => setTimeout(() => cb(performance.now()), 50);
window.cancelAnimationFrame = (id) => clearTimeout(id);

// Same default backend the reader page uses (see reader.js).
window.SOUFFLEUR_BASE = "http://localhost:8000";
window.SOUFFLEUR_KOKORO_URL = chrome.runtime.getURL("lib/vendor/kokoro/kokoro.web.js");
window.SOUFFLEUR_ORT_URL = chrome.runtime.getURL("lib/vendor/ort/");

import { Player } from "./lib/player.js";
import { buildEngines, voiceOptions, parseVoiceValue } from "./lib/tts/engines.js";
import { splitWords } from "./lib/tts/timing.js";
import { fetchRemoteConfig, pushRemoteConfig, configVoiceToValue, valueToConfigVoice } from "./lib/remote-config.js";

const WORDS_PER_SECOND = 2.5;
// A session created this soon after a navigation started belongs to the new page;
// an in-flight dismiss stamped with that navigation must not delete it.
const DISMISS_GRACE_MS = 1000;

// tabId -> session {segments, segWordCounts, totalWords, speed, engineId, voiceId,
//                    byId, engines, groups, state, currentIndex, lastWord, player}
const sessions = new Map();

let enginesPromise = null;
function ensureEngines(force = false) {
  if (force || !enginesPromise) {
    enginesPromise = (async () => {
      const engines = await buildEngines();
      const byId = new Map(engines.map((e) => [e.id, e]));
      const groups = await voiceOptions(engines);
      return { engines, byId, groups };
    })().catch((err) => {
      enginesPromise = null;
      throw err;
    });
  }
  return enginesPromise;
}

// Rebuild the engine list and swap it into every live session. Called when
// the list may be stale: the offscreen document outlives the server, so an
// engine list built while the service was down would otherwise hide the
// server voices (and route playback) forever.
async function refreshEngines() {
  const fresh = await ensureEngines(true);
  for (const s of sessions.values()) {
    s.engines = fresh.engines;
    s.byId = fresh.byId;
    s.groups = fresh.groups;
  }
  return fresh;
}

function sendToTab(tabId, msg) {
  chrome.runtime.sendMessage({ target: "tab", tabId, ...msg }).catch(() => {});
}

// --- persistence (pill.speed / pill.voice shared with future sessions) -------
// Offscreen documents only get chrome.runtime — chrome.storage.local is NOT
// available inside one (direct access throws and, swallowed here, made every
// load return the defaults — that was the "speed resets to 1×" bug). Prefs
// therefore round-trip through the service worker: background.js handles
// pill:storage-get / pill:storage-set with an allowlist of keys.
const PREF_KEYS = ["pill.speed", "pill.voice"];

const clampSpeedVal = (v) => Math.round(Math.min(2, Math.max(0.5, v)) * 100) / 100;

// Speed/voice persisted in pill.speed / pill.voice, with ~/.config/souffleur/config.toml
// (via the server's /config) taking precedence: the tray widget and the CLI edit
// that file, so it is the shared source of truth when both are installed.
async function loadPersisted() {
  let speed = 1;
  let voice = null;
  try {
    const o = (await chrome.runtime.sendMessage({ target: "bg", type: "pill:storage-get", keys: PREF_KEYS })) || {};
    // Accept any finite rate in the slider range (the slider persists 0.1 steps,
    // e.g. 1.3, which is not a pill-step speed); clamp + round, don't reset.
    const s = Number(o["pill.speed"]);
    if (Number.isFinite(s)) speed = clampSpeedVal(s);
    if (typeof o["pill.voice"] === "string") voice = o["pill.voice"];
  } catch (_) {
    // SW asleep/unreachable — fall through to the remote config before giving up.
  }
  // Browser-only voices (Web Speech / in-browser Kokoro) can't round-trip
  // through the shared config — keep the local choice rather than overriding it.
  const localIsBrowserOnly = voice && valueToConfigVoice(voice) === null;
  const remote = await fetchRemoteConfig();
  if (remote) {
    if (remote.speed !== null) speed = clampSpeedVal(remote.speed);
    if (remote.voiceId && !localIsBrowserOnly) {
      const value = configVoiceToValue(remote.voiceId);
      if (value) voice = value;
    }
  }
  return { speed, voice };
}

async function savePref(key, value) {
  try {
    // Await the SW's ack (sent only after chrome.storage.local.set settles) so
    // a following loadPersisted is guaranteed to observe the write.
    await chrome.runtime.sendMessage({ target: "bg", type: "pill:storage-set", items: { [key]: value } });
  } catch (_) { /* runtime unavailable — non-fatal */ }
}

// --- remaining-time model ------------------------------------------------------

function totalSeconds(s) {
  return s.totalWords / (WORDS_PER_SECOND * s.speed);
}

function remainingSeconds(s) {
  if (s.state === "ended") return 0;
  if (s.state === "idle" || s.state === "error") return totalSeconds(s);
  let words = 0;
  for (let i = s.currentIndex + 1; i < s.segWordCounts.length; i++) words += s.segWordCounts[i];
  const cur = s.segWordCounts[s.currentIndex] || 0;
  const spoken = Math.min(cur, Math.max(0, s.lastWord + 1));
  words += cur - spoken;
  return words / (WORDS_PER_SECOND * s.speed);
}

async function broadcastState(tabId) {
  const s = sessions.get(tabId);
  let voices = [];
  if (s) {
    if (!s.groups.length) {
      try { await refreshEngines(); } catch (_) { /* keep empty list */ }
    }
    voices = s.groups;
  } else {
    try {
      let built = await ensureEngines();
      if (!built.groups.length) built = await refreshEngines();
      voices = built.groups;
    } catch (_) { voices = []; }
  }
  let msg;
  if (s) {
    msg = {
      type: "pill:state", state: s.state, speed: s.speed,
      engineId: s.engineId || "", voiceId: s.voiceId || "",
      remainingSec: remainingSeconds(s), totalSec: totalSeconds(s), voices,
      hasSession: true,
      buffering: s.buffering === true,
    };
  } else {
    const persisted = await loadPersisted();
    const parsed = persisted.voice ? parseVoiceValue(persisted.voice) : null;
    msg = {
      type: "pill:state", state: "idle", speed: persisted.speed,
      engineId: parsed ? parsed.engineId : "", voiceId: parsed ? parsed.voiceId : "",
      remainingSec: 0, totalSec: 0, voices,
      hasSession: false,
      buffering: false,
    };
  }
  sendToTab(tabId, msg);
}

function voiceExists(groups, engineId, voiceId) {
  const g = (groups || []).find((g) => g.engineId === engineId);
  return !!g && g.voices.some((v) => v.id === voiceId);
}

function sanitizeSegments(raw) {
  if (!Array.isArray(raw)) return [];
  return raw
    .filter((s) => s && typeof s.id === "string" && typeof s.text === "string")
    .map((s) => ({ id: s.id, text: s.text }));
}

// --- session lifecycle ---------------------------------------------------------

async function createSession(tabId, segments) {
  const { byId, engines, groups } = await ensureEngines();
  const old = sessions.get(tabId);
  if (old) { try { old.player.stop(); } catch (_) { /* already stopped */ } sessions.delete(tabId); }

  const persisted = await loadPersisted();
  const speed = persisted.speed;
  const segWordCounts = segments.map((s) => splitWords(s.text).length);
  const totalWords = segWordCounts.reduce((a, b) => a + b, 0);

  let engineId = null;
  let voiceId = null;
  const parsed = persisted.voice ? parseVoiceValue(persisted.voice) : null;
  if (parsed && byId.has(parsed.engineId) && voiceExists(groups, parsed.engineId, parsed.voiceId)) {
    engineId = parsed.engineId;
    voiceId = parsed.voiceId;
  } else {
    const g = groups.find((g) => g.voices.length);
    if (g) { engineId = g.engineId; voiceId = g.voices[0].id; }
  }

  const session = {
    segments, segWordCounts, totalWords, speed, byId, engines, groups,
    engineId, voiceId,
    state: "idle", currentIndex: 0, lastWord: -1, createdAt: Date.now(), buffering: false,
  };
  // Mirror the effective choice back into pill prefs so the reader page and the
  // next pill session agree (no-op values cost nothing).
  savePref("pill.speed", speed);
  if (engineId && voiceId) savePref("pill.voice", `${engineId}:${voiceId}`);

  const player = new Player(segments, {
    getEngine: () => (session.engineId && session.byId.get(session.engineId)) || session.engines[0] || null,
    getVoice: () => session.voiceId || "",
    onSentenceStart: (seg) => {
      session.currentIndex = player.index;
      session.lastWord = -1;
      sendToTab(tabId, { type: "souffleur:begin", segId: seg.id });
      enqueueTab(tabId, () => broadcastState(tabId));
    },
    onWord: (seg, i) => {
      session.lastWord = i;
      sendToTab(tabId, { type: "souffleur:word", segId: seg.id, index: i });
    },
    onEnded: () => {
      session.state = "ended";
      sendToTab(tabId, { type: "souffleur:stop" });
      enqueueTab(tabId, () => broadcastState(tabId));
    },
    onBuffering: (b) => {
      session.buffering = b;
      enqueueTab(tabId, () => broadcastState(tabId));
    },
  });
  player.setSpeed(speed);
  session.player = player;
  sessions.set(tabId, session);
  return session;
}

// An engine is usable when the session resolved one (mirrors Player.playFrom's own fallback).
function usableEngine(s) {
  return (s.engineId && s.byId.get(s.engineId)) || s.engines[0] || null;
}

// Start playback from `fromIndex`. When no engine is usable, enter an explicit
// "error" state (broadcast to the pill) instead of "playing" — otherwise the pill
// would show a pause icon over dead audio with no way to tell.
async function beginPlayback(tabId, s, fromIndex) {
  if (!usableEngine(s)) {
    // The service may have come up after this session was created with an
    // empty engine list — re-probe once before declaring an error.
    try { await refreshEngines(); } catch (_) { /* still down */ }
  }
  if (!usableEngine(s)) {
    s.state = "error";
    broadcastState(tabId);
    return false;
  }
  s.currentIndex = fromIndex;
  s.lastWord = -1;
  s.player.playFrom(fromIndex);
  s.state = "playing";
  broadcastState(tabId);
  return true;
}

async function handlePrepare(tabId, msg) {
  const segments = sanitizeSegments(msg.segments);
  if (!segments.length) { await broadcastState(tabId); return; }
  let session;
  try {
    session = await createSession(tabId, segments);
  } catch (err) {
    // Report the failure so the pill can render it and drop its optimistic
    // prepared flag — the next click retries prepare instead of toggling a
    // session that never got created.
    console.warn("souffleur offscreen: prepare failed", err);
    const persistedSpeed = await loadPersisted().then((p) => p.speed);
    sendToTab(tabId, {
      type: "pill:state", state: "error", speed: persistedSpeed,
      engineId: "", voiceId: "", remainingSec: 0, totalSec: 0, voices: [],
      hasSession: false,
    });
    return;
  }
  // play:true folds playback into prepare (single round trip).
  if (msg.play === true) { await beginPlayback(tabId, session, 0); return; }
  await broadcastState(tabId);
}

// Self-sufficient seek: carries the full segment list, so it works with no
// session yet (hover-to-read before first play) and as a pure seek otherwise.
async function handlePlayFrom(tabId, msg) {
  const startId = typeof msg.segId === "string" ? msg.segId : null;
  let session = sessions.get(tabId);
  if (!session) {
    const segments = sanitizeSegments(msg.segments);
    if (!segments.length) return;
    try {
      session = await createSession(tabId, segments);
    } catch (err) {
      console.warn("souffleur offscreen: play-from prepare failed", err);
      const persistedSpeed = await loadPersisted().then((p) => p.speed);
      sendToTab(tabId, {
        type: "pill:state", state: "error", speed: persistedSpeed,
        engineId: "", voiceId: "", remainingSec: 0, totalSec: 0, voices: [],
        hasSession: false,
      });
      return;
    }
  }
  const idx = startId ? session.segments.findIndex((s) => s.id === startId) : 0;
  const target = idx >= 0 ? idx : 0;
  await beginPlayback(tabId, session, target);
}

async function handleToggle(tabId) {
  const s = sessions.get(tabId);
  if (!s) { broadcastState(tabId); return; }
  if (!usableEngine(s)) {
    // The service may have come up after this session was created — re-probe.
    try { await refreshEngines(); } catch (_) { /* still down */ }
  }
  if (!usableEngine(s)) {
    // No engine: broadcast the error state rather than enter "playing".
    s.state = "error";
    broadcastState(tabId);
    return;
  }
  const p = s.player;
  if (s.state === "playing") { p.pause(); s.state = "paused"; broadcastState(tabId); return; }
  if (s.state === "paused") { p.play(); s.state = "playing"; broadcastState(tabId); return; }
  await beginPlayback(tabId, s, s.state === "ended" ? 0 : (s.currentIndex || 0));
}

async function handleSetSpeed(tabId, msg) {
  let v = Number(msg.speed);
  if (!Number.isFinite(v)) return;
  // slider range (e.g. a slider-persisted 1.3); don't snap to pill steps.
  v = Math.round(Math.min(2, Math.max(0.5, v)) * 100) / 100;
  await savePref("pill.speed", v);
  pushRemoteConfig({ speed: v }); // tray + CLI
  const s = sessions.get(tabId);
  if (s) {
    s.speed = v;
    s.player.setSpeed(v);
  }
  await broadcastState(tabId);
}

async function handleSetVoice(tabId, msg) {
  const engineId = typeof msg.engineId === "string" ? msg.engineId : "";
  const voiceId = typeof msg.voiceId === "string" ? msg.voiceId : "";
  if (!engineId || !voiceId) return;
  let groups;
  try {
    groups = (await refreshEngines()).groups;
  } catch (_) {
    try { groups = (await ensureEngines()).groups; } catch (_) { return; }
  }
  if (!voiceExists(groups, engineId, voiceId)) {
    console.warn("souffleur offscreen: voice not in list", engineId, voiceId);
    return;
  }
  await savePref("pill.voice", engineId + ":" + voiceId);
  pushRemoteConfig({ voiceValue: engineId + ":" + voiceId }); // tray + CLI
  const s = sessions.get(tabId);
  if (s) { s.engineId = engineId; s.voiceId = voiceId; }
  await broadcastState(tabId);
}

// A dismiss stamped with navTime (the moment a navigation started) must not
// delete a session created for the NEW page: if prepare beat the in-flight
// dismiss, the fresh session's createdAt lands just after navTime.
function handleDismiss(tabId, msg) {
  const s = sessions.get(tabId);
  if (s) {
    const navTime = Number(msg && msg.navTime);
    if (Number.isFinite(navTime) && typeof s.createdAt === "number"
        && s.createdAt >= navTime && s.createdAt - navTime <= DISMISS_GRACE_MS) {
      return; // fresh session from the new page — spare it
    }
    try { s.player.stop(); } catch (_) { /* already stopped */ }
    sessions.delete(tabId);
  }
  sendToTab(tabId, { type: "souffleur:stop" });
}

// --- message entry point --------------------------------------------------------

// Serialize per tab — async handlers would otherwise race (e.g. pill:toggle
// before pill:prepare created the session). The 1 Hz countdown and player
// callbacks share this queue so their broadcasts can never interleave with a
// message handler and land out of order.
const tabQueues = new Map();

function enqueueTab(tabId, run) {
  const prev = tabQueues.get(tabId) || Promise.resolve();
  const next = prev.then(run, run).catch((err) => console.warn("souffleur offscreen:", err));
  tabQueues.set(tabId, next);
  next.finally(() => { if (tabQueues.get(tabId) === next) tabQueues.delete(tabId); });
}

chrome.runtime.onMessage.addListener((msg) => {
  if (!msg || msg.target !== "offscreen" || typeof msg.type !== "string") return false;
  const tabId = msg.tabId;
  if (typeof tabId !== "number") return false;
  const run = async () => {
    switch (msg.type) {
      case "pill:prepare": return handlePrepare(tabId, msg);
      case "pill:play-from": return handlePlayFrom(tabId, msg);
      case "pill:toggle": return handleToggle(tabId);
      case "pill:set-speed": return handleSetSpeed(tabId, msg);
      case "pill:set-voice": return handleSetVoice(tabId, msg);
      case "pill:dismiss": return handleDismiss(tabId, msg);
      case "pill:request-state":
        return refreshEngines().catch(() => {}).then(() => broadcastState(tabId));
      default: return undefined;
    }
  };
  enqueueTab(tabId, run);
  return false;
});

// Tray/CLI → in-flight sessions: poll the shared config; apply speed to the
// live player and voice from the next sentence. Only while sessions exist.
async function applyRemoteToSessions() {
  if (sessions.size === 0) return;
  const remote = await fetchRemoteConfig();
  if (!remote) return;
  let wroteSpeed = null;
  let wroteVoice = null;
  for (const [tabId, s] of sessions) {
    let changed = false;
    if (remote.speed !== null) {
      const v = clampSpeedVal(remote.speed);
      if (Math.abs(v - s.speed) > 0.001) { s.speed = v; s.player.setSpeed(v); changed = true; wroteSpeed = v; }
    }
    if (remote.voiceId) {
      // Skip sessions pinned to a browser-only engine — the tray can't express it.
      const localOnly = s.engineId && valueToConfigVoice(`${s.engineId}:${s.voiceId}`) === null;
      const value = localOnly ? null : configVoiceToValue(remote.voiceId);
      const parsed = value ? parseVoiceValue(value) : null;
      if (parsed && (parsed.engineId !== s.engineId || parsed.voiceId !== s.voiceId)
          && voiceExists(s.groups, parsed.engineId, parsed.voiceId)) {
        s.engineId = parsed.engineId;
        s.voiceId = parsed.voiceId;
        changed = true;
        wroteVoice = value;
      }
    }
    if (changed) enqueueTab(tabId, () => broadcastState(tabId));
  }
  if (wroteSpeed !== null) savePref("pill.speed", wroteSpeed);
  if (wroteVoice) savePref("pill.voice", wroteVoice);
}
setInterval(() => { applyRemoteToSessions().catch(() => {}); }, 2000);

// 1 Hz countdown for tabs with an active player — queued like message-handler
// broadcasts so a tick can't deliver a stale s.speed after a set-speed.
setInterval(() => {
  for (const [tabId, s] of sessions) {
    if (s.state === "playing") enqueueTab(tabId, () => broadcastState(tabId));
  }
}, 1000);
