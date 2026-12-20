// sidepanel.js — two start paths: inline (the page is the view) and clean page (the panel is).
import { extractLocal } from "./lib/extract-wasm.js";
import { startReader } from "./lib/app.js";
import { startInlineSession } from "./inline.js";

window.SOUFFLEUR_BASE = "http://localhost:8000";
// Vendored kokoro-js + onnxruntime JSEP files (frontend/vendor/, copied to lib/vendor by build.sh).
window.SOUFFLEUR_KOKORO_URL = chrome.runtime.getURL("lib/vendor/kokoro/kokoro.web.js");
window.SOUFFLEUR_ORT_URL = chrome.runtime.getURL("lib/vendor/ort/");
const $ = (id) => document.getElementById(id);

async function activeTab() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  if (!tab || tab.id == null) throw new Error("Can't read this page type.");
  return tab;
}

function showReaderInline() {
  $("start").hidden = true;
  $("reader").hidden = false;
  $("content").hidden = true;
  $("outline-btn").hidden = true;
  $("inline-hl-wrap").hidden = false;
}

async function handleReadSelection(tabId) {
  const errEl = $("start-error");
  errEl.hidden = true;
  try {
    await chrome.scripting.executeScript({ target: { tabId }, files: ["content.js"] });
    const resp = await chrome.tabs.sendMessage(tabId, { type: "souffleur:prepare" });
    if (!resp || !resp.selection) throw new Error("Select some text inside the page first.");
    const segs = resp.segments;
    const i0 = segs.findIndex((s) => s.id === resp.selection.startId);
    const i1 = segs.findIndex((s) => s.id === resp.selection.endId);
    if (i0 < 0 || i1 < i0) throw new Error("Couldn't map the selection.");
    showReaderInline();
    await startInlineSession({
      tabId,
      segments: segs.slice(i0, i1 + 1),
      highlightDefault: $("inline-hl-start").checked,
    });
  } catch (err) {
    errEl.textContent = String(err && err.message ? err.message : err);
    errEl.hidden = false;
  }
}

async function loadInline() {
  const errEl = $("start-error");
  errEl.hidden = true;
  $("load-inline-btn").disabled = true;
  try {
    const tab = await activeTab();
    await chrome.scripting.executeScript({ target: { tabId: tab.id }, files: ["content.js"] });
    const resp = await chrome.tabs.sendMessage(tab.id, { type: "souffleur:prepare" });
    if (!resp || !resp.segments || !resp.segments.length) {
      throw new Error("No readable text found on this page.");
    }
    showReaderInline();
    await startInlineSession({
      tabId: tab.id,
      segments: resp.segments,
      highlightDefault: $("inline-hl-start").checked,
    });
  } catch (err) {
    const msg = String(err && err.message ? err.message : err);
    errEl.textContent = /Could not establish connection|No tab/.test(msg)
      ? "Can't read this page — reload the tab and try again."
      : msg;
    errEl.hidden = false;
  } finally {
    $("load-inline-btn").disabled = false;
  }
}

async function loadCurrentPage() {
  const errEl = $("start-error");
  errEl.hidden = true;
  $("load-btn").disabled = true;
  $("load-btn").textContent = "Reading…";
  try {
    const cap = await chrome.runtime.sendMessage({ type: "capture" });
    if (!cap || cap.error) throw new Error((cap && cap.error) || "Couldn't capture this page.");
    const doc = await extractLocal({ html: cap.html, source_url: cap.url });
    if (!doc.segments.length) throw new Error("Couldn't find readable content on this page.");
    await startReader({ segments: doc.segments, outline: doc.outline });
  } catch (err) {
    const msg = String(err && err.message ? err.message : err);
    errEl.textContent = /Failed to fetch|NetworkError/.test(msg)
      ? "Start le souffleur first — run ./dev.sh"
      : msg;
    errEl.hidden = false;
  } finally {
    $("load-btn").disabled = false;
    $("load-btn").textContent = "Clean page (backup)";
  }
}

$("load-inline-btn").addEventListener("click", loadInline);
$("load-btn").addEventListener("click", loadCurrentPage);

(async () => {
  try {
    const o = await chrome.storage.session.get("souffleur.pendingSelection");
    const pending = o && o["souffleur.pendingSelection"];
    if (pending && pending.tabId != null) {
      await chrome.storage.session.remove("souffleur.pendingSelection");
      await handleReadSelection(pending.tabId);
    }
  } catch (_) { /* no pending selection */ }
})();

chrome.runtime.onMessage.addListener((msg) => {
  if (msg && msg.type === "souffleur:readSelection" && msg.tabId != null) {
    handleReadSelection(msg.tabId);
  }
});