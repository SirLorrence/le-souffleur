// extract-wasm.js — client-side extraction with the wasm build of souffleur-extract.
let ready = null;

function mod() {
  if (!ready) {
    ready = import("../vendor/souffleur-wasm/souffleur_wasm.js").then(async (m) => {
      await m.default(); // wasm-bindgen web init
      return m;
    });
  }
  return ready;
}

export async function extractLocal({ html, text, source_url }) {
  const m = await mod();
  const json = text ? m.extract_text(text) : m.extract_html(html, source_url ?? undefined);
  return JSON.parse(json);
}