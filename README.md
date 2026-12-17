# le souffleur

le souffleur is a reader that works only on your computer. You give it a URL or
text. The program reads the text to you. The program highlights the sentence and
the word that the program reads now. Use le souffleur for long papers. One
session only. The program has no accounts and no cloud service.

## How the program works

The Rust server runs on port 8000. The Rust server shows the frontend files. The
Rust server sends your request to the Python program on port 8001. The Python
program extracts the text from the web page. The Python program uses trafilatura
and pysbd for this work. The Python program makes the speech with the Kokoro TTS
program or the Kitten TTS program. The voice you select makes the program choose
the engine. Read [docs/architecture.md](docs/architecture.md) for the full
architecture.

## Engines

The voice picker shows a group for every engine that you can use. The program
shows only the groups that are available on your computer.

- **Kokoro (local server)**: the Python program makes the speech on your
  computer. This group is available when the server runs.
- **Kitten-TTS 2 (local)**: the Python program makes the speech with the Kitten
  TTS program. This group is available when the server runs. The program uses
  the CPU for this engine; it does not use the GPU. The tiny Kitten models are
  Apache-2.0. The mini model speaks 16 languages, including French.
- **System voices**: your operating system makes the speech. This group is
  available in a browser when your system has a speech program. Install
  espeak-ng and speech-dispatcher if the group is empty. Word highlight follows
  the system speech.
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
- `SOUFFLEUR_KITTEN_MODEL`: the Kitten model that the program loads. Optional.
  The default is `KittenML/kitten-tts-2-mini`. The tiny family models are
  `KittenML/kitten-tts-2-pico`, `KittenML/kitten-tts-2-nano`, and
  `KittenML/kitten-tts-2-mini`. The program downloads the model the first time
  that you use a Kitten voice.

## Read the selection in any app

The `souffleur-speak` program reads the text that you highlight in any
application. See [docs/DAEMON.md](docs/DAEMON.md).

## What you must install

- [uv](https://docs.astral.sh/uv/): this program makes the Python 3.12 virtual
  environment. uv can install Python 3.12 itself.
- A Rust toolchain ([rustup](https://rustup.rs)).
- espeak-ng: the speech programs use this program to make speech.
- Node.js: you need Node.js only for the frontend tests.
- wl-clipboard and PipeWire: you need these two programs only for the hotkey
  program. See [docs/DAEMON.md](docs/DAEMON.md).
- An NVIDIA GPU: this part is optional. The program works on a CPU. CPU speed is
  faster than real time.

## Set up the Python program

The Python program must use Python 3.12. A system Python that is newer than 3.12
can lack the PyTorch and Kokoro wheels. The uv program makes the Python 3.12
virtual environment.

```bash
sudo pacman -S espeak-ng       # Arch or CachyOS
sudo apt install espeak-ng     # Debian or Ubuntu
```

Do these steps in order:

```bash
cd backend
uv venv --python 3.12 .venv
uv pip install --python .venv/bin/python torch --index-url https://download.pytorch.org/whl/cu128
uv pip install --python .venv/bin/python kokoro soundfile fastapi "uvicorn[standard]" \
    trafilatura readability-lxml lxml pysbd "transformers<5" kittenml pytest
```

Use the `cu128` torch line if you have an RTX 50-series GPU. Use the `cu124` line
if you have an older NVIDIA GPU:
`--index-url https://download.pytorch.org/whl/cu124`.
If you do not have an NVIDIA GPU, remove the `--index-url …` part from the
torch line. The program then uses the CPU build of PyTorch.

You must install a transformers version that is lower than 5. transformers
version 5 needs symbols from torch 2.7 or newer. If you use transformers 5 with
torch 2.6, the Kokoro program does not start.

The first time that you use the /synthesize function, the Kokoro program
downloads the model. The model is about 300 MB. The program puts the model in
the Hugging Face cache. The first sentence after a cold start is slow. The other
sentences come fast.

The first time that you use a Kitten voice, the program downloads the Kitten
model. The mini model is about 89 MB. The first English sentence also needs the
`en-core-web-sm` spaCy model. The misaki program gets this model with the uv
program. This step needs a network connection. Do it once.

## Run the program

```bash
./dev.sh        # starts the Python sidecar (:8001) and the Rust server (:8000)
```

The command starts the Python program on port 8001 and the Rust server on port
8000.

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

Do not run the tests with real Kokoro synthesis:

```bash
cd backend && .venv/bin/pytest                  # python (skips integration)
```

Run the tests with real synthesis. These tests are slow. The tests download the
Kokoro model and the Kitten model:

```bash
cd backend && .venv/bin/pytest -m integration   # real Kokoro and Kitten synthesis
```

Run the Rust tests:

```bash
cd server && cargo test                          # rust
```

Run the frontend tests:

```bash
node --test 'frontend/test/**/*.test.js'         # frontend pure logic
```

## Credits

- [Kokoro](https://github.com/hexgrad/kokoro): hexgrad makes this TTS program.
  The license is Apache-2.0. The model is
  [Kokoro-82M](https://huggingface.co/hexgrad/Kokoro-82M).
- [Kitten-TTS 2](https://github.com/KittenML/KittenTTS): KittenML makes this
  TTS program. The tiny models use the Apache-2.0 license. The model pages are
  on [Hugging Face](https://huggingface.co/KittenML).
- [espeak-ng](https://github.com/espeak-ng/espeak-ng): the system speech program
  uses this program. The license is GPL-3.0.

## License

The license is MIT. Read the [LICENSE](LICENSE) file.