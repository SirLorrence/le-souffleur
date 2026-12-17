// sidepanel.js — extension entry: capture the page, extract, hand off to app.js.
import { extract } from "./lib/api.js";
import { startReader } from "./lib/app.js";

window.SOUFFLEUR_BASE = "http://localhost:8000";
const $ = (id) => document.getElementById(id);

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
    $("load-btn").innerHTML = "&#9658; Read this page";
  }
}

$("load-btn").addEventListener("click", loadCurrentPage);