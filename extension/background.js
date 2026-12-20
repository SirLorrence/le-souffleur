// background.js — message router, offscreen lifecycle, action click, context menus.
// Existing flows (capture for clean-page extraction, selection read menu) unchanged.

const READ_MENU_ID = "souffleur-read-selection";
const PANEL_MENU_ID = "souffleur-open-panel";

// The action click toggles the pill; the side panel lives on a context-menu item.
// The old openPanelOnActionClick:true persisted across reloads, so disable it
// explicitly (at every service-worker start, not just on install).
// Guarded: on Chrome < 114 chrome.sidePanel is undefined and a synchronous
// TypeError here would kill every listener registration below.
try {
  const p = chrome.sidePanel && typeof chrome.sidePanel.setPanelBehavior === "function"
    ? chrome.sidePanel.setPanelBehavior({ openPanelOnActionClick: false })
    : null;
  if (p && typeof p.catch === "function") p.catch(() => {});
} catch (_) { /* side panel unavailable — pill still works */ }

chrome.runtime.onInstalled.addListener(() => {
  // The action click now toggles the pill; the side panel is behind a context-menu item.
  // create() errors on duplicate ids across updates — swallow via lastError.
  chrome.contextMenus.create({
    id: PANEL_MENU_ID,
    title: "Open le souffleur panel",
    contexts: ["all"],
  }, () => void chrome.runtime.lastError);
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

chrome.contextMenus.onClicked.addListener((info, tab) => {
  if (!tab || tab.id == null) return;
  if (info.menuItemId === READ_MENU_ID) {
    // No await before sidePanel.open: it must run inside the user gesture.
    chrome.sidePanel.open({ tabId: tab.id }).catch(() => {});
    chrome.storage.session.set({ "souffleur.pendingSelection": { tabId: tab.id } }).catch(() => {});
    chrome.runtime.sendMessage({ type: "souffleur:readSelection", tabId: tab.id }).catch(() => {});
    return;
  }
  if (info.menuItemId === PANEL_MENU_ID) {
    chrome.sidePanel.open({ tabId: tab.id }).catch(() => {});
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
// everything else    → legacy handling (capture for the clean-page path).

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

  if (message.type === "capture") {
    (async () => {
      try {
        const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
        if (!tab || tab.id == null) {
          sendResponse({ error: "Can't read this page type." });
          return;
        }

        const results = await chrome.scripting.executeScript({
          target: { tabId: tab.id },
          func: () => ({
            html: document.documentElement.outerHTML,
            url: location.href,
          }),
        });

        const result = results && results[0] && results[0].result;
        if (!result) {
          sendResponse({ error: "Can't read this page type." });
          return;
        }

        sendResponse(result);
      } catch (e) {
        const detail = e && e.message ? e.message : String(e);
        sendResponse({ error: "Can't read this page: " + detail });
      }
    })();

    return true;
  }

  return false;
});
