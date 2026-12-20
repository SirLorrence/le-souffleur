// tts/engines.js — engine registry + voice-picker helpers.
import { WebSpeechEngine } from "./webspeech.js";
import { KokoroServerEngine } from "./kokoro-server.js";
import { KittenServerEngine } from "./kitten-server.js";
import { fetchProviders } from "../api.js";

/** @returns {Promise<object[]>} engines in voice-picker order. */
export async function buildEngines() {
  const engines = [];

  // fetchProviders self-heals: on network failure it asks the native
  // messaging host (when present) to start the server, then retries once.
  let providers = null;
  try { providers = await fetchProviders(); } catch (_) { providers = null; }
  const serverUp = !!providers;

  const kokoro = providers?.find((p) => p.id === "kokoro-server");
  if (kokoro && kokoro.available) engines.push(new KokoroServerEngine(kokoro.voices));

  const kitten = providers?.find((p) => p.id === "kitten");
  if (kitten && kitten.available) engines.push(new KittenServerEngine(kitten.voices));

  if (WebSpeechEngine.isSupported()) engines.push(new WebSpeechEngine());

  // No server (and none could be started): fall back to in-page Kokoro and
  // in-page Kitten. The extension reader page and offscreen document load
  // them from vendored files; the web app uses its import map + CDN (kokoro)
  // or vendored files (Kitten). Kitten runs in the wasm ort build too, so it
  // does not require WebGPU.
  if (!serverUp && typeof navigator !== "undefined") {
    if (navigator.gpu) {
      try {
        const { KokoroBrowserEngine } = await import("./kokoro-browser.js");
        engines.push(new KokoroBrowserEngine());
      } catch (err) {
        console.warn("kokoro-browser unavailable", err);
      }
    }
    try {
      const { KittenBrowserEngine } = await import("./kitten-browser.js");
      engines.push(new KittenBrowserEngine());
    } catch (err) {
      console.warn("kitten-browser unavailable", err);
    }
  }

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