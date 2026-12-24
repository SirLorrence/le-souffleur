# Architecture

le souffleur has one program, a hotkey helper, and a tray icon. The Rust
program does all the work: it serves the frontend, it extracts the text, and
it makes the speech. The browser shows the text. The helper program reads your
selection in other applications; the tray toggles and tunes it.

The project has two languages: Rust and JavaScript.

## The big picture

```mermaid
flowchart LR
    subgraph client["Client"]
        UI["Browser or extension<br/>(reader UI)"]
    end

    subgraph local["Local machine"]
        SRV["Rust server<br/>port 8000"]
        KOK["Kokoro engine<br/>(in process)"]
        KIT["Kitten engine<br/>(in process)"]
        SPK["souffleur-speak<br/>(hotkey helper)"]
        TRAY["souffleur-tray<br/>(status icon)"]
        NHOST["souffleur-native-host<br/>(native messaging)"]
        STATE["$XDG_RUNTIME_DIR/<br/>souffleur-speak.state"]
        SRV --- KOK
        SRV --- KIT
        SPK -->|POST /speak| SRV
        SPK -->|writes buffering/speaking| STATE
        TRAY -->|polls every 200 ms| STATE
        TRAY -->|reads / writes| CFG["~/.config/souffleur/config.toml"]
        SPK -->|reads| CFG
    end

    UI -->|"HTTP :8000<br/>/extract, /synthesize, ..."| SRV
    UI -->|"native messaging<br/>ensure-server (extension only)"| NHOST
    NHOST -->|"spawns if port 8000 is free"| SRV
    UI -->|"Web Speech API or<br/>WebGPU Kokoro"| BROWSER["speech stays<br/>in the browser"]
    SRV -->|loads once at first use| CACHE["~/.cache/le-souffleur<br/>model cache"]
    UI -->|reads / writes| LS["localStorage<br/>(voice choice, session)"]
```

The Rust server is the only program that the browser talks to. The server
never talks to a cloud service; all speech is made in-process or in the
browser. Web Speech and the in-browser Kokoro path never leave the browser at
all.

## The programs

| Path | Language | Job |
|---|---|---|
| `frontend/` | JavaScript (ES modules) | The reader UI. No build step and no bundler. The browser loads the files as they are. Ships an in-browser Kitten-TTS engine (`js/tts/kitten-browser.js` + `js/tts/kitten-core.js`): ort-web + espeak-ng WASM + the misaki dictionary. The models are fetched from Hugging Face and cached. Used when no server is reachable. |
| `server/` | Rust (axum) | Serves the frontend files. Extracts text in-process. Makes speech with the Kokoro and Kitten engines in-process. Aggregates the engine list at `/tts/providers`. |
| `extension/` | JavaScript (Manifest-V3) | The Chrome extension: an on-page pill player, a read-mode tab, and a right-click menu. It wraps the same frontend modules. `extension/build.sh` copies the shared modules into `extension/lib/`. |
| `server/src/bin/souffleur-speak.rs` | Rust | The helper program. It reads the primary selection and plays speech. See [DAEMON.md](DAEMON.md). |
| `server/src/bin/souffleur.rs` | Rust | The `souffleur` CLI: `souffleur config` (voice/speed picker) and `souffleur install` (the install wizard). |
| `server/src/bin/souffleur-native-host.rs` | Rust | Native messaging host for the browser extension. `ensure-server` probes :8000 and, if nothing answers, spawns `souffleur-server` detached and waits for the port. |
| `server/src/bin/souffleur-tray.rs` | Rust | The tray icon (StatusNotifierItem via ksni). Voice/speed menu, enable toggle, buffering indicator. |
| `server/src/config.rs` | Rust | Shared `~/.config/souffleur/config.toml` (`voice_id`, `speed`, `enabled`) for the CLI, daemon and tray. |
| `server/src/state.rs` | Rust | The ephemeral `$XDG_RUNTIME_DIR/souffleur-speak.state` file (`buffering` / `speaking` / absent) shared between daemon and tray. |
| `crates/souffleur-extract/`, `crates/souffleur-shared/`, `wasm/` | Rust | `souffleur-extract` is the extraction pipeline; `souffleur-shared` holds the helpers used by both sides (syllable-weighted timing, loudness normalization, PCM16 WAV encoding, arXiv URL rewriting, token→word mapping). Both compile to wasm via the `wasm/` wasm-pack wrapper. The vendored build lives in `frontend/vendor/souffleur-wasm/`. |

## How a page becomes speech

1. You give the program a URL or text. The frontend sends it to `POST /extract`.
2. The Rust server extracts the text in-process. It uses the dom_smoothie crate
   for the page structure and the sentencex crate for sentence splitting.
   The server returns the sentences as JSON.
3. You pick a voice. The picker stores the choice in the browser
   (`localStorage`, key `souffleur.voice`).
4. You press play. The player asks the engine for each sentence in order.
5. The frontend sends the sentence text and the voice id to `POST /synthesize-timing`.
6. The Rust server routes the voice id in-process (see the next section). The
   engine returns samples plus per-word timings when they are available. The
   server encodes them as a base64 WAV and returns both as JSON.
7. The frontend plays the WAV with the Web Audio API.
8. The highlighter follows the speech. It uses the timings from the server when
   they are present: the Kitten engine returns real per-word timings derived from
   the model's per-token durations, and the Kokoro engine returns a
   syllable-weighted schedule. Otherwise (Web Speech, kokoro-browser, or an
   alignment that fails internal consistency checks) the frontend falls back to
   the proportional schedule in `frontend/js/tts/timing.js`.

## Read modes in the extension

The extension has two read modes:

- **Clean page** (the read mode): the pill's page button snapshots the tab's
  HTML into `chrome.storage.session` and opens `extension/reader.html` in a
  new tab. The reader extracts the article client-side with the vendored WASM
  build (`frontend/vendor/souffleur-wasm/`, via `frontend/js/wasm.js` and
  `frontend/js/extract-wasm.js`) and renders it with the same reader the web
  app uses. When the server is unreachable the web app falls back the same
  way; arXiv abs/pdf URLs are fetched directly from arxiv.org (CORS `*`),
  other hosts still need the server.
- **Inline** (the pill, or the right-click menu): the content script
  (`extension/content.js`) builds a sentence map straight from the live DOM
  (`Intl.Segmenter`, no server round-trip). It paints the current sentence
  and word with the CSS Custom Highlight API. No nodes are inserted into
  the page.
  The pill is the remote control; the page is the view. Right-click and
  choose "Read this with le souffleur" to read just the selected range: the
  service worker slices the mapped segments and prepares an offscreen
  session playing only those.

## How the extension finds the server

The extension does not require the server to be running beforehand. In order:

1. **Probe.** On engine discovery (and on any network failure mid-session) the
   extension probes `http://localhost:8000/tts/providers`. If it answers, the
   extension uses the server like the web app does.
2. **Auto-start.** If the probe fails, the extension calls the native
   messaging host `com.souffleur.host` (see DAEMON.md). The host probes the
   port again, spawns `souffleur-server` detached when it is free, waits until
   it answers (≤ 20 s) and replies. The extension then re-probes and proceeds
   with the server engines.
3. **In-browser fallback.** If there is no native host (not installed, or a
   non-Chrome browser), or the server still does not come up, the extension
   falls back to the in-browser Kokoro engine (WebGPU). The engine uses
   vendored code and an onnxruntime JSEP build under `frontend/vendor/`, so
   MV3's CSP is not violated. First use downloads the ~330 MB model from
   Hugging Face. If that also fails, the extension uses Web Speech.

Anything other than a network-level failure (HTTP error responses) follows
the normal error paths and does not trigger a restart attempt.

## Voice identity and routing

The voice id is the routing key. The picker stores the value as
`engineId:voiceId`. The frontend splits this value with `parseVoiceValue`.

The Rust server routes on a prefix:

- A voice id that starts with `kitten:` goes to the Kitten engine.
- Every other voice id goes to the Kokoro engine.

The Kitten voice id has the form `<key>-<language>`, for example
`kitten:eleanor-en`. The key alone is not an identity: 9 Kitten keys repeat
across languages. The language part makes the identity unique.

The helper program passes the voice id through verbatim. This is why adding the
Kitten engine needed no change in the helper program.

## Ports and environment variables

| Variable | Default | Meaning |
|---|---|---|
| `SOUFFLEUR_PORT` | `8000` | The port of the Rust server. |
| `SOUFFLEUR_SERVER_BIN` | `souffleur-server` next to `souffleur-native-host`, else PATH | The binary the native messaging host spawns. |
| `SOUFFLEUR_FRONTEND` | `../frontend` | The directory of the frontend files. |
| `SOUFFLEUR_DEVICE` | unset | Overrides the `device` key in `~/.config/souffleur/config.toml` (`cpu` or `cuda`, default `cpu`). The CUDA execution provider only exists when the server is built with `--features cuda`; without it, `cuda` logs a warning and runs on the CPU. An unknown value logs a warning and falls back to the config file. |

The `device` config key is what the tray widget's Device menu edits. It takes
effect on the next synthesis. The server caches one engine per device and
rebuilds it when the selected device changes. An in-flight synthesis keeps
its sessions and finishes on the old device. Builds without the `cuda`
feature disable the GPU option in the tray menu.

The server uses port 8000 only.

`dev.sh` starts the Rust server with the frontend directory.

## The engines

| Engine id | Where the speech is made | Notes |
|---|---|---|
| `kokoro-server` | The Rust server, in-process | The default engine. 4 voices. |
| `kitten` | The Rust server, in-process, onnx, CPU | 118 voices in 16 languages with the mini model. |
| `webspeech` | The operating system | Web Speech API. The voices depend on your system. |
| `kokoro-browser` | The browser, WebGPU | Kokoro runs inside Chrome or Chromium. Offered only when the server engines are unavailable; the extension loads it from its vendored copy (`frontend/vendor/kokoro/`). |

The frontend shows only the engines that are available. The Rust server builds
the engine list: it always lists the Kokoro voices and it lists the Kitten
voices from the local model cache. An absent model cache means the Kitten
engine is hidden. The program does not fail. If the server is unreachable
(and the extension cannot start it through the native messaging host), the
frontend substitutes the client-side engines instead: `kokoro-browser` when
WebGPU is available, plus `webspeech`.

## The audio formats

The frontend asks for FLAC when it can play it. It sends `format: flac` and
checks `canPlayType("audio/flac")`; the server returns a FLAC file with the
timings in an `X-Souffleur-Timings` header. If the browser cannot play FLAC or
the server is older, the frontend sends WAV and reads the timings from the JSON
body instead.

## The language filter

The installer (`souffleur install`, step 4) lets you keep only a subset of the
Kitten languages. It writes a small text file at `~/.cache/le-souffleur/languages`
(cache root, one code per line, `#` comments and blank lines ignored, codes
matched exactly, case sensitive). Both engines read this one path through
`tts::language_filter`, which returns `None` when the file is absent (no
filter) and `Some([])` when the file is present but empty (hide everything).

`tts::filter_allows(lang)` returns `false` when the code is not in the list,
`true` otherwise. In `tts::kitten::voices()` and `tts::kitten::synthesize()` a
language is served only when it is in Kitten's `config.json`, its
`voices_<lang>.npz` is on disk, and `filter_allows` allows it. In
`tts::kokoro::synthesize()` the call returns `UnknownVoice` when
`filter_allows("en")` is `false`. The Rust server's `voices()` returns an
empty list and marks `kokoro-server` unavailable when English is filtered, so
English also gates the English-only Kokoro engine.

The installer builds only from an internal whitelist of 16 codes. The Kitten
base files are fetched whenever at least one language is selected; the Kokoro
model is fetched only when English is selected; `voices_<lang>.npz` is fetched
for each selected code. A full selection removes the filter file; a subset
writes it; an empty selection aborts the download and writes no filter. The
installer never writes anything except the model files it was asked to
download and the filter file.

## The helper program

The helper program reads the primary selection with `wl-paste`. It reads
`~/.config/souffleur/config.toml` for the voice, the speed and the enabled
flag; `--speed`/`--voice` override it. The speed goes to the synthesizer (the
engines' `speed` tensor), not to the player. The helper sends the text to
`POST /speak`. The Rust server makes one WAV for the whole text. The program
plays the WAV with `pw-play`. A second press stops the speech: the program
keeps a pid file and kills the old player. An empty selection gives exit
code 1. A disabled config exits silently. While the program runs, it writes
`$XDG_RUNTIME_DIR/souffleur-speak.state` (`buffering`, then `speaking`). The
tray polls that file to show its state.

## Keeping the tray and the browser in sync

The tray widget and the CLI edit `~/.config/souffleur/config.toml`; the browser
extension keeps voice and speed in `localStorage` / `chrome.storage.local`. To
keep the two in lockstep, the server re-exposes the config file on HTTP:

- `GET /config` → `{voice_id, speed, enabled, device}`
- `POST /config` with `{"voice_id"?, "speed"?}` → merges into the file; the other
  keys are left untouched. Speed must be finite and within 0.25–4.0; unknown
  voice ids are allowed (they resolve at synthesis time). No auth, like the rest
  of the local server.

The browser side (`frontend/js/remote-config.js`, shared by the web app and the
extension) maps between the two voice id formats. The file stores the server
routing id (`af_heart`, `kitten:<id>`). The UI stores `<engineId>:<voiceId>`
(`kokoro-server:af_heart`). Web Speech and in-browser Kokoro voices have no
server counterpart and are never pushed; a selection of one is left alone by
the sync. Speed is engine-agnostic and always syncs.

Direction of flow:

- **Browser → tray/CLI.** User changes call `POST /config` (debounced for the
  speed slider). The tray re-reads the file every 200 ms and re-renders its
  Voice/Speed radios.
- **Tray/CLI → browser.** The reader page (and the inline session) poll
  `GET /config` every 2 s and apply changes (slider, voice picker, next
  sentences). The pill's offscreen player polls the same endpoint while any
  session exists and applies speed to the running player immediately and voice
  from the next sentence. Web Speech / in-browser Kokoro selections stay local.

The web app gets the same behavior for free (same code, same origin). If the
server is down the sync is a silent no-op: both sides keep their local state.

## Data and storage

The program has no database, and it keeps no user data on disk. The state
lives in these places only:

- The browser: the current text and the saved voice choice.
- The model cache in `~/.cache/le-souffleur/`: the model files.
- The config file `~/.config/souffleur/config.toml`: voice, speed, enabled.
- The state file `$XDG_RUNTIME_DIR/souffleur-speak.state`: the helper only;
  it disappears on logout.
- The pid file: the helper program only.

A session ends when you close the tab. The program keeps no history.

## Tests

| Suite | Command | What the tests cover |
|---|---|---|
| Rust | `cargo test` | The server, the extraction library, and the helper program logic. |
| Frontend | `node --test 'frontend/test/**/*.test.js'` | Pure logic: timing, parsing. |
