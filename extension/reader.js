// reader.js — the "clean page" read-mode tab, opened by the pill's page button.
// The opener snapshots the tab's HTML into chrome.storage.session; this page
// extracts the article with the vendored WASM build and renders it with the
// same reader the web app uses. The snapshot is consumed once and removed.
window.SOUFFLEUR_BASE = "http://localhost:8000";
// Vendored kokoro-js + onnxruntime JSEP files (frontend/vendor/, copied to lib/vendor by build.sh).
window.SOUFFLEUR_KOKORO_URL = chrome.runtime.getURL("lib/vendor/kokoro/kokoro.web.js");
window.SOUFFLEUR_ORT_URL = chrome.runtime.getURL("lib/vendor/ort/");

import { extractLocal } from "./lib/extract-wasm.js";
import { startReader } from "./lib/app.js";

const $ = (id) => document.getElementById(id);
const STORAGE_KEY = "souffleur.reader.page";

(async () => {
  const errEl = $("start-error");
  const fail = (msg) => {
    errEl.textContent = msg;
    errEl.hidden = false;
    const tagline = document.querySelector("#start .tagline");
    if (tagline) tagline.textContent = "Couldn't open the clean reading view.";
  };

  let page = null;
  try {
    const o = await chrome.storage.session.get(STORAGE_KEY);
    page = o && o[STORAGE_KEY];
  } catch (_) { /* fall through to the error below */ }
  try {
    if (!page || !page.html) {
      fail("Nothing was captured. Open this from the page button on the site you want to read.");
      return;
    }
    const doc = await extractLocal({ html: page.html, source_url: page.url });
    if (!doc.segments || !doc.segments.length) {
      fail("Couldn't find readable content on this page.");
      return;
    }
    if (doc.title) {
      const t = String(doc.title).trim();
      document.title = /le souffleur\s*$/i.test(t) ? t : `${t} — le souffleur`;
    }
    await startReader({ segments: doc.segments, outline: doc.outline });
  } catch (err) {
    fail("Couldn't build the clean page: " + (err && err.message ? err.message : err));
  } finally {
    chrome.storage.session.remove(STORAGE_KEY).catch(() => {});
  }
})();
