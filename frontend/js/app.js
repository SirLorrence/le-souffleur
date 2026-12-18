// app.js — shared reader wiring for the web app and the extension side panel.
import { Reader } from "./reader.js";
import { Player } from "./player.js";
import { Highlighter } from "./sync.js";
import { wireControls } from "./controls.js";
import { buildEngines, voiceOptions, parseVoiceValue } from "./tts/engines.js";

const $ = (id) => document.getElementById(id);
let active = null;

export async function startReader({ segments, outline }) {
  if (active) { try { active.player.stop(); } catch (_) {} }

  $("start").hidden = true;
  $("reader").hidden = false;

  const reader = new Reader($("content"), $("outline-nav"));
  reader.render(segments, outline);

  const engines = await buildEngines();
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

  const controls = wireControls({
    player,
    els: {
      playBtn: $("play-btn"), nextBtn: $("next-btn"), prevBtn: $("prev-btn"),
      stopBtn: $("stop-btn"), speedInput: $("speed-input"), speedLabel: $("speed-label"),
      voiceSelect: select,
    },
    onVoiceChange: (value) => {
      current = parseVoiceValue(value) || current;
      try { localStorage.setItem("souffleur.voice", value); } catch (_) {}
    },
  });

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