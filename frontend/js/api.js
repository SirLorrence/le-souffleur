// Thin fetch wrappers around the Rust server. All return Promises.
import { sanitizeTimings } from "./tts/timing.js";
import { serverAvailable } from "./server-launcher.js";

export const apiBase = () => (typeof window !== "undefined" && window.SOUFFLEUR_BASE) || "";

// Fetch with one recovery attempt: on a network-level failure (server down),
// ask the native messaging host to start the server, then retry once.
async function serverFetch(path, init) {
  try {
    return await fetch(apiBase() + path, init);
  } catch (err) {
    if (err && err.name === "AbortError") throw err;
    if (!(await serverAvailable({ force: true }))) throw err;
    return fetch(apiBase() + path, init);
  }
}

export async function extract({ url, text, html, source_url }) {
  try {
    const resp = await serverFetch("/extract", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ url: url || null, text: text || null, html: html || null, source_url: source_url || null }),
    });
    if (!resp.ok) {
      let detail = `Extraction failed (${resp.status})`;
      try {
        const body = await resp.json();
        if (typeof body.detail === "string") detail = body.detail;
      } catch (_) { /* keep default */ }
      throw new Error(detail);
    }
    return resp.json();
  } catch (err) {
    // Server down (or unreachable): extract locally with wasm when we have the content.
    if (text || html) {
      const { extractLocal } = await import("./extract-wasm.js");
      return extractLocal({ text, html, source_url });
    }
    // A bare arXiv URL can still work fully offline of the server: arxiv.org
    // sends `Access-Control-Allow-Origin: *`, so the browser may fetch the
    // HTML page itself and run it through the wasm extractor. (The ar5iv
    // mirror does not send CORS headers, so the server keeps using it.)
    if (url && typeof window !== "undefined") {
      try {
        const { initWasm } = await import("./wasm.js");
        const wasm = await initWasm();
        const arxivUrl = wasm.arxiv_html_url(url);
        if (arxivUrl) {
          const resp = await fetch(arxivUrl);
          if (resp.ok) {
            const htmlText = await resp.text();
            const { extractLocal } = await import("./extract-wasm.js");
            return extractLocal({ html: htmlText, source_url: arxivUrl });
          }
        }
      } catch (_) { /* fall through to the original error */ }
    }
    throw err;
  }
}

export async function getVoices() {
  const resp = await serverFetch("/voices");
  if (!resp.ok) throw new Error(`Could not load voices (${resp.status})`);
  return resp.json();
}

async function legacySynthesizeUrl(text, voiceId) {
  const resp = await serverFetch("/synthesize", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ text, voice_id: voiceId }),
  });
  if (!resp.ok) throw new Error(`Synthesis failed (${resp.status})`);
  return URL.createObjectURL(await resp.blob());
}

// Returns {url, timings} for the synthesized sentence. `timings` is an array
// of {start, end} per whitespace-separated word, or null when the server
// cannot provide them (client then uses proportionalSchedule).
//
// We request FLAC when the browser can play it, then read the timing header
// the server puts on that response; otherwise we fall back to the WAV base64
// body a server predating FLAC understands.
export async function synthesize(text, voiceId) {
  const resp = await serverFetch("/synthesize-timing", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ text, voice_id: voiceId, format: requestFormat() }),
  });
  if (resp.status === 404 || resp.status === 405) {
    return { url: await legacySynthesizeUrl(text, voiceId), timings: null };
  }
  if (!resp.ok) {
    let detail = `Synthesis failed (${resp.status})`;
    try {
      const body = await resp.json();
      if (body && typeof body.detail === "string") detail = body.detail;
    } catch (_) { /* keep default */ }
    throw new Error(detail);
  }
  const type = resp.headers.get("content-type") || "";
  if (type.includes("audio/flac")) {
    const headerTimings = resp.headers.get("x-souffleur-timings");
    const bytes = new Uint8Array(await resp.arrayBuffer());
    const url = URL.createObjectURL(new Blob([bytes], { type: "audio/flac" }));
    return { url, timings: sanitizeTimings(parseHeaderTimings(headerTimings)) };
  }
  const body = await resp.json();
  const bytes = Uint8Array.from(atob(body.audio || ""), (c) => c.charCodeAt(0));
  const url = URL.createObjectURL(new Blob([bytes], { type: "audio/wav" }));
  return { url, timings: sanitizeTimings(body.timings) };
}

// The audio format to request: FLAC when the browser can play it, else a
// null body so the server returns WAV.
function requestFormat() {
  try {
    if (typeof Audio !== "undefined" && new Audio().canPlayType("audio/flac")) return "flac";
  } catch (_) { /* fall through */ }
  return null;
}

// Parse the timing header the server puts on a FLAC response. It is a JSON
// array of {start, end} objects, or an empty string when the engine supplied
// none. Returns null on an empty or malformed header so the caller falls back
// to the proportional schedule.
function parseHeaderTimings(header) {
  if (!header) return null;
  try {
    const parsed = JSON.parse(header);
    if (Array.isArray(parsed)) return parsed;
  } catch (_) { /* fall through */ }
  return null;
}

export async function fetchProviders() {
  const resp = await serverFetch("/tts/providers");
  if (!resp.ok) throw new Error(`providers failed (${resp.status})`);
  return resp.json();
}
