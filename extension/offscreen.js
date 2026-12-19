// offscreen.js — hidden player host for the pill (reason: AUDIO_PLAYBACK).
// One Player per tab. Content scripts talk to us via background.js relays
// (messages carry tabId; background fills it from sender.tab.id).

// Offscreen documents are hidden, so requestAnimationFrame may never fire —
// the audio engines drive their word clock with it, so back it with timers.
window.requestAnimationFrame = (cb) => setTimeout(() => cb(performance.now()), 50);
window.cancelAnimationFrame = (id) => clearTimeout(id);

// Same default backend the side panel uses (see sidepanel.js).
window.SOUFFLEUR_BASE = "http://localhost:8000";

import { Player } from "./lib/player.js";
import { buildEngines, voiceOptions, parseVoiceValue } from "./lib/tts/engines.js";
import { splitWords } from "./lib/tts/timing.js";

const SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 1.75, 2, 2.5, 3, 4, 4.5];
const WORDS_PER_SECOND = 2.5;

// tabId -> session {segments, segWordCounts, totalWords, speed, engineId, voiceId,
//                    byId, engines, groups, state, currentIndex, lastWord, player}
const sessions = new Map();

let enginesPromise = null;
function ensureEngines() {
  if (!enginesPromise) {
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

function sendToTab(tabId, msg) {
  chrome.runtime.sendMessage({ target: "tab", tabId, ...msg }).catch(() => {});
}

// --- persistence (pill.speed / pill.voice shared with future sessions) -------

async function loadPersisted() {
  try {
    const o = await chrome.storage.local.get(["pill.speed", "pill.voice"]);
    let speed = Number(o["pill.speed"]);
    if (!SPEEDS.includes(speed)) speed = 1;
    const voice = typeof o["pill.voice"] === "string" ? o["pill.voice"] : null;
    return { speed, voice };
  } catch (_) {
    return { speed: 1, voice: null };
  }
}

function persist(key, value) {
  try {
    chrome.storage.local.set({ [key]: value }).catch(() => {});
  } catch (_) { /* storage unavailable — non-fatal */ }
}

// --- remaining-time model ------------------------------------------------------

function totalSeconds(s) {
  return s.totalWords / (WORDS_PER_SECOND * s.speed);
}

function remainingSeconds(s) {
  if (s.state === "ended") return 0;
  if (s.state === "idle") return totalSeconds(s);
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
    voices = s.groups;
  } else {
    try { voices = (await ensureEngines()).groups; } catch (_) { voices = []; }
  }
  let msg;
  if (s) {
    msg = {
      type: "pill:state", state: s.state, speed: s.speed,
      engineId: s.engineId || "", voiceId: s.voiceId || "",
      remainingSec: remainingSeconds(s), totalSec: totalSeconds(s), voices,
    };
  } else {
    const persisted = await loadPersisted();
    const parsed = persisted.voice ? parseVoiceValue(persisted.voice) : null;
    msg = {
      type: "pill:state", state: "idle", speed: persisted.speed,
      engineId: parsed ? parsed.engineId : "", voiceId: parsed ? parsed.voiceId : "",
      remainingSec: 0, totalSec: 0, voices,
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
    state: "idle", currentIndex: 0, lastWord: -1,
  };

  const player = new Player(segments, {
    getEngine: () => (session.engineId && session.byId.get(session.engineId)) || session.engines[0] || null,
    getVoice: () => session.voiceId || "",
    onSentenceStart: (seg) => {
      session.currentIndex = player.index;
      session.lastWord = -1;
      sendToTab(tabId, { type: "souffleur:begin", segId: seg.id });
      broadcastState(tabId);
    },
    onWord: (seg, i) => {
      session.lastWord = i;
      sendToTab(tabId, { type: "souffleur:word", segId: seg.id, index: i });
    },
    onEnded: () => {
      session.state = "ended";
      sendToTab(tabId, { type: "souffleur:stop" });
      broadcastState(tabId);
    },
  });
  player.setSpeed(speed);
  session.player = player;
  sessions.set(tabId, session);
  return session;
}

async function handlePrepare(tabId, msg) {
  const segments = sanitizeSegments(msg.segments);
  if (!segments.length) { await broadcastState(tabId); return; }
  await createSession(tabId, segments);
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
    session = await createSession(tabId, segments);
  }
  const idx = startId ? session.segments.findIndex((s) => s.id === startId) : 0;
  const target = idx >= 0 ? idx : 0;
  session.currentIndex = target;
  session.lastWord = -1;
  session.player.playFrom(target);
  session.state = "playing";
  broadcastState(tabId);
}

function handleToggle(tabId) {
  const s = sessions.get(tabId);
  if (!s) { broadcastState(tabId); return; }
  const p = s.player;
  if (s.state === "playing") { p.pause(); s.state = "paused"; }
  else if (s.state === "paused") { p.play(); s.state = "playing"; }
  else if (s.state === "ended") { s.currentIndex = 0; s.lastWord = -1; p.playFrom(0); s.state = "playing"; }
  else { p.play(); s.state = "playing"; }
  broadcastState(tabId);
}

async function handleSetSpeed(tabId, msg) {
  let v = Number(msg.speed);
  if (!Number.isFinite(v)) return;
  if (!SPEEDS.includes(v)) {
    v = SPEEDS.reduce((a, b) => (Math.abs(b - v) < Math.abs(a - v) ? b : a));
  }
  persist("pill.speed", v);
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
    groups = (await ensureEngines()).groups;
  } catch (_) {
    return;
  }
  if (!voiceExists(groups, engineId, voiceId)) return;
  persist("pill.voice", engineId + ":" + voiceId);
  const s = sessions.get(tabId);
  if (s) { s.engineId = engineId; s.voiceId = voiceId; }
  await broadcastState(tabId);
}

function handleDismiss(tabId) {
  const s = sessions.get(tabId);
  if (s) {
    try { s.player.stop(); } catch (_) { /* already stopped */ }
    sessions.delete(tabId);
  }
  sendToTab(tabId, { type: "souffleur:stop" });
}

// --- message entry point --------------------------------------------------------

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
      case "pill:dismiss": return handleDismiss(tabId);
      case "pill:request-state": return broadcastState(tabId);
      default: return undefined;
    }
  };
  run().catch((err) => console.warn("souffleur offscreen:", err));
  return false;
});

// 1 Hz countdown for tabs with an active player.
setInterval(() => {
  for (const [tabId, s] of sessions) {
    if (s.state === "playing") broadcastState(tabId).catch(() => {});
  }
}, 1000);
