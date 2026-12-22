<p align="center">
  <img src="docs/assets/souffleur-amber-512.png" alt="le souffleur: the lit s on amber" width="180">
</p>

# le souffleur

le souffleur is a reader that runs only on your computer. You give it a URL or
text. The program reads the text to you, and it highlights the sentence and
the word that it reads now. Use le souffleur for long papers. One session
only. The program has no accounts and no cloud service.

The server is one Rust program. It serves the frontend, extracts the text, and
makes the speech. It has no Python dependency. See
[docs/architecture.md](docs/architecture.md) for the full architecture.

## Set up

You need:

- A Rust toolchain ([rustup](https://rustup.rs)).
- Node.js: only for the frontend tests.
- wl-clipboard and PipeWire: only for the hotkey program. See
  [docs/DAEMON.md](docs/DAEMON.md).
- An NVIDIA GPU: this is optional. The program works on a CPU, faster than
  real time.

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
  Kokoro, because Kokoro is English-only. If you deselect English, the
  installer neither downloads Kokoro nor serves its voices. If you deselect
  English and keep other languages, the installer still downloads Kitten's
  base files and the selected Kitten voices.
- A subset selection writes the file with a header comment; selecting all 16
  languages removes the file (everything available again). Picking nothing
  downloads nothing and writes no filter.

The installer only uses an internal list of 16 language codes; nothing you type
reaches the file or the network.

### Install

```bash
./install.sh
```

In a terminal, `./install.sh` runs the interactive wizard (pick components,
voice, languages, autostart). With no terminal, or with `--yes`, it does a
non-interactive ollama-style clean install instead. It stops any running
`souffleur-server`, builds, and installs all binaries and the CUDA provider
libraries (auto-detected via `nvidia-smi`). It then restarts the systemd
user service, relaunches the tray, registers the native messaging host, and
rebuilds the extension. Your config, downloaded models, and language
filter are kept.

Flags:

| Flag | Effect |
| --- | --- |
| `--yes`, `-y` | Unattended clean install, even in a terminal (default when there's no TTY) |
| `--interactive`, `-i` | Force the question-and-answer wizard (needs a terminal) |
| `--with-models` | Also download the speech models for all 16 languages (~430 MB) |
| `--with-models=en,fr` | Download only the listed languages (comma-separated codes) and show only those languages |
| `--cuda` | Build with CUDA explicitly (default: auto-detect via `nvidia-smi`) |
| `--no-cuda` | Skip the CUDA build (CPU only) |

It installs the binaries in `~/.local/bin` and leaves your existing
voice/speed config alone (a default one is created on first install).

The wizard (`--interactive`, or plain `./install.sh` in a terminal) asks about:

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

For development, `./dev.sh` builds the server and starts it on port 8000.
Note that `./dev.sh` fails with "address already in use" while the systemd
user service holds port 8000. Run `systemctl --user stop souffleur-server`
first.

Open this address in your browser: http://localhost:8000

## Use the program

1. Paste a URL or text into the page. The program extracts the article.
2. Pick a voice. Each voice group is one engine; see "Engines" below.
3. Press play. The program reads the text sentence by sentence and highlights
   the sentence and the word it reads now.
4. To read text from any other application, use the `souffleur-speak` hotkey
   program. See [docs/DAEMON.md](docs/DAEMON.md).
5. The tray icon (`souffleur-tray`) shows le souffleur's state: an amber icon
   (idle outline block; buffering one breath ring; speaking two rings), or a
   red dot while disabled. Click it to toggle, or open the menu for
   the voice, the speed, or a one-off read of the current selection. The same
   settings live in `~/.config/souffleur/config.toml`; `souffleur config`
   edits them from a terminal.

### The Chrome extension

The extension is a Manifest-V3 extension. It reads the page that
you are looking at. You do not paste text into the program. The extension
prefers the local server, but does not require it. It probes
`http://localhost:8000`. If the server is down, the extension tries to
start it through a small native messaging host (see below). If that fails,
the extension falls back to the engines that run inside the browser: the
in-browser Kitten-TTS 2 engine, the in-browser Kokoro engine (WebGPU), and
finally Web Speech.

Each push to `main` that touches the extension or the frontend republishes a
GitHub release with a ready-to-load zip. To install without cloning the
repo, download `le-souffleur-extension-<version>.zip` from the
[releases page](https://github.com/SirLorrence/le-souffleur/releases), unzip
it, and use the unzipped directory in step 4 below. To build the extension
yourself instead, the build script copies the frontend modules and the
vendored WASM build into `extension/lib/`:

```bash
extension/build.sh
```

Do these steps in Chrome:

1. Open `chrome://extensions`.
2. Turn on Developer mode.
3. Select "Load unpacked".
4. Select the unzipped release directory (or `extension/` in a clone).
5. If you want the extension to start the server when it is not
   running, keep the "Native messaging host" option in `./install.sh`
   (`souffleur install`). The extension works without it. You then start
   the server yourself. The fallback is the engines that run inside the
   browser: Kitten-TTS 2 first, then Kokoro with WebGPU, then Web Speech.
6. Select the le souffleur icon on the toolbar of a web page. A small pill
   appears on the page. That pill is the player. Use it to play or pause,
   change the speed, pick a voice, or dismiss it.
7. Or right-click a selection and choose **Read this with le souffleur** to
   hear just that selection, read inline on the page.
8. To read the page away from its own styling, press the page button on the
   pill. It opens a clean read-mode tab with the pulled text, the usual
   playback controls, and follow-along highlighting.

The extension's ID is pinned by the `key` in `extension/manifest.json`, so the
native messaging host knows which extension may start the server.

The inline mode highlights the word on the live page with the CSS Custom
Highlight API; nothing is injected into the page's DOM except one `<style>`
element. Synthesis prefers the server; the article extraction itself
works offline via the vendored WASM build (`extractLocal`).

If you change a frontend JavaScript file, run `extension/build.sh` again, and
reload the extension in `chrome://extensions`. The extension ships the
in-browser Kokoro engine as a vendored copy (`frontend/vendor/kokoro/`).
The Manifest-V3 content security policy allows it (`'wasm-unsafe-eval'`) even
though remote imports are blocked. The model itself (~330 MB) downloads
from Hugging Face on first use.

On a device without the server, the release zip bundles the English
Kitten-TTS 2 model files (about 92 MB), so English voices speak on first
use with no download. Other languages fetch their small voice table (a few
MB) on first use. A source clone stays small and downloads everything on
first use from Hugging Face. A locally packaged zip made with
`extension/package.sh` includes the models too. The downloaded files are
cached in the browser. A source clone downloads about 82 MB for the ONNX
graph, about 3 MB of English pronunciation data, and about 5 MB per voice.
The Kokoro engine always downloads about 330 MB. Until a download finishes,
those voices do not speak. Clearing the browser's site data removes the
files. Nothing is uploaded; the models only travel from Hugging Face to
the browser.

## Engines

The voice picker shows one group per engine that your computer can use.
Engines that are not available are hidden.

- **Kokoro**: the server makes the speech in-process. This group is available
  when the server runs. Synthesis needs the Kokoro model files. Without them,
  requests fail with an engine error.
- **Kitten-TTS 2**: the server makes the speech in-process, on the CPU by
  default. The GPU is used only with the optional CUDA build (see below). This
  group is available when the Kitten model files are on your computer. The
  tiny Kitten models are Apache-2.0. The mini model speaks 16 languages,
  including French.
- **System voices**: your operating system makes the speech. This group is
  available in a browser. The word highlight follows the system speech.
- **Kokoro (in browser)**: the browser makes the speech with WebGPU. This
  group is available in Chrome or Chromium when WebGPU works, both in the web
  app and in the browser extension. In the extension it is a fallback when
  the server is down and cannot be started. The model downloads on first use.
- **Kitten-TTS 2 (in browser)**: the browser makes the speech on the CPU.
  This group is available in the web app and in the extension when no server
  is reachable. It does not need WebGPU. The model files download from
  Hugging Face on first use and are cached in the browser.

### GPU (optional)

The default build is CPU-only and works everywhere. CPU speed is faster than
real time.

To use the CUDA execution provider, install a CUDA toolkit and cuDNN 9
(Arch and CachyOS: `pacman -S cudnn`). Then build with the feature:

```bash
cargo build --release --features cuda
```

You can switch the device at run time. The tray icon menu has a
**Device** entry (CPU / GPU (CUDA)). No restart is needed. The choice is
written to `device` in `~/.config/souffleur/config.toml`, and the server
rebuilds its ONNX sessions on the next synthesis. The GPU entry is disabled
in builds without the `cuda` feature. You can also set the config key by hand:

```toml
device = "cuda"   # or "cpu" (the default)
```

`SOUFFLEUR_DEVICE=cuda ./dev.sh` still works too: the environment variable
overrides the config file when set.

The CUDA provider ships as two shared libraries
(`libonnxruntime_providers_shared.so`, `libonnxruntime_providers_cuda.so`)
that the server loads from the directory holding the executable. ort downloads
them into its own cache (`~/.cache/ort.pyke.io/...`), not into `target/`. The
installer finds them there (or next to the build output) and copies them next
to the installed binary when the build has CUDA enabled. CUDA is auto-detected
via `nvidia-smi` (override with `--cuda` / `--no-cuda`); without the libraries
the server logs a warning and runs on the CPU. When running from the cargo
`target/` directory (as `dev.sh` does) the
libraries are found automatically.

There are two known failure modes. If cuDNN 9 is missing, every synthesis
fails with a `libcudnn.so` error. The fix is to install cuDNN. If free VRAM
is too small, the CUDA provider fails to allocate. The request fails with
an engine error instead of falling back silently. In both cases the server
keeps running. To switch back to the CPU, use the tray Device menu, set
`device = "cpu"` in the config file, or unset `SOUFFLEUR_DEVICE`.

Verified end to end on an RTX 5080 with CUDA 13 and cuDNN 9: both engines
synthesize through the CUDA provider. On this machine the GPU path is the
same speed as the CPU path within noise. Both are far faster than real time.
The GPU does the work instead of the CPU. Do not assume a speed improvement.

### Environment variables

- `SOUFFLEUR_PORT`: the port that the server listens on. Optional. The default
  is `8000`.
- `SOUFFLEUR_DEVICE`: `cpu` (the default) or `cuda`. Overrides the `device`
  key in the config file when set (unset to let the config file decide). The
  CUDA option works only with the CUDA build; without it, `cuda` logs a
  warning and falls back to CPU. Any other value logs a warning and falls
  back to the config file.
- `SOUFFLEUR_FRONTEND`: the directory with the frontend files. Optional. The
  default is `../frontend`. Mainly useful in development.

The speech models live in `~/.cache/le-souffleur`. Their locations are not
configurable. The server always loads the Kitten `kitten-tts-2-mini` files.

## Development

See [docs/architecture.md](docs/architecture.md) for the file layout, the
request flow, and the voice-id routing rules. Markdown files in this
repo follow the writing rules in [AGENTS.md](AGENTS.md) (Simplified
Technical English style, no AI filler).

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
in `crates/souffleur-extract`; the shared timing/loudness/WAV/arXiv helpers the
server and the browser both use live in `crates/souffleur-shared`. Both compile
to WebAssembly, so the browser can turn HTML into the reader
`{title, language, segments, outline}` JSON with no server. Build the module with
[wasm-pack](https://rustwasm.github.io/wasm-pack/):

```bash
cargo install wasm-pack                        # once
cd wasm
wasm-pack build --target web --release          # -> wasm/pkg/ for the browser
wasm-pack build --target nodejs --release       # for node
node test/smoke.mjs                              # smoke test (after the nodejs build)
```

The module exports `extract_html(html, sourceUrl)` and `extract_text(text)`
(the same JSON as the server `POST /extract` endpoint), plus
`syllable_schedule`, `split_words`, `word_map`, `word_spans_to_timings`,
`normalize_loudness`, `encode_pcm16_wav`, `arxiv_html_url` and
`arxiv_candidates` for the shared server/browser helpers.

`wasm/build.sh` rebuilds the crate and vendors the output into
`frontend/vendor/souffleur-wasm/`. `extension/build.sh` copies it into the
extension. The frontend loads the module through `frontend/js/wasm.js`
(`initWasm`). Extraction goes through `frontend/js/extract-wasm.js`
(`extractLocal`). The reader's fallback highlight schedule uses the same
syllable-weighted `syllable_schedule` as the server; previously the browser
had a separate, character-count-based fallback. When the server is
unreachable, the web app falls back to the module. Pasted text and HTML are
extracted client-side. arXiv abs/pdf URLs are fetched directly from
arxiv.org (it sends `Access-Control-Allow-Origin: *`). Other hosts still
need the server. The vendored build is committed, so you only need
wasm-pack when extraction or the shared helpers change.

### In-browser Kitten-TTS (experimental)

When no le souffleur server is reachable, the web app and the extension can
synthesize with Kitten-TTS 2 entirely in the browser: the ONNX graph runs
through the vendored [onnxruntime-web](frontend/vendor/ort-web/). English
phonemes come from the misaki dictionary. Other languages come from
a vendored espeak-ng WASM build. Voice style tables come from
`voices_<lang>.npz`. Everything is cached in the browser Cache API after
first use. See `frontend/vendor/README.md` for provenance and licenses
(espeak-ng is GPL-3.0+). The in-browser path activates automatically when no
server is reachable. No flag is needed.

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
