// content.js — le souffleur inline mode: read the live page, paint highlights over it.
// Classic script (no imports), injected on demand by the service worker. Idempotent.
// Never mutates the page DOM except one <style> element with the ::highlight rules.
(() => {
  if (globalThis.__souffleurContent) return; // injected twice = no-op
  globalThis.__souffleurContent = true;

  const BLOCK_SELECTOR =
    "p, li, h1, h2, h3, h4, h5, h6, blockquote, dd, dt, figcaption, pre, td";
  const SKIP_SELECTOR =
    "nav, aside, footer, script, style, noscript, template, [aria-hidden='true'], [hidden]";

  let blocks = [];   // [{id, text, nodes:[{node, start, end}], el}]
  let segs = [];     // [{id, block, start, end, text}]
  let byId = new Map();
  let elToBlock = new WeakMap();      // element -> block (for hover/click affordances)
  let firstSegByBlock = new Map();    // block -> first segment id
  let enabled = true;
  let lastSegId = null;
  let lastWord = -1;
  let sentenceHl = null;
  let wordHl = null;

  // --- pure helpers ---------------------------------------------------------

  function wordStarts(text) {
    const starts = [];
    const re = /\S+/g;
    let m;
    while ((m = re.exec(text)) !== null) starts.push(m.index);
    return starts;
  }

  function blockText(el) {
    const nodes = [];
    const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    let text = "";
    let n;
    while ((n = walker.nextNode())) {
      const s = text.length;
      text += n.data;
      nodes.push({ node: n, start: s, end: text.length });
    }
    return { text, nodes };
  }

  function buildMap() {
    blocks = [];
    segs = [];
    byId = new Map();
    elToBlock = new WeakMap();
    firstSegByBlock = new Map();
    let segN = 0;
    const sent = new Intl.Segmenter(undefined, { granularity: "sentence" });

    for (const el of document.querySelectorAll(BLOCK_SELECTOR)) {
      if (el.closest(SKIP_SELECTOR)) continue;
      if (el.querySelector(BLOCK_SELECTOR)) continue;   // nested blocks: children get picked
      if (el.getClientRects().length === 0) continue;    // invisible
      const { text, nodes } = blockText(el);
      if (text.trim().length < 2) continue;
      const block = { id: "b" + blocks.length, text, nodes, el };
      blocks.push(block);
      elToBlock.set(el, block);
      for (const s of sent.segment(text)) {
        let a = s.index;
        let b = s.index + s.segment.length;
        while (a < b && /\s/.test(text[a])) a++;
        while (b > a && /\s/.test(text[b - 1])) b--;
        if (b - a < 2) continue;
        const seg = { id: "s" + segN++, block, start: a, end: b, text: text.slice(a, b) };
        segs.push(seg);
        byId.set(seg.id, seg);
        if (!firstSegByBlock.has(block)) firstSegByBlock.set(block, seg.id);
      }
    }
    return segs.map((s) => ({ id: s.id, text: s.text }));
  }

  // --- ranges ----------------------------------------------------------------

  function nodeAt(block, off) {
    for (const n of block.nodes) if (off >= n.start && off < n.end) return n;
    return block.nodes[block.nodes.length - 1];
  }

  function rangeFor(block, start, end) {
    const a = nodeAt(block, start);
    const b = nodeAt(block, Math.max(start, end - 1));
    const r = document.createRange();
    r.setStart(a.node, Math.min(start - a.start, a.node.data.length));
    r.setEnd(b.node, Math.min(end - b.start, b.node.data.length));
    return r;
  }

  function ensureRegistry() {
    if (sentenceHl) return;
    if (!("highlights" in CSS)) return; // no Custom Highlight API → no paint; reading still works
    sentenceHl = new Highlight();
    wordHl = new Highlight();
    CSS.highlights.set("souffleur-sentence", sentenceHl);
    CSS.highlights.set("souffleur-word", wordHl);
    const style = document.createElement("style");
    style.id = "souffleur-inline-style";
    style.textContent =
      "::highlight(souffleur-sentence){background-color:rgba(255,213,74,.25)}" +
      "::highlight(souffleur-word){background-color:#ffd54a;color:#111}";
    document.documentElement.appendChild(style);
  }

  function paint() {
    ensureRegistry(); // no-op once registered; covers every entry path
    if (!sentenceHl) return;
    sentenceHl.clear();
    wordHl.clear();
    const seg = lastSegId ? byId.get(lastSegId) : null;
    if (!seg) return;
    if (enabled) sentenceHl.add(rangeFor(seg.block, seg.start, seg.end));
    if (lastWord >= 0) {
      const starts = wordStarts(seg.text);
      if (lastWord < starts.length) {
        const ws = starts[lastWord];
        let we = lastWord + 1 < starts.length ? starts[lastWord + 1] : seg.text.length;
        while (we > ws && /\s/.test(seg.text[we - 1])) we--;
        if (enabled) wordHl.add(rangeFor(seg.block, seg.start + ws, seg.start + we));
      }
    }
  }

  function scrollToSeg(seg) {
    const rect = rangeFor(seg.block, seg.start, seg.end).getBoundingClientRect();
    if (rect.top < 0 || rect.bottom > innerHeight) {
      const el = seg.block.nodes[0] && seg.block.nodes[0].node.parentElement;
      if (el) el.scrollIntoView({ block: "center", behavior: "smooth" });
    }
  }

  // Ranges overlap iff neither ends before (or at) the other's start.
  // compareBoundaryPoints(END_TO_START, other) returns >= 0 when `other` ends
  // at or before this range begins — verified against MDN semantics: the
  // named (source) boundary of `other` is compared against this range's other
  // boundary. The old `> 0 &&` version asked for both ranges to end before
  // the other began, which is impossible, so no selection ever matched.
  function overlaps(a, b) {
    return a.compareBoundaryPoints(Range.END_TO_START, b) < 0 &&
           b.compareBoundaryPoints(Range.END_TO_START, a) < 0;
  }

  function selectionSpan() {
    const sel = window.getSelection();
    if (!sel || sel.rangeCount === 0 || sel.isCollapsed) return null;
    const range = sel.getRangeAt(0);
    let first = null;
    let last = null;
    for (const s of segs) {
      if (overlaps(rangeFor(s.block, s.start, s.end), range)) {
        if (!first) first = s;
        last = s;
      }
    }
    return first ? { startId: first.id, endId: last.id } : null;
  }

  // --- pill (inline reading controller) --------------------------------------

  const PILL_HOST_ID = "souffleur-pill-host";
  const HOVER_HOST_ID = "souffleur-readfrom-host";
  const PILL_SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 1.75, 2];

  // Next playback rate strictly above `cur`, wrapping to the first step at the
  // top. Comparison-based, not an index lookup: the reader page can persist off-step
  // rates (e.g. 1.3) which indexOf would miss and snap back onto the step grid.
  function nextSpeedStep(cur) {
    let c = Number(cur);
    if (!Number.isFinite(c)) c = 1;
    for (const s of PILL_SPEEDS) if (s > c) return s;
    return PILL_SPEEDS[0];
  }

  const SVG_PAGE = '<svg viewBox="0 0 24 24" width="20" height="20" fill="none" aria-hidden="true"><path d="M6 3h8l4 4v14a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1z" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/><path d="M14 3v4h4" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/><path d="M8.5 12h7M8.5 15.5h7M8.5 8.5h3.5" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>';
  const SVG_PLAY = '<svg viewBox="0 0 24 24" width="20" height="20" fill="currentColor" aria-hidden="true"><path d="M8 5v14l11-7z"/></svg>';
  const SVG_PAUSE = '<svg viewBox="0 0 24 24" width="20" height="20" fill="currentColor" aria-hidden="true"><path d="M7 5h3.6v14H7zM13.4 5H17v14h-3.6z"/></svg>';
  const SVG_SPEAKER = '<svg viewBox="0 0 24 24" width="20" height="20" fill="none" aria-hidden="true"><path d="M4 9.5v5h3.5L12 18.6V5.4L7.5 9.5H4z" fill="currentColor"/><path d="M15.3 9.2a4 4 0 0 1 0 5.6M17.8 6.7a7.4 7.4 0 0 1 0 10.6" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>';
  const SVG_SPINNER = '<svg viewBox="0 0 24 24" width="20" height="20" fill="none" aria-hidden="true"><path d="M12 4a8 8 0 0 1 8 8" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"/></svg>';

  let pill = null; // { host, timeEl, playBtn, speedBtn, voiceBtn, popup, closeBtn }
  let pillShown = false;
  let pillPrepared = false;
  let pillPrepareTimer = 0; // fallback: if no pill:state arrives after prepare, allow retry
  let pillState = { state: "idle", speed: 1, engineId: "", voiceId: "", remainingSec: 0, totalSec: 0, voices: [], buffering: false };
  let pillFlashTimer = 0;
  let hoverHost = null;
  let hoverSegId = null;
  let hoverHideTimer = 0;

  const sendPill = (msg) => { chrome.runtime.sendMessage(msg).catch(() => {}); };
  const sendOffscreen = (msg) => sendPill({ target: "offscreen", ...msg });
  const fmtClock = (sec) => {
    const s = Math.max(0, Math.ceil(Number(sec) || 0));
    return Math.floor(s / 60) + ":" + String(s % 60).padStart(2, "0");
  };
  const fmtSpeed = (v) => String(v) + "×";

  function pillCss() {
    return "" +
      ".pill{position:fixed;right:14px;top:32%;z-index:2147483647;display:flex;flex-direction:column;" +
        "align-items:center;gap:10px;padding:12px 6px 10px;width:54px;border-radius:999px;" +
        "background:rgba(24,24,28,.92);backdrop-filter:blur(6px);-webkit-backdrop-filter:blur(6px);" +
        "box-shadow:0 4px 18px rgba(0,0,0,.45),inset 0 0 0 1px rgba(255,255,255,.08);" +
        "font-family:system-ui,-apple-system,sans-serif;color:#fff;box-sizing:border-box;user-select:none}" +
      ".pill button{cursor:pointer;border:0;background:transparent;color:inherit;font-family:inherit}" +
      ".close{position:absolute;top:2px;right:7px;width:16px;height:16px;line-height:14px;text-align:center;" +
        "font-size:13px;color:rgba(255,255,255,.45);border-radius:50%;padding:0}" +
      ".close:hover{color:#fff;background:rgba(255,255,255,.12)}" +
      ".time{font-size:12px;font-weight:600;font-variant-numeric:tabular-nums;color:#f2f2f2;min-height:15px}" +
      ".time.flash{color:#ff8a80}" +
      ".icon-btn{width:36px;height:36px;border-radius:50%;display:flex;align-items:center;justify-content:center;" +
        "background:rgba(255,255,255,.08);color:#fff}" +
      ".icon-btn:hover{background:rgba(255,255,255,.16)}" +
      ".speed{font-size:12px;font-weight:600;color:#e8e8e8;min-width:36px;height:22px;border-radius:11px;" +
        "padding:0 6px;background:rgba(255,255,255,.08);font-variant-numeric:tabular-nums}" +
      ".speed:hover{background:rgba(255,255,255,.16)}" +
      ".popup{position:absolute;right:calc(100% + 12px);top:64px;width:200px;max-height:240px;overflow:auto;" +
        "background:rgba(24,24,28,.97);border:1px solid rgba(255,255,255,.1);border-radius:12px;padding:6px;" +
        "box-shadow:0 6px 24px rgba(0,0,0,.5)}" +
      ".popup[hidden]{display:none}" +
      ".group{font-size:10px;text-transform:uppercase;letter-spacing:.06em;color:rgba(255,255,255,.45);" +
        "padding:5px 6px 3px}" +
      ".voice{display:flex;align-items:center;gap:6px;width:100%;text-align:left;padding:6px;border-radius:8px;" +
        "font-size:12px;color:#eee;background:transparent;white-space:nowrap}" +
      ".voice:hover{background:rgba(255,255,255,.08)}" +
      ".voice.current{color:#ffd54a}" +
      ".voice .name{overflow:hidden;text-overflow:ellipsis}" +
      ".voice .lang{margin-left:auto;opacity:.5;font-size:10px}" +
      ".empty{font-size:11px;line-height:1.4;color:rgba(255,255,255,.55);padding:8px}" +
      ".pill-spin{transform-box:fill-box;transform-origin:center;animation:pill-spin .8s linear infinite}" +
      "@keyframes pill-spin{to{transform:rotate(360deg)}}";
  }

  function buildPill() {
    const host = document.createElement("div");
    host.id = PILL_HOST_ID;
    const shadow = host.attachShadow({ mode: "open" });
    shadow.innerHTML =
      "<style>" + pillCss() + "</style>" +
      '<div class="pill" role="region" aria-label="le souffleur player">' +
        '<button class="close" type="button" aria-label="Dismiss" title="Dismiss">&times;</button>' +
        '<div class="time">–:–</div>' +
        '<button class="icon-btn play" type="button" aria-label="Play or pause">' + SVG_PLAY + "</button>" +
        '<button class="speed" type="button" aria-label="Playback speed">1×</button>' +
        '<button class="icon-btn voicebtn" type="button" aria-label="Choose voice" aria-expanded="false">' + SVG_SPEAKER + "</button>" +
        '<button class="icon-btn pagebtn" type="button" aria-label="Open clean reading page" title="Open clean reading page">' + SVG_PAGE + "</button>" +
        '<div class="popup" hidden></div>' +
      "</div>";
    const p = {
      host,
      timeEl: shadow.querySelector(".time"),
      playBtn: shadow.querySelector(".play"),
      speedBtn: shadow.querySelector(".speed"),
      voiceBtn: shadow.querySelector(".voicebtn"),
      pageBtn: shadow.querySelector(".pagebtn"),
      popup: shadow.querySelector(".popup"),
      closeBtn: shadow.querySelector(".close"),
    };
    p.playBtn.addEventListener("click", onPillPlay);
    p.speedBtn.addEventListener("click", onPillSpeed);
    p.voiceBtn.addEventListener("click", () => {
      p.popup.hidden = !p.popup.hidden;
      p.voiceBtn.setAttribute("aria-expanded", String(!p.popup.hidden));
      if (!p.popup.hidden) renderVoicePopup();
    });
    p.pageBtn.addEventListener("click", () => {
      p.popup.hidden = true;
      p.voiceBtn.setAttribute("aria-expanded", "false");
      sendPill({ type: "souffleur:open-page" });
    });
    p.closeBtn.addEventListener("click", dismissPill);
    shadow.addEventListener("click", (e) => {
      if (p.popup.hidden) return;
      const path = e.composedPath();
      if (path.includes(p.popup) || path.includes(p.voiceBtn)) return;
      p.popup.hidden = true;
      p.voiceBtn.setAttribute("aria-expanded", "false");
    });
    document.documentElement.appendChild(host);
    return p;
  }

  function armPrepareTimeout() {
    // If a prepare is lost entirely (offscreen never responds), unblock the
    // next click so it retries prepare instead of toggling a missing session.
    clearTimeout(pillPrepareTimer);
    pillPrepareTimer = setTimeout(() => { pillPrepared = false; }, 4000);
  }

  function onPillPlay() {
    ensureRegistry();
    if (!pillPrepared) {
      const segsOut = buildMap();
      if (segsOut.length === 0) { flashPillTime(); return; }
      pillPrepared = true;
      armPrepareTimeout();
      sendOffscreen({ type: "pill:prepare", segments: segsOut, play: true });
      return;
    }
    sendOffscreen({ type: "pill:toggle" });
  }

  function onPillSpeed() {
    const next = nextSpeedStep(pillState.speed);
    pillState.speed = next;
    if (pill) pill.speedBtn.textContent = fmtSpeed(next);
    sendOffscreen({ type: "pill:set-speed", speed: next });
  }

  let voiceSig = null; // last-rendered signature of voices+selection; avoids re-rendering (and detaching nodes) on every 1 Hz state broadcast

  function renderVoicePopup() {
    if (!pill) return;
    const popup = pill.popup;
    const voices = Array.isArray(pillState.voices) ? pillState.voices : [];
    const sig = JSON.stringify([voices, pillState.engineId, pillState.voiceId]);
    if (sig === voiceSig) return;
    voiceSig = sig;
    popup.textContent = "";
    if (!voices.length) {
      const div = document.createElement("div");
      div.className = "empty";
      div.textContent = "No voices available. Is the le souffleur server running?";
      popup.appendChild(div);
      return;
    }
    for (const group of voices) {
      if (!group || !Array.isArray(group.voices)) continue;
      const header = document.createElement("div");
      header.className = "group";
      header.textContent = group.label || group.engineId || "Voices";
      popup.appendChild(header);
      for (const v of group.voices) {
        const current = group.engineId === pillState.engineId && v.id === pillState.voiceId;
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "voice" + (current ? " current" : "");
        const name = document.createElement("span");
        name.className = "name";
        name.textContent = (current ? "✓ " : "") + (v.name || v.id);
        btn.appendChild(name);
        if (v.lang) {
          const lang = document.createElement("span");
          lang.className = "lang";
          lang.textContent = v.lang;
          btn.appendChild(lang);
        }
        btn.addEventListener("click", () => {
          pillState.engineId = group.engineId;
          pillState.voiceId = v.id;
          sendOffscreen({ type: "pill:set-voice", engineId: group.engineId, voiceId: v.id });
          pill.popup.hidden = true;
          pill.voiceBtn.setAttribute("aria-expanded", "false");
          renderVoicePopup();
        });
        popup.appendChild(btn);
      }
    }
  }

  function flashPillTime() {
    if (!pill) return;
    pill.timeEl.classList.add("flash");
    clearTimeout(pillFlashTimer);
    pillFlashTimer = setTimeout(() => { if (pill) pill.timeEl.classList.remove("flash"); }, 1200);
  }

  function onPillState(msg) {
    if (!pill) return;
    clearTimeout(pillPrepareTimer);
    const prev = pillState;
    const next = {
      state: typeof msg.state === "string" ? msg.state : "idle",
      speed: Number.isFinite(msg.speed) ? msg.speed : prev.speed,
      engineId: typeof msg.engineId === "string" ? msg.engineId : prev.engineId,
      voiceId: typeof msg.voiceId === "string" ? msg.voiceId : prev.voiceId,
      remainingSec: Number.isFinite(msg.remainingSec) ? msg.remainingSec : prev.remainingSec,
      totalSec: Number.isFinite(msg.totalSec) ? msg.totalSec : prev.totalSec,
      voices: Array.isArray(msg.voices) ? msg.voices : prev.voices,
      buffering: msg.buffering === true,
    };
    pillState = next;
    // Offscreen reports whether a session actually exists; a failed/lost
    // prepare broadcasts hasSession:false so this click path can retry prepare.
    if (typeof msg.hasSession === "boolean") pillPrepared = msg.hasSession;
    if (next.state === "ended") pill.timeEl.textContent = fmtClock(next.totalSec);
    else if (next.state === "error") { pill.timeEl.textContent = "—:—"; flashPillTime(); }
    else if (!pillPrepared && !(next.totalSec > 0)) pill.timeEl.textContent = "–:–";
    else pill.timeEl.textContent = fmtClock(next.remainingSec);
    const playing = next.state === "playing";
    if (next.buffering) {
      pill.playBtn.innerHTML = SVG_SPINNER;
      pill.playBtn.setAttribute("aria-busy", "true");
    } else {
      pill.playBtn.innerHTML = playing ? SVG_PAUSE : SVG_PLAY;
      pill.playBtn.setAttribute("aria-busy", "false");
    }
    pill.playBtn.setAttribute("aria-label", playing ? "Pause" : "Play");
    pill.speedBtn.textContent = fmtSpeed(next.speed);
    if (!pill.popup.hidden) renderVoicePopup();
  }

  function seedPillSpeed() {
    // Seed the speed label from storage so a fresh pill doesn't flash "1×";
    // the offscreen broadcast will confirm (and owns the value from then on).
    try {
      chrome.storage.local.get(["pill.speed"], (o) => {
        const v = o && Number(o["pill.speed"]);
        if (pill && Number.isFinite(v) && v > 0 && pillState.speed === 1 && pillState.state === "idle") {
          // Clamp/round like offscreen loadPersisted so the label matches the session.
          const cv = Math.round(Math.min(2, Math.max(0.5, v)) * 100) / 100;
          pillState.speed = cv;
          pill.speedBtn.textContent = fmtSpeed(cv);
        }
      });
    } catch (_) { /* storage unavailable — the offscreen broadcast corrects shortly */ }
  }

  function showPill(opts) {
    opts = opts || {};
    const existing = document.getElementById(PILL_HOST_ID);
    if (existing) {
      existing.style.display = "";
      pillShown = true;
      buildMap(); // refresh element references for hover/click affordances
      sendOffscreen({ type: "pill:request-state" });
    } else {
      pill = buildPill();
      pillShown = true;
      pillPrepared = false;
      voiceSig = null;
      pillState = { state: "idle", speed: 1, engineId: "", voiceId: "", remainingSec: 0, totalSec: 0, voices: [], buffering: false };
      seedPillSpeed();
      buildMap(); // prime element references for hover/click affordances
      sendOffscreen({ type: "pill:request-state" });
    }
    if (opts.prepared) pillPrepared = true;
    if (opts.flash) flashPillTime();
    return pill;
  }

  function togglePillVisibility() {
    const existing = document.getElementById(PILL_HOST_ID);
    if (existing && existing.style.display !== "none") {
      existing.style.display = "none";
      pillShown = false;
      setHoverVisible(false);
      return;
    }
    showPill();
  }

  function dismissPill() {
    sendOffscreen({ type: "pill:dismiss" });
    if (pill) { pill.host.remove(); pill = null; }
    pillPrepared = false;
    voiceSig = null;
    clearTimeout(pillPrepareTimer);
    pillShown = false;
    setHoverVisible(false);
  }

  // --- hover-to-read + click-to-skip affordances ------------------------------

  function ensureHoverButton() {
    if (hoverHost) return hoverHost;
    const host = document.createElement("div");
    host.id = HOVER_HOST_ID;
    host.style.cssText = "position:fixed;z-index:2147483646;display:none;left:0;top:0;";
    const btn = document.createElement("button");
    btn.type = "button";
    btn.setAttribute("aria-label", "Read from here");
    btn.title = "Read from here";
    btn.style.cssText =
      "width:28px;height:28px;border-radius:50%;border:0;cursor:pointer;padding:0;" +
      "background:rgba(24,24,28,.92);color:#fff;display:flex;align-items:center;justify-content:center;" +
      "box-shadow:0 2px 8px rgba(0,0,0,.4);";
    btn.innerHTML = SVG_PLAY;
    btn.addEventListener("click", (e) => {
      e.preventDefault();
      e.stopPropagation();
      if (hoverSegId) playFromSeg(hoverSegId);
    });
    host.appendChild(btn);
    document.documentElement.appendChild(host);
    hoverHost = host;
    return host;
  }

  function setHoverVisible(show) {
    clearTimeout(hoverHideTimer);
    if (hoverHost) hoverHost.style.display = show ? "block" : "none";
    if (!show) hoverSegId = null;
  }

  // Delay hiding so the pointer can travel from the text across the gap onto
  // the button itself without it vanishing mid-click.
  function scheduleHoverHide() {
    clearTimeout(hoverHideTimer);
    hoverHideTimer = setTimeout(() => setHoverVisible(false), 250);
  }

  function readableBlockAt(target) {
    if (!target || !target.closest) return null;
    if (target.closest("#" + PILL_HOST_ID + ",#" + HOVER_HOST_ID)) return null;
    const el = target.closest(BLOCK_SELECTOR);
    if (!el || el.closest(SKIP_SELECTOR)) return null;
    const block = elToBlock.get(el);
    return block ? { el, block } : null;
  }

  function onMouseMove(e) {
    if (!pillShown) return;
    const t = e.target;
    if (t && t.closest && t.closest("#" + HOVER_HOST_ID)) { clearTimeout(hoverHideTimer); return; } // keep visible over the button
    const hit = readableBlockAt(t);
    if (!hit) { scheduleHoverHide(); return; }
    clearTimeout(hoverHideTimer);
    const segId = firstSegByBlock.get(hit.block);
    if (!segId) { setHoverVisible(false); return; }
    const r = hit.el.getBoundingClientRect();
    if (r.bottom < 0 || r.top > window.innerHeight || r.width === 0) { setHoverVisible(false); return; }
    const host = ensureHoverButton();
    hoverSegId = segId;
    let left = r.left - 36;
    if (left < 4) left = Math.min(r.left + 6, window.innerWidth - 32);
    const top = Math.max(4, Math.min(r.top + 2, window.innerHeight - 32));
    host.style.left = left + "px";
    host.style.top = top + "px";
    host.style.display = "block";
  }

  function offsetInBlock(block, node, off) {
    let target = node && node.nodeType === 3 ? node : null;
    let base = off;
    if (!target) {
      const walker = document.createTreeWalker(node, NodeFilter.SHOW_TEXT);
      target = walker.nextNode();
      base = 0;
      if (!target) return null;
    }
    for (const n of block.nodes) {
      if (n.node === target) return n.start + Math.min(base, target.data.length);
    }
    return null;
  }

  function segAtPoint(x, y, block) {
    let caret = null;
    try {
      caret = document.caretRangeFromPoint ? document.caretRangeFromPoint(x, y) : null;
    } catch (_) { caret = null; }
    if (!caret) {
      for (const seg of segs) if (seg.block === block) return seg;
      return null;
    }
    const node = caret.startContainer;
    const containerEl = node.nodeType === 1 ? node : node.parentElement;
    if (!containerEl || !block.el.contains(containerEl)) return null;
    const off = offsetInBlock(block, node, caret.startOffset);
    if (off == null) return null;
    let last = null;
    for (const seg of segs) {
      if (seg.block !== block) continue;
      last = seg;
      if (off >= seg.start && off < seg.end) return seg;
    }
    return last; // clicked past the last segment's end (trailing whitespace) → last segment
  }

  function playFromSeg(segId) {
    ensureRegistry();
    const segsOut = buildMap();
    if (segsOut.length) { pillPrepared = true; armPrepareTimeout(); }
    sendOffscreen({ type: "pill:play-from", segId, segments: segsOut });
  }

  function onDocClick(e) {
    if (!pillShown) return;
    if (e.button !== 0) return;
    if (e.ctrlKey || e.metaKey || e.shiftKey || e.altKey) return;
    const t = e.target;
    if (!t || !t.closest) return;
    if (t.closest("#" + PILL_HOST_ID + ",#" + HOVER_HOST_ID)) return;
    if (t.isContentEditable) return;
    if (t.closest("a,button,input,select,textarea,summary,label,audio,video,[role='button'],[role='link'],[contenteditable]")) return;
    const sel = window.getSelection();
    if (sel && !sel.isCollapsed) return; // don't break text selection
    if (pillState.state !== "playing" && pillState.state !== "paused") return; // session must be active
    const hit = readableBlockAt(t);
    if (!hit) return;
    const seg = segAtPoint(e.clientX, e.clientY, hit.block);
    if (!seg) return;
    e.preventDefault();
    playFromSeg(seg.id);
  }

  document.addEventListener("mousemove", onMouseMove, { passive: true });
  document.addEventListener("click", onDocClick, true);
  window.addEventListener("scroll", () => setHoverVisible(false), { capture: true, passive: true });

  // --- messages ---------------------------------------------------------------

  chrome.runtime.onMessage.addListener((msg) => {
    if (!msg || typeof msg.type !== "string") return false;
    if (msg.type === "pill:toggle-visibility") { togglePillVisibility(); return false; }
    if (msg.type === "pill:show") { showPill(msg); return false; }
    if (msg.type === "pill:state") { onPillState(msg); return false; }
    return false;
  });

  chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
    if (!msg || typeof msg.type !== "string" || msg.type.indexOf("souffleur:") !== 0) return false;

    if (msg.type === "souffleur:prepare") {
      ensureRegistry();
      sendResponse({ segments: buildMap(), selection: selectionSpan(), hasHighlightApi: "highlights" in CSS });
      return false;
    }
    if (msg.type === "souffleur:begin") {
      const seg = byId.get(msg.segId);
      if (seg) {
        lastSegId = msg.segId;
        lastWord = -1;
        paint();
        scrollToSeg(seg);
      }
      return false;
    }
    if (msg.type === "souffleur:word") {
      if (msg.segId === lastSegId) {
        lastWord = msg.index;
        paint();
      }
      return false;
    }
    if (msg.type === "souffleur:setHighlight") {
      enabled = !!msg.enabled;
      paint();
      return false;
    }
    if (msg.type === "souffleur:stop") {
      lastSegId = null;
      lastWord = -1;
      paint();
      return false;
    }
    return false;
  });
})();
