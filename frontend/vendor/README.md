# Vendored browser dependencies

These files let the extension (MV3, no CDN access) run Kokoro TTS in the page
when the local le souffleur server is unavailable. They are copied into
`extension/lib/vendor/` by `extension/build.sh`. The web app does NOT use
these; it imports kokoro-js from a CDN via the import map in `frontend/index.html`.

## kokoro/kokoro.web.js

- Package: kokoro-js@1.2.1 (https://www.npmjs.com/package/kokoro-js)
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
  `chrome.runtime.getURL("lib/vendor/ort/")` (see extension/reader.js and
  extension/offscreen.js). The web app leaves the default (CDN).

Model weights (~330 MB, onnx-community/Kokoro-82M-v1.0-ONNX) are NOT vendored;
they download from Hugging Face on first use and are cached by the browser.

## ort-web/ (onnxruntime-web@1.22.0)

- Package: onnxruntime-web@1.22.0 (https://www.npmjs.com/package/onnxruntime-web)
- Source: https://registry.npmjs.org/onnxruntime-web/-/onnxruntime-web-1.22.0.tgz (dist/ort.webgpu.min.mjs, dist/ort-wasm-simd-threaded.jsep.{mjs,wasm})
- License: MIT (see `ort-web/package.json`)
- Used ONLY by the in-browser Kitten-TTS engine (`js/tts/kitten-browser.js`);
  the Kokoro path uses the transformers-bundled ort under `ort/` above.
- Exports both WebGPU and WASM EPs; the engine picks `webgpu` when available
  and falls back to `wasm`. `ort.env.wasm.wasmPaths` points at this directory.

## espeak-ng/ (espeak-ng-emscripten@0.3.5)

- Package: @echogarden/espeak-ng-emscripten@0.3.5 (https://www.npmjs.com/package/@echogarden/espeak-ng-emscripten)
- Source: https://registry.npmjs.org/@echogarden/espeak-ng-emscripten/-/espeak-ng-emscripten-0.3.5.tgz
- License: GPL-3.0+ (see `espeak-ng/COPYING`). espeak-ng is invoked at
  arm's length as the G2P for the Kitten voices; keep the COPYING file intact.
- wasm2js build: no separate .wasm file; runs as plain JS (fine under MV3 CSP).
- 24 MB of phoneme/dictionary data (`espeak-ng.data`). Loaded lazily on first
  synthesis, only when a Kitten voice is used.

## fflate.mjs

- Package: fflate@0.8.4 (https://www.npmjs.com/package/fflate)
- Source: https://registry.npmjs.org/fflate/-/fflate-0.8.4.tgz (esm build)
- License: MIT (see `fflate.LICENSE`)
- Used to unzip `voices_<lang>.npz` (voice style tables) at runtime.

## Models (Kitten-TTS 2 mini)

Model weights are NOT vendored. On first use the browser downloads them from
https://huggingface.co/KittenML/kitten-tts-2-mini (the same repo the server-side
installer uses). It downloads `kitten_tts_2_mini.onnx` (~82 MB), `config.json`,
`vocab.json`, `g2p/cmu_misaki_us.json` (~3 MB, English only) and
`voices_<lang>.npz` per language used (~1-7 MB). Downloads are cached in the
browser Cache API (`souffleur-kitten-v1`).
