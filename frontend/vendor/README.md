# Vendored browser dependencies

These files let the extension (MV3, no CDN access) run Kokoro TTS in the page
when the local le souffleur server is unavailable. They are copied into
`extension/lib/vendor/` by `extension/build.sh`. The web app does NOT use
these; it imports kokoro-js from a CDN via the import map in `frontend/index.html`.

## kokoro/kokoro.web.js

- Package: kokoro-js@1.2.1 — https://www.npmjs.com/package/kokoro-js
- Source: https://cdn.jsdelivr.net/npm/kokoro-js@1.2.1/dist/kokoro.web.js
- License: Apache-2.0 (see `kokoro/LICENSE`)
- SHA-256: 6067712fe4c43cdb36c762f860a5ab8d96ea1d9c8882466438eb9f3d0d20be8f
- Self-contained bundle (bundles @huggingface/transformers and phonemizer).
  Exports `KokoroTTS`, `TextSplitterStream` and `env`.

## ort/ort-wasm-simd-threaded.jsep.{mjs,wasm}

- Package: @huggingface/transformers@3.5.1/dist (re-exports of the
  onnxruntime-web@1.22.0-dev.20250409-89f8206ba4 JSEP/WebGPU build)
- Source: https://cdn.jsdelivr.net/npm/@huggingface/transformers@3.5.1/dist/
- License: transformers.js is Apache-2.0 (`ort/LICENSE-transformers`);
  onnxruntime-web is MIT (https://github.com/Microsoft/onnxruntime, no LICENSE
  file shipped in the package)
- SHA-256:
  - 08fb86ec433c78bfb032c5d84a68b8e8e5a8d81268fa39e24314179a5767a5b9  ort-wasm-simd-threaded.jsep.mjs
  - c46655e8a94afc45338d4cb2b840475f88e5012d524509916e505079c00bfa39  ort-wasm-simd-threaded.jsep.wasm
- Loaded via `env.backends.onnx.wasm.wasmPaths`, which the extension sets to
  `chrome.runtime.getURL("lib/vendor/ort/")` (see extension/sidepanel.js and
  extension/offscreen.js). The web app leaves the default (CDN).

Model weights (~330 MB, onnx-community/Kokoro-82M-v1.0-ONNX) are NOT vendored;
they download from Hugging Face on first use and are cached by the browser.
