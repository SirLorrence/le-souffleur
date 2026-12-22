// app.js — shared reader wiring for the web app and the extension reader page.
import { Reader } from "./reader.js";
import { Player } from "./player.js";
import { Highlighter } from "./sync.js";
import { wireControls, clampSpeed } from "./controls.js";
import { buildEngines, voiceOptions, parseVoiceValue } from "./tts/engines.js";
import { startRemoteSync, pushRemoteConfig, persistPillSpeed, persistPillVoice, configVoiceToValue, valueToConfigVoice } from "./remote-config.js";
import { initWasm } from "./wasm.js";

const $ = (id) => document.getElementById(id);
let active = null;
let remoteSync = null;

export async function startReader({ segments, outline }) {
  if (active) { try { active.player.stop(); } catch (_) {} }
  if (remoteSync) { remoteSync.stop(); remoteSync = null; }
  await initWasm(); // shared timing/loudness helpers; also used by engines

  $("start").hidden = true;
  $("reader").hidden = false;

  const reader = new Reader($("content"), $("outline-nav"));
  reader.render(segments, outline);

  const engines = await buildEngines();
  for (const e of engines) { if ("onStatus" in e) e.onStatus = (msg) => { $("section-label").textContent = msg || ""; }; }
  const byId = new Map(engines.map((e) => [e.id, e]));
  const groups = await voiceOptions(engines);

  const select = $("voice-select");
  fillVoiceSelect(select, groups, readSavedVoice());
  let current = parseVoiceValue(select.value) || { engineId: engines[0] ? engines[0].id : "", voiceId: "" };

  const highlighter = new Highlighter(reader);

  const player = new Player(segments, {
    getEngine: () => byId.get(current.engineId) || engines[0],
    getVoice: () => current.voiceId,
    onBuffering: (on) => { if (on) $("section-label").textContent = "buffering…"; },
    onSentenceStart: (seg) => {
      highlighter.beginSentence(seg.id);
      reader.highlightOutline(seg.sectionIndex);
      $("section-label").textContent = sectionTitleFor(outline, seg.sectionIndex);
    },
    onWord: (_seg, i) => highlighter.setWord(i),
    onProgress: (frac) => { $("scrubber-fill").style.width = `${Math.min(100, frac * 100)}%`; },
    onEnded: () => { $("section-label").textContent = "done"; },
  });

  const els = {
    playBtn: $("play-btn"), nextBtn: $("next-btn"), prevBtn: $("prev-btn"),
    stopBtn: $("stop-btn"), speedInput: $("speed-input"), speedLabel: $("speed-label"),
    voiceSelect: select,
  };

  // Tray/CLI → browser sync. The tray writes ~/.config/souffleur/config.toml;
  // the server re-exposes it at /config. Applied only when it differs from
  // what the user already has locally, and never while the user is holding
  // a control (no yanking the slider mid-drag).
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
  remoteSync = startRemoteSync(applyRemoteConfig, 2000);

  reader.onWordClick((segmentId) => {
    player.playFrom(segments.findIndex((s) => s.id === segmentId));
    controls.setPlayIcon();
  });

  const openDrawer = () => { $("drawer").hidden = false; $("drawer-scrim").hidden = false; };
  const closeDrawer = () => { $("drawer").hidden = true; $("drawer-scrim").hidden = true; };
  reader.onSectionJump((sectionIndex) => {
    const id = reader.firstSegmentOfSection(segments, sectionIndex);
    reader.scrollToSection(sectionIndex);
    closeDrawer();
    player.playFrom(segments.findIndex((s) => s.id === id));
    controls.setPlayIcon();
  });
  $("outline-btn").addEventListener("click", () => { if ($("drawer").hidden) openDrawer(); else closeDrawer(); });
  $("drawer-scrim").addEventListener("click", closeDrawer);

  active = { player, reader, highlighter, controls };
  return active;
}

function sectionTitleFor(outline, sectionIndex) {
  const o = outline.find((o) => o.sectionIndex === sectionIndex);
  return o ? o.title : "";
}

export function readSavedVoice() {
  try { return localStorage.getItem("souffleur.voice"); } catch (_) { return null; }
}

export function fillVoiceSelect(select, groups, saved) {
  select.innerHTML = "";
  for (const g of groups) {
    const optgroup = document.createElement("optgroup");
    optgroup.label = g.label;
    for (const v of g.voices) {
      const opt = document.createElement("option");
      opt.value = `${g.engineId}:${v.id}`;
      opt.textContent = v.name;
      optgroup.appendChild(opt);
    }
    select.appendChild(optgroup);
  }
  if (saved && [...select.options].some((o) => o.value === saved)) select.value = saved;
}