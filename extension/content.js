// content.js — le souffleur inline mode: read the live page, paint highlights over it.
// Classic script (no imports), injected on demand by the side panel. Idempotent.
// Never mutates the page DOM except one <style> element with the ::highlight rules.
(() => {
  if (globalThis.__souffleurContent) return; // injected twice = no-op
  globalThis.__souffleurContent = true;

  const BLOCK_SELECTOR =
    "p, li, h1, h2, h3, h4, h5, h6, blockquote, dd, dt, figcaption, pre, td";
  const SKIP_SELECTOR =
    "nav, aside, footer, script, style, noscript, template, [aria-hidden='true'], [hidden]";

  let blocks = [];   // [{id, text, nodes:[{node, start, end}]}]
  let segs = [];     // [{id, block, start, end, text}]
  let byId = new Map();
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
    let segN = 0;
    const sent = new Intl.Segmenter(undefined, { granularity: "sentence" });

    for (const el of document.querySelectorAll(BLOCK_SELECTOR)) {
      if (el.closest(SKIP_SELECTOR)) continue;
      if (el.querySelector(BLOCK_SELECTOR)) continue;   // nested blocks: children get picked
      if (el.getClientRects().length === 0) continue;    // invisible
      const { text, nodes } = blockText(el);
      if (text.trim().length < 2) continue;
      const block = { id: "b" + blocks.length, text, nodes };
      blocks.push(block);
      for (const s of sent.segment(text)) {
        let a = s.index;
        let b = s.index + s.segment.length;
        while (a < b && /\s/.test(text[a])) a++;
        while (b > a && /\s/.test(text[b - 1])) b--;
        if (b - a < 2) continue;
        const seg = { id: "s" + segN++, block, start: a, end: b, text: text.slice(a, b) };
        segs.push(seg);
        byId.set(seg.id, seg);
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

  function overlaps(a, b) {
    return a.compareBoundaryPoints(Range.END_TO_START, b) > 0 &&
           b.compareBoundaryPoints(Range.END_TO_START, a) > 0;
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

  // --- messages ---------------------------------------------------------------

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
