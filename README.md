# le souffleur

le souffleur is a reader that works only on your computer. You give it a URL or
text. The program reads the text to you. The program highlights the sentence and
the word that the program reads now. Use le souffleur for long papers. One
session only. The program has no accounts and no cloud service.

The server is one Rust program. It serves the frontend, extracts the text, and
makes the speech. It has no Python dependency. See
[docs/architecture.md](docs/architecture.md) for the full architecture.

## Set up

You need:

- A Rust toolchain ([rustup](https://rustup.rs)).
- Node.js: only for the frontend tests.
- wl-clipboard and PipeWire: only for the hotkey program. See
  [docs/DAEMON.md](docs/DAEMON.md).
- An NVIDIA GPU: this is optional. The program works on a CPU. CPU speed is
  faster than real time.

The build bundles espeak-ng, so no system speech package is required.

### Download the models

The Kokoro engine needs the ONNX model files. The Kitten engine needs the
Kitten model files. Download them once:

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

Without these files, the Kitten voice group does not appear, and Kokoro
synthesis fails with an engine error.

Sizes: `kokoro-v1.0.onnx` is about 311 MB. `voices-v1.0.bin` is about 27 MB.
The Kitten files are about 90 MB for the graph plus the voices.

The first sentence after a cold start is slow. The other sentences are fast.

### Filtering by language

If you do not want every language, the installer (step 4 of *Install* below)
lets you pick which languages to keep. Unselected languages are hidden from
every voice list, and the engines refuse to synthesize them. The installer
writes a small filter file:

- The filter is one language code per line at `~/.cache/le-souffleur/languages`
  (`#` comments and blank lines are ignored; codes match exactly, case
  sensitive). Both engines read this one path.
- A language is served only if it is in Kitten's `config.json`, its
  `voices_<lang>.npz` is on disk, and the filter allows it. English also gates
  Kokoro, because Kokoro is English-only: deselect English and the installer
  neither downloads Kokoro nor serves its voices; deselecting English while
  keeping other languages still downloads Kitten's base files and the selected
  Kitten voices.
- A subset selection writes the file with a header comment; selecting all 16
  languages removes the file (everything available again). Picking nothing
  downloads nothing and writes no filter.

The installer only uses an internal list of 16 language codes; nothing you type
reaches the file or the network.

### Install

```bash
./install.sh
```

The installer asks what you want:

- the Rust server (extraction + Kokoro + Kitten in-process),
- `souffleur-speak`, the hotkey helper that reads the current selection,
- `souffleur-tray`, a tray icon for voice, speed and on/off,
- the browser extension build,
- an optional model download, which asks which languages to keep, and
- an optional systemd user service so the server starts at login.

When you choose to download models, the installer lists 16 languages and lets
you pick a subset (English is marked as also covering Kokoro). Unselected
languages are hidden everywhere and their files are not downloaded. See the
*Filtering by language* section above.

It installs the binaries in `~/.local/bin` and saves your default voice and
speed to `~/.config/souffleur/config.toml`.

For development, `./dev.sh` builds the server and starts it on port 8000. Note
that `./dev.sh` fails with "address already in use" while the systemd user
service holds port 8000; run `systemctl --user stop souffleur-server` first.

Open this address in your browser: http://localhost:8000

## Use the program

1. Paste a URL or text into the page. The program extracts the article.
2. Pick a voice. Each voice group is one engine; see "Engines" below.
3. Press play. The program reads the text sentence by sentence and highlights
   the sentence and the word it reads now.
4. To read text from any other application, use the `souffleur-speak` hotkey
   program. See [docs/DAEMON.md](docs/DAEMON.md).
5. The tray icon (`souffleur-tray`) shows whether le souffleur is enabled
   (green dot) or disabled (red dot). Click it to toggle, or open the menu for
   the voice, the speed, or a one-off read of the current selection. The same
   settings live in `~/.config/souffleur/config.toml`; `souffleur config`
   edits them from a terminal.

### The Chrome extension

The extension is a Manifest-V3 side panel. The extension reads the page that
you are looking at. You do not paste text into the program. The extension
talks to the local program, so the server must be running
(`./dev.sh` or the systemd user service).

The build script copies the frontend modules and the vendored WASM build into
`extension/lib/`:

```bash
extension/build.sh
```

Do these steps in Chrome:

1. Open `chrome://extensions`.
2. Make Developer mode active.
3. Select "Load unpacked".
4. Select the `extension/` directory.
5. Select the le souffleur icon on the toolbar of a web page. The side panel
   opens.
6. Select "▶ Read inline" to hear the page aloud with the current sentence
   and word highlighted on the page itself, or "Clean page" for the plain
   reader view.
7. Or right-click a selection and choose **Read this with le souffleur** to
   hear just that selection. The panel opens and reads it inline.

The inline mode highlights the word on the live page with the CSS Custom
Highlight API; nothing is injected into the page's DOM except one `<style>`
element. Synthesis still needs the server; the article extraction itself
works offline via the vendored WASM build (`extractLocal`).

If you change a frontend JavaScript file, run `extension/build.sh` again, and
reload the extension in `chrome://extensions`. The
extension cannot load the in-browser Kokoro engine. The Manifest-V3 content
security policy blocks remote imports.

## Engines

The voice picker shows a group for every engine that your computer can use.
The program shows only the groups that are available.

- **Kokoro**: the server makes the speech in-process. This group is available
  when the server runs. Synthesis needs the Kokoro model files. Without them,
  requests fail with an engine error.
- **Kitten-TTS 2**: the server makes the speech in-process, on the CPU by
  default. The GPU is used only with the optional CUDA build (see below). This
  group is available when the Kitten model files are on your computer. The
  tiny Kitten models are Apache-2.0. The mini model speaks 16 languages,
  including French.
- **System voices**: your operating system makes the speech. This group is
  available in a browser. Word highlight follows the system speech.
- **Kokoro (in browser)**: the browser makes the speech with WebGPU. This
  group is available in Chrome or Chromium when WebGPU works.
- **ElevenLabs (cloud)**: a cloud service makes the speech. The program shows
  this group only when you set the `ELEVENLABS_API_KEY` environment variable.
  The key stays on the server. The key never reaches the browser.

### GPU (optional)

The default build is CPU-only and works everywhere. CPU speed is faster than
real time.

To enable the CUDA execution provider, install a CUDA toolkit and cuDNN 9
(Arch and CachyOS: `pacman -S cudnn`), then build with the feature and select
the device at run time:

```bash
cargo build --release --features cuda
SOUFFLEUR_DEVICE=cuda ./dev.sh
```

Two failure modes are known. If cuDNN 9 is missing, every synthesis fails with
a `libcudnn.so` error; the fix is installing cuDNN, not a code change. If free
VRAM is too small, the CUDA provider fails to allocate; the request fails with
an engine error rather than silently falling back. In both cases the server
keeps running. Unset `SOUFFLEUR_DEVICE` (or set it to `cpu`) to go back to the
CPU.

Verified end to end on an RTX 5080 with CUDA 13 and cuDNN 9: both engines
synthesize through the CUDA provider. The GPU path is the same speed as the
CPU path within noise on this machine (both are far faster than real time).
The only win is that the GPU does the work, not the CPU. Do not assume a
speed improvement.

### Environment variables

- `ELEVENLABS_API_KEY`: your ElevenLabs key. Optional. Without this variable,
  the program does not show the ElevenLabs group.
- `ELEVENLABS_MODEL_ID`: the ElevenLabs model. Optional. The default is
  `eleven_multilingual_v2`.
- `SOUFFLEUR_PORT`: the port that the server listens on. Optional. The default
  is `8000`.
- `SOUFFLEUR_DEVICE`: `cpu` (the default) or `cuda`. The CUDA option works
  only with the CUDA build. Any other value logs a warning and uses the CPU.
- `SOUFFLEUR_FRONTEND`: the directory with the frontend files. Optional. The
  default is `../frontend`. Mainly useful in development.

The speech models live in `~/.cache/le-souffleur`. Their locations are not
configurable. The server always loads the Kitten `kitten-tts-2-mini` files.

## Development

See [docs/architecture.md](docs/architecture.md) for the file layout, the
request flow, and the voice-id routing rules.

Run the Rust tests (workspace: server, the shared extraction library, and the
WASM bindings):

```bash
cargo test
```

Run the frontend tests:

```bash
node --test 'frontend/test/**/*.test.js'
```

### WASM build

The article-extraction pipeline (readability plus sentence segmentation) lives
in `crates/souffleur-extract`. It compiles to WebAssembly, so the browser can
turn HTML into the reader `{title, language, segments, outline}` JSON with no
server. Build the module with
[wasm-pack](https://rustwasm.github.io/wasm-pack/):

```bash
cargo install wasm-pack                        # once
cd wasm
wasm-pack build --target web --release          # -> wasm/pkg/ for the browser
wasm-pack build --target nodejs --release       # for node
node test/smoke.mjs                              # smoke test (after the nodejs build)
```

The module exports `extract_html(html, sourceUrl)` and `extract_text(text)`.
It returns the same JSON as the server `POST /extract` endpoint.

`wasm/build.sh` rebuilds the crate and vendors the output into
`frontend/vendor/souffleur-wasm/`. `extension/build.sh` copies it into the
extension. The frontend loads it through `frontend/js/extract-wasm.js`
(`extractLocal`): the extension extracts the article client-side, and the web
app falls back to it when the server is unreachable (text/HTML input only;
fetching a URL still needs the server). The vendored build is committed, so
you only need wasm-pack when extraction itself changes.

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
