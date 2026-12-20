// background.js — message router, offscreen lifecycle, action click, context menus.

const READ_MENU_ID = "souffleur-read-selection";

chrome.runtime.onInstalled.addListener(() => {
  // create() errors on duplicate ids across updates — swallow via lastError.
  chrome.contextMenus.create({
    id: READ_MENU_ID,
    title: "Read this with le souffleur",
    contexts: ["selection"],
  }, () => void chrome.runtime.lastError);
});

chrome.action.onClicked.addListener(async (tab) => {
  if (!tab || tab.id == null) return;
  try {
    await chrome.scripting.executeScript({ target: { tabId: tab.id }, files: ["content.js"] });
    await chrome.tabs.sendMessage(tab.id, { type: "pill:toggle-visibility" });
  } catch (err) {
    // Restricted pages (chrome://, Web Store, …) reject injection — not actionable.
    console.warn("souffleur: pill unavailable on this page", err && err.message ? err.message : err);
  }
});

// Show the pill on the tab (building it if needed). `opts` is forwarded to the
// content script: { flash: true } flashes the time chip (used for failures),
// { prepared: true } marks an already-prepared session for the toggle path.
async function showPill(tabId, opts) {
  try {
    await chrome.tabs.sendMessage(tabId, { type: "pill:show", ...(opts || {}) });
  } catch (_) { /* pill unavailable on this page — nothing more we can do */ }
}

// Right-click → "Read this with le souffleur": read the current selection
// inline through the pill. The selection becomes an offscreen session
// over just the selected segments.
async function readSelection(tab) {
  const tabId = tab.id;
  try {
    await chrome.scripting.executeScript({ target: { tabId }, files: ["content.js"] });
    const resp = await chrome.tabs.sendMessage(tabId, { type: "souffleur:prepare" });
    const segs = resp && Array.isArray(resp.segments) ? resp.segments : [];
    const sel = resp && resp.selection;
    const i0 = sel ? segs.findIndex((s) => s.id === sel.startId) : -1;
    const i1 = sel ? segs.findIndex((s) => s.id === sel.endId) : -1;
    if (i0 < 0 || i1 < i0) {
      // Selection gone or not mappable — surface it on the pill instead of failing silently.
      await showPill(tabId, { flash: true });
      return;
    }
    await ensureOffscreen();
    await chrome.runtime.sendMessage({
      target: "offscreen", tabId,
      type: "pill:prepare", segments: segs.slice(i0, i1 + 1), play: true,
    });
    await showPill(tabId, { prepared: true });
  } catch (err) {
    console.warn("souffleur: could not read the selection", err && err.message ? err.message : err);
    await showPill(tabId, { flash: true });
  }
}

// "Open in a clean page" (the pill's page button): snapshot the tab's HTML into
// session storage, then open reader.html — a read-mode tab that extracts and
// renders the article with the usual reader controls.
async function openReaderPage(tabId) {
  const results = await chrome.scripting.executeScript({
    target: { tabId },
    func: () => ({ html: document.documentElement.outerHTML, url: location.href, title: document.title }),
  });
  const page = results && results[0] && results[0].result;
  if (!page || !page.html) throw new Error("Can't read this page.");
  // chrome.storage.session is capped (~10 MB) — bail out on enormous pages.
  if (page.html.length > 8 * 1024 * 1024) throw new Error("Page is too large for the clean view.");
  await chrome.storage.session.set({ "souffleur.reader.page": page });
  await chrome.tabs.create({ url: chrome.runtime.getURL("reader.html") });
}

chrome.contextMenus.onClicked.addListener((info, tab) => {
  if (!tab || tab.id == null) return;
  if (info.menuItemId === READ_MENU_ID) {
    readSelection(tab);
  }
});

// Drop the pill session when its tab closes so audio never plays to a dead tab,
// and when the tab navigates/reloads so a fresh page gets fresh state (e.g. the
// persisted speed) instead of a stale orphaned session from the departed page.
// No-op when no offscreen document exists (i.e. nothing can be playing).
// navTime (set only for navigation dismissals) lets the offscreen spare sessions
// created by the NEW page right after the navigation started — otherwise an
// in-flight dismiss could delete a session prepared in the same navigation tick.
function dismissPillSession(tabId, navTime) {
  (async () => {
    try {
      const contexts = await chrome.runtime.getContexts({ contextTypes: ["OFFSCREEN_DOCUMENT"] });
      if (!contexts.length) return;
      const msg = { target: "offscreen", type: "pill:dismiss", tabId };
      if (typeof navTime === "number") msg.navTime = navTime;
      await chrome.runtime.sendMessage(msg);
    } catch (_) { /* nothing to clean up */ }
  })();
}

chrome.tabs.onRemoved.addListener((tabId) => {
  dismissPillSession(tabId);
});

chrome.tabs.onUpdated.addListener((tabId, changeInfo) => {
  if (changeInfo.status === "loading") dismissPillSession(tabId, Date.now());
});

// --- offscreen document lifecycle (the pill's audio host) --------------------

let offscreenReady = null;

function ensureOffscreen() {
  if (!offscreenReady) {
    offscreenReady = (async () => {
      const contexts = await chrome.runtime.getContexts({ contextTypes: ["OFFSCREEN_DOCUMENT"] });
      if (contexts.length > 0) return;
      await chrome.offscreen.createDocument({
        url: "offscreen.html",
        reasons: ["AUDIO_PLAYBACK"],
        justification: "Play synthesized speech for the inline pill player.",
      });
    })().catch((err) => {
      offscreenReady = null;
      throw err;
    });
  }
  return offscreenReady;
}

// --- message router ----------------------------------------------------------
// target:"offscreen" → ensure the offscreen doc, forward with tabId filled from sender.
// target:"tab"       → deliver to that tab only.
// pill:storage-*     → storage relay for the offscreen doc (see below).
// otherwise          → souffleur:open-page (pill's page button → clean read-mode tab).

// Offscreen documents only get chrome.runtime — chrome.storage.local is NOT
// available inside one — so the pill's prefs round-trip through this service
// worker. Keys are allowlisted; the offscreen can only read/write these two.
const PILL_STORAGE_KEYS = ["pill.speed", "pill.voice"];

chrome.runtime.onMessage.addListener((message, sender, sendResponse) => {
  if (!message || typeof message.type !== "string") return false;

  if (message.type === "pill:storage-get") {
    const keys = Array.isArray(message.keys)
      ? message.keys.filter((k) => PILL_STORAGE_KEYS.includes(k))
      : [];
    chrome.storage.local.get(keys).then(
      (result) => sendResponse(result && typeof result === "object" ? result : {}),
      () => sendResponse({}) // storage error (e.g. QUOTA / corrupt) — fall back to defaults
    );
    return true; // keep the channel open; reply asynchronously
  }

  if (message.type === "pill:storage-set") {
    const items = message.items && typeof message.items === "object" ? message.items : {};
    const allowed = {};
    for (const k of PILL_STORAGE_KEYS) if (k in items) allowed[k] = items[k];
    if (Object.keys(allowed).length) {
      // Ack only AFTER the write has landed, so an offscreen that awaits this
      // response is guaranteed to observe the write on its next storage-get.
      chrome.storage.local.set(allowed).then(
        () => sendResponse({ ok: true }),
        () => sendResponse({ ok: false })
      );
      return true; // keep the channel open until the set settles
    }
    return false; // nothing allowlisted to write — fire-and-forget
  }

  if (message.target === "offscreen") {
    const tabId = sender.tab && sender.tab.id;
    if (tabId == null) return false;
    (async () => {
      try {
        await ensureOffscreen();
        await chrome.runtime.sendMessage({ ...message, tabId });
      } catch (err) {
        console.warn("souffleur: offscreen relay failed", err && err.message ? err.message : err);
      }
    })();
    return false;
  }

  if (message.target === "tab") {
    if (typeof message.tabId !== "number") return false;
    chrome.tabs.sendMessage(message.tabId, message).catch(() => {});
    return false;
  }

  if (message.type === "souffleur:open-page") {
    // Sent by the pill's page button; sender.tab is the tab to snapshot.
    const tab = sender.tab;
    if (!tab || tab.id == null) return false;
    openReaderPage(tab.id).catch((err) => {
      console.warn("souffleur: open reader page failed", err && err.message ? err.message : err);
      showPill(tab.id, { flash: true });
    });
    return false;
  }

  return false;
});
