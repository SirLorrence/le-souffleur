// extract-wasm.js — client-side extraction with the wasm build of souffleur-extract.
import { initWasm } from "./wasm.js";

export async function extractLocal({ html, text, source_url }) {
  const m = await initWasm();
  const json = text ? m.extract_text(text) : m.extract_html(html, source_url ?? undefined);
  return JSON.parse(json);
}
