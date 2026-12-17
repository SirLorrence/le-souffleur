// tts/engines.js — engine registry + voice-picker helpers.
import { WebSpeechEngine } from "./webspeech.js";
import { KokoroServerEngine } from "./kokoro-server.js";
import { KittenServerEngine } from "./kitten-server.js";
import { ElevenLabsEngine } from "./elevenlabs.js";
import { fetchProviders } from "../api.js";

/** @returns {Promise<object[]>} engines in voice-picker order. */
export async function buildEngines() {
  const engines = [];

  let providers = [];
  try { providers = await fetchProviders(); } catch (_) { /* server down: Web Speech still works */ }

  const kokoro = providers.find((p) => p.id === "kokoro-server");
  if (kokoro && kokoro.available) engines.push(new KokoroServerEngine(kokoro.voices));

  const kitten = providers.find((p) => p.id === "kitten");
  if (kitten && kitten.available) engines.push(new KittenServerEngine(kitten.voices));

  if (WebSpeechEngine.isSupported()) engines.push(new WebSpeechEngine());

  // Web-only: extension side panel cannot import from a CDN (MV3 CSP).
  if ((location.protocol === "http:" || location.protocol === "https:") && navigator.gpu) {
    try {
      const { KokoroBrowserEngine } = await import("./kokoro-browser.js");
      engines.push(new KokoroBrowserEngine());
    } catch (err) {
      console.warn("kokoro-browser unavailable", err);
    }
  }

  const eleven = providers.find((p) => p.id === "elevenlabs");
  if (eleven && eleven.available) engines.push(new ElevenLabsEngine(eleven.voices));

  return engines;
}

/** [{engineId, label, voices:[{id,name,lang}]}] — only engines that have voices. */
export async function voiceOptions(engines) {
  const groups = [];
  for (const e of engines) {
    let vs = [];
    try { vs = await e.voices(); } catch (_) { /* skip */ }
    if (vs.length) groups.push({ engineId: e.id, label: e.label, voices: vs });
  }
  return groups;
}

/** "kokoro-server:af_heart" -> {engineId, voiceId} | null */
export function parseVoiceValue(value) {
  const idx = String(value).indexOf(":");
  if (idx < 0) return null;
  return { engineId: value.slice(0, idx), voiceId: value.slice(idx + 1) };
}