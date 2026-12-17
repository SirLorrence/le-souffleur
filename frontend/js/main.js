// main.js — web app entry: extract a URL/text, then hand off to app.js.
import { extract } from "./api.js";
import { startReader } from "./app.js";

const $ = (id) => document.getElementById(id);

async function loadDocument() {
  const url = $("url-input").value.trim();
  const text = $("text-input").value.trim();
  const errEl = $("start-error");
  errEl.hidden = true;
  if (!url && !text) {
    errEl.textContent = "Enter a URL or paste some text.";
    errEl.hidden = false;
    return;
  }
  $("load-btn").disabled = true;
  $("load-btn").textContent = "Loading…";
  try {
    const doc = await extract({ url, text });
    if (!doc.segments.length) throw new Error("No readable content found.");
    await startReader({ segments: doc.segments, outline: doc.outline });
  } catch (err) {
    errEl.textContent = err.message;
    errEl.hidden = false;
  } finally {
    $("load-btn").disabled = false;
    $("load-btn").textContent = "Read this";
  }
}

$("load-btn").addEventListener("click", loadDocument);