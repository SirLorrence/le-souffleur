// Shared loader for the vendored souffleur-wasm build (extraction pipeline +
// shared timing/loudness/WAV helpers). Idempotent; safe to call from anywhere.
// In Node (unit tests) the .wasm binary is read from disk; in the browser and
// the extension it is fetched like any other asset.
let ready = null;
let mod = null;

export function initWasm() {
  if (!ready) {
    ready = (async () => {
      const m = await import("../vendor/souffleur-wasm/souffleur_wasm.js");
      if (typeof window === "undefined") {
        const { readFile } = await import("node:fs/promises");
        const bytes = await readFile(
          new URL("../vendor/souffleur-wasm/souffleur_wasm_bg.wasm", import.meta.url)
        );
        await m.default({ module_or_path: bytes });
      } else {
        await m.default();
      }
      mod = m;
      return m;
    })();
    ready.catch(() => { ready = null; });
  }
  return ready;
}

/** Synchronous access after `await initWasm()`. Throws otherwise. */
export function wasmModule() {
  if (!mod) {
    throw new Error("souffleur wasm not initialized — await initWasm() first");
  }
  return mod;
}
