// sidepanel.js — two start paths: inline (the page is the view) and clean page (the panel is).
import { extract } from "./lib/api.js";
import { startReader } from "./lib/app.js";
import { startInlineSession } from "./inline.js";

window.SOUFFLEUR_BASE = "http://localhost:8000";
const $ = (id) => document.getElementById(id);

async function activeTab() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  if (!tab || tab.id == null) throw new Error("Can't read this page type.");
  return tab;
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
    $("start").hidden = true;
    $("reader").hidden = false;
    $("content").hidden = true;      // inline: the page itself is the view
    $("outline-btn").hidden = true;
    $("inline-hl-wrap").hidden = false;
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
    const doc = await extract({ html: cap.html, source_url: cap.url });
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
    $("load-btn").textContent = "Clean page";
  }
}

$("load-inline-btn").addEventListener("click", loadInline);
$("load-btn").addEventListener("click", loadCurrentPage);