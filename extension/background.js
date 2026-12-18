chrome.runtime.onInstalled.addListener(() => {
  chrome.sidePanel.setPanelBehavior({ openPanelOnActionClick: true }).catch(() => {});
});

chrome.runtime.onMessage.addListener((message, sender, sendResponse) => {
  if (!message || message.type !== "capture") {
    return false;
  }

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
});

const READ_MENU_ID = "souffleur-read-selection";

chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.create({
    id: READ_MENU_ID,
    title: "Read this with le souffleur",
    contexts: ["selection"],
  });
});

chrome.contextMenus.onClicked.addListener((info, tab) => {
  if (info.menuItemId !== READ_MENU_ID || !tab || tab.id == null) return;
  // No await before sidePanel.open: it must run inside the user gesture.
  chrome.sidePanel.open({ tabId: tab.id }).catch(() => {});
  chrome.storage.session.set({ "souffleur.pendingSelection": { tabId: tab.id } }).catch(() => {});
  chrome.runtime.sendMessage({ type: "souffleur:readSelection", tabId: tab.id }).catch(() => {});
});
