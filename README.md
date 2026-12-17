# le souffleur

le souffleur is a reader that works only on your computer. You give it a URL or
text. The program reads the text to you. The program highlights the sentence and
the word that the program reads now. Use le souffleur for long papers. One
session only. The program has no accounts and no cloud service.

## How the program works

One Rust program does all the work. It runs on port 8000. It serves the frontend
files. It extracts the text from the web page. It makes the speech with the
Kokoro engine and the Kitten engine, both in the same program. The voice you
select makes the program choose the engine. Read
[docs/architecture.md](docs/architecture.md) for the full architecture.

## Engines

The voice picker shows a group for every engine that you can use. The program
shows only the groups that are available on your computer.

- **Kokoro**: the Rust server makes the speech with the Kokoro engine, in the
  same process. This group is available when the server runs. Synthesis needs
  the Kokoro model files (see "Download the models"); without them, requests
  fail with an engine error.
- **Kitten-TTS 2**: the Rust server makes the speech with the Kitten engine, in
  the same process. This group is available when the Kitten model files are on
  your computer (see "Download the models"). Both engines run on the CPU by
  default and can use the GPU with the optional CUDA build (see "GPU"). The
  tiny Kitten models are Apache-2.0. The mini model speaks 16 languages,
  including French.
- **System voices**: your operating system makes the speech. This group is
  available in a browser when your system has a speech program. The Rust build
  bundles espeak-ng, so no system speech package is required. Word highlight
  follows the system speech.
- **Kokoro (in browser)**: the browser makes the speech with WebGPU. This group
  is available in Chrome or Chromium when WebGPU works.
- **ElevenLabs (cloud)**: a cloud service makes the speech. The program shows
  this group only when you set the `ELEVENLABS_API_KEY` environment variable.
  The key stays on the server. The key never reaches the browser.

## Environment variables

- `ELEVENLABS_API_KEY`: your ElevenLabs key. Optional. Without this variable the
  program does not show the ElevenLabs group.
- `ELEVENLABS_MODEL_ID`: the ElevenLabs model. Optional. The default is
  `eleven_multilingual_v2`.
- `SOUFFLEUR_PORT`: the port the server listens on. Optional. The default is
  `8000`.
- `SOUFFLEUR_DEVICE`: `cpu` (the default) or `cuda`. The CUDA option only
  works with the CUDA build (see "GPU"). With any other value the program
  logs a warning and uses the CPU.
- `SOUFFLEUR_FRONTEND`: the directory with the frontend files. Optional. The
  default is `../frontend`. Mainly useful in development.

The speech models live in `~/.cache/le-souffleur` and their locations are not
configurable. The server always loads the Kitten `kitten-tts-2-mini` files.

## Read the selection in any app

The `souffleur-speak` program reads the text that you highlight in any
application. See [docs/DAEMON.md](docs/DAEMON.md).

## What you must install

- A Rust toolchain ([rustup](https://rustup.rs)).
- Node.js: you need Node.js only for the frontend tests.
- wl-clipboard and PipeWire: you need these two programs only for the hotkey
  program. See [docs/DAEMON.md](docs/DAEMON.md).
- An NVIDIA GPU: this part is optional. The program works on a CPU. CPU speed is
  faster than real time.

The build bundles espeak-ng, so no system speech package is required.

### GPU (optional)

The default build is CPU-only and works everywhere; no GPU is needed. CPU speed
is faster than real time.

To enable the CUDA execution provider, install a CUDA toolkit and cuDNN 9
(Arch and CachyOS: `pacman -S cudnn`), then build with the feature and select
the device at run time:

```bash
cargo build --release --features cuda
SOUFFLEUR_DEVICE=cuda ./dev.sh
```

Two failure modes are known. If cuDNN 9 is missing, every synthesis fails with a
`libcudnn.so` error; the fix is installing cuDNN, not a code change. If free
VRAM is too small, the CUDA provider fails to allocate; the request fails with
an engine error rather than silently falling back. In both cases the server
keeps running; unset `SOUFFLEUR_DEVICE` (or set it to `cpu`) to go back to CPU.

Verified end to end on an RTX 5080 with CUDA 13 and cuDNN 9: both engines
synthesize through the CUDA provider. The GPU path is the same speed as the
CPU path within noise on this machine (both are far faster than real time); the
only win is offloading work from the CPU. Do not assume a latency improvement.

## Download the models

The Kokoro engine needs the ONNX model files. The Kitten engine needs the Kitten
model files. Download them once:

```bash
mkdir -p ~/.cache/le-souffleur/kitten-tts-2-mini/g2p && cd ~/.cache/le-souffleur
curl -LO https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/kokoro-v1.0.onnx
curl -LO https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/voices-v1.0.bin
cd kitten-tts-2-mini
base=https://huggingface.co/KittenML/kitten-tts-2-mini/resolve/main
for f in config.json vocab.json kitten_tts_2_mini.onnx g2p/cmu_misaki_us.json; do
  curl -L -o "$f" "$base/$f"
done
for lang in en de es it pt ru hi da fi ja ko nl sv sw tr fr; do
  curl -L -o "voices_$lang.npz" "$base/voices_$lang.npz"
done
```

Without these files the Kitten engine does not start and its voice group does
not appear. The Kokoro group stays visible, but synthesis fails until the
Kokoro files are downloaded.

Sizes: kokoro-v1.0.onnx is about 311 MB, voices-v1.0.bin is about 27 MB, and
the Kitten files are about 90 MB for the graph plus the voices.

The first sentence after a cold start is slow. The other sentences come fast.

## Run the program

```bash
./dev.sh        # starts the Rust server on port 8000
```

The command starts one program: the Rust server. It serves the frontend, does
the extraction, and makes the speech, all on port 8000.

Open this address in your browser: http://localhost:8000

## The Chrome extension

The extension is a Manifest-V3 side panel. The extension reads the page that you
are looking at. You do not paste text into the program. The extension talks to
the local program. You must run `./dev.sh` before you use the extension.

Copy the frontend files to the extension directory:

```bash
extension/build.sh     # copy the shared reader modules into extension/lib/
```

Do these steps in Chrome:

1. Open `chrome://extensions`.
2. Make Developer mode active.
3. Select "Load unpacked".
4. Select the `extension/` directory.
5. Select the le souffleur icon on the toolbar of a web page. The side panel
   opens.
6. Select "▶ Read this page".

If you change a frontend JavaScript file, run `extension/build.sh` again. The
extension cannot load the in-browser Kokoro engine. The extension Manifest-V3
content security policy blocks remote imports.

## Tests

Run the Rust tests (workspace: server + shared extraction library + wasm
bindings):

```bash
cargo test                                 # rust
```

Run the frontend tests:

```bash
node --test 'frontend/test/**/*.test.js'         # frontend pure logic
```

## WASM build

The article-extraction pipeline (readability + sentence segmentation) lives in
`crates/souffleur-extract` and compiles to WebAssembly, so the browser can turn
HTML into the reader's `{title, language, segments, outline}` JSON without a
server. Build the browser module with [wasm-pack](https://rustwasm.github.io/wasm-pack/):

```bash
cargo install wasm-pack                        # once
cd wasm
wasm-pack build --target web --release          # -> wasm/pkg/ for the browser
wasm-pack build --target nodejs --release       # for node
node test/smoke.mjs                              # smoke test (after the nodejs build)
```

The module exports `extract_html(html, sourceUrl)` and `extract_text(text)`,
returning the same JSON the server's `POST /extract` endpoint produces.

## Credits

- [Kokoro](https://github.com/hexgrad/kokoro): hexgrad makes this TTS program.
  The license is Apache-2.0. The model is
  [Kokoro-82M](https://huggingface.co/hexgrad/Kokoro-82M).
- [Kitten-TTS 2](https://github.com/KittenML/KittenTTS): KittenML makes this
  TTS program. The tiny models use the Apache-2.0 license. The model pages are
  on [Hugging Face](https://huggingface.co/KittenML).
- [espeak-ng](https://github.com/espeak-ng/espeak-ng): the build bundles this
  program. The license is GPL-3.0.

## License

The license is MIT. Read the [LICENSE](LICENSE) file.