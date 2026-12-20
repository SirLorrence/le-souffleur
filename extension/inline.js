// inline.js — side-panel controller for inline mode (the page is the view).
import { Player } from "./lib/player.js";
import { wireControls, clampSpeed } from "./lib/controls.js";
import { buildEngines, voiceOptions, parseVoiceValue } from "./lib/tts/engines.js";
import { fillVoiceSelect, readSavedVoice } from "./lib/app.js";
import { startRemoteSync, pushRemoteConfig, persistPillSpeed, persistPillVoice, configVoiceToValue, valueToConfigVoice } from "./lib/remote-config.js";

let remoteSync = null;

export async function startInlineSession({ tabId, segments, highlightDefault = true }) {
  const $ = (id) => document.getElementById(id);
  const send = (msg) => chrome.tabs.sendMessage(tabId, msg).catch(() => {});

  const engines = await buildEngines();
  const byId = new Map(engines.map((e) => [e.id, e]));
  const groups = await voiceOptions(engines);

  const select = $("voice-select");
  fillVoiceSelect(select, groups, readSavedVoice());
  let current = parseVoiceValue(select.value) || { engineId: engines[0] ? engines[0].id : "", voiceId: "" };

  const player = new Player(segments, {
    getEngine: () => byId.get(current.engineId) || engines[0],
    getVoice: () => current.voiceId,
    onBuffering: (on) => { if (on) $("section-label").textContent = "buffering…"; },
    onSentenceStart: (seg) => { send({ type: "souffleur:begin", segId: seg.id }); },
    onWord: (seg, i) => { send({ type: "souffleur:word", segId: seg.id, index: i }); },
    onProgress: () => {},
    onEnded: () => { send({ type: "souffleur:stop" }); $("section-label").textContent = "done"; },
  });

  const els = {
    playBtn: $("play-btn"), nextBtn: $("next-btn"), prevBtn: $("prev-btn"),
    stopBtn: $("stop-btn"), speedInput: $("speed-input"), speedLabel: $("speed-label"),
    voiceSelect: select,
  };

  // Tray/CLI → extension sync, same as the reader panel (see app.js).
  const applyRemoteConfig = (cfg) => {
    if (cfg.speed !== null && document.activeElement !== els.speedInput) {
      const v = clampSpeed(cfg.speed);
      controls.applySpeed(v);
      persistPillSpeed(v);
    }
    if (cfg.voiceId) {
      let value = configVoiceToValue(cfg.voiceId);
      // A browser-only selection (Web Speech / in-browser Kokoro) can't be
      // represented in the shared config — leave it alone rather than yank it.
      if (select.value && valueToConfigVoice(select.value) === null) value = null;
      if (value && document.activeElement !== select
          && [...select.options].some((o) => o.value === value)) {
        select.value = value;
        current = parseVoiceValue(value) || current;
        try { localStorage.setItem("souffleur.voice", value); } catch (_) {}
        persistPillVoice(value);
      }
    }
  };

  const controls = wireControls({
    player,
    els,
    onVoiceChange: (value) => {
      current = parseVoiceValue(value) || current;
      try { localStorage.setItem("souffleur.voice", value); } catch (_) {}
      persistPillVoice(value);
      pushRemoteConfig({ voiceValue: value });
    },
  });
  if (remoteSync) { remoteSync.stop(); remoteSync = null; }
  remoteSync = startRemoteSync(applyRemoteConfig, 2000);

  const hlToggle = $("inline-hl-toggle");
  hlToggle.checked = highlightDefault;
  hlToggle.onchange = () => send({ type: "souffleur:setHighlight", enabled: hlToggle.checked });
  send({ type: "souffleur:setHighlight", enabled: highlightDefault });

  return { player, controls };
}