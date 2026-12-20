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
        STATE["$XDG_RUNTIME_DIR/<br/>souffleur-speak.state"]
        SRV --- KOK
        SRV --- KIT
        SPK -->|POST /speak| SRV
        SPK -->|writes buffering/speaking| STATE
        TRAY -->|polls every 200 ms| STATE
        TRAY -->|reads / writes| CFG["~/.config/souffleur/config.toml"]
        SPK -->|reads| CFG
    end

    subgraph remote["Cloud (optional)"]
        EL["ElevenLabs API"]
    end

    UI -->|"HTTP :8000<br/>/extract, /synthesize, ..."| SRV
    UI -->|"POST /tts/elevenlabs"| SRV
    SRV -->|"HTTPS (API key hidden server side)"| EL
    UI -->|"Web Speech API or<br/>WebGPU Kokoro"| BROWSER["speech stays<br/>in the browser"]
    SRV -->|loads once at first use| CACHE["~/.cache/le-souffleur<br/>model cache"]
    UI -->|reads / writes| LS["localStorage<br/>(voice choice, session)"]
```

The Rust server is the only program that the browser talks to. The server
never talks to a cloud service except for the ElevenLabs proxy. Web Speech
and the in-browser Kokoro path never leave the browser at all.

## The programs

| Path | Language | Job |
|---|---|---|
| `frontend/` | JavaScript (ES modules) | The reader UI. No build step and no bundler. The browser loads the files as they are. |
| `server/` | Rust (axum) | Serves the frontend files. Extracts text in-process. Makes speech with the Kokoro and Kitten engines in-process. Aggregates the engine list at `/tts/providers`. Proxies ElevenLabs at `/tts/elevenlabs`. |
| `extension/` | JavaScript (Manifest-V3) | The Chrome side panel. It wraps the same frontend modules. `extension/build.sh` copies the shared modules into `extension/lib/`. |
| `server/src/bin/souffleur-speak.rs` | Rust | The helper program. It reads the primary selection and plays speech. See [DAEMON.md](DAEMON.md). |
| `server/src/bin/souffleur.rs` | Rust | The `souffleur` CLI: `souffleur config` (voice/speed picker) and `souffleur install` (the install wizard). |
| `server/src/bin/souffleur-tray.rs` | Rust | The tray icon (StatusNotifierItem via ksni). Voice/speed menu, enable toggle, buffering indicator. |
| `server/src/config.rs` | Rust | Shared `~/.config/souffleur/config.toml` (`voice_id`, `speed`, `enabled`) for the CLI, daemon and tray. |
| `server/src/state.rs` | Rust | The ephemeral `$XDG_RUNTIME_DIR/souffleur-speak.state` file (`buffering` / `speaking` / absent) shared between daemon and tray. |
| `crates/souffleur-extract/`, `wasm/` | Rust | The extraction pipeline, native crate plus a wasm-pack wrapper. The vendored build lives in `frontend/vendor/souffleur-wasm/`. |

## How a page becomes speech

1. You give the program a URL or text. The frontend sends it to `POST /extract`.
2. The Rust server extracts the text in-process. It uses the dom_smoothie crate
   for the page structure and the sentencex crate for sentence splitting.
   The server returns the sentences as JSON.
3. You pick a voice. The picker stores the choice in the browser
   (`localStorage`, key `souffleur.voice`).
4. You press play. The player asks the engine for each sentence in order.
5. The frontend sends the sentence text and the voice id to `POST /synthesize`.
6. The Rust server routes the voice id in-process (see the next section). The
   engine returns samples. The server encodes them as WAV bytes.
7. The frontend plays the WAV with the Web Audio API.
8. The highlighter follows the speech. Only the ElevenLabs engine returns
   word timings. All other engines return none, so the frontend spreads the
   highlight over the sentence length with the proportional schedule in
   `frontend/js/tts/timing.js`.

## How a page becomes speech

There are two read modes in the extension:

- **Clean page** (the reader view): the extension sends the captured HTML to
  `POST /extract`; the server extracts it; the panel renders the result. If the
  server is down, the frontend falls back to the vendored WASM build
  (`frontend/vendor/souffleur-wasm/`, via `frontend/js/extract-wasm.js`) and
  extracts client-side.
- **Inline** ("Read inline" / the right-click menu): the content script
  (`extension/content.js`) builds a sentence map straight from the live DOM
  (`Intl.Segmenter`, no server round-trip) and paints the current sentence and
  word with the CSS Custom Highlight API — no nodes are inserted into the page.
  The side panel is the remote control; the page is the view. Right-click →
  "Read this with le souffleur" restricts playback to the selected range.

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
| `SOUFFLEUR_FRONTEND` | `../frontend` | The directory of the frontend files. |
| `SOUFFLEUR_DEVICE` | `cpu` | `cpu` or `cuda`. The CUDA execution provider only exists when the server is built with `--features cuda`. Without that build feature every value behaves like `cpu`. An unknown value logs a warning. |
| `ELEVENLABS_API_KEY` | (none) | Your ElevenLabs key. Without it the program hides the ElevenLabs engine. |
| `ELEVENLABS_MODEL_ID` | `eleven_multilingual_v2` | The ElevenLabs model. |

The server uses port 8000 only.

`dev.sh` starts the Rust server with the frontend directory.

## The engines

| Engine id | Where the speech is made | Notes |
|---|---|---|
| `kokoro-server` | The Rust server, in-process | The default engine. 4 voices. |
| `kitten` | The Rust server, in-process, onnx, CPU | 118 voices in 16 languages with the mini model. |
| `webspeech` | The operating system | Web Speech API. The voices depend on your system. |
| `kokoro-browser` | The browser, WebGPU | Kokoro runs inside Chrome or Chromium. |
| `elevenlabs` | The cloud | The key stays on the server. The key never reaches the browser. |

The frontend shows only the engines that are available. The Rust server builds
the engine list: it always lists the Kokoro voices, it adds the ElevenLabs
provider when the key is set, and it lists the Kitten voices from the local
model cache. An absent model cache means the Kitten engine is hidden. The
program does not fail.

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

`souffleur-speak` reads the primary selection with `wl-paste`. It reads
`~/.config/souffleur/config.toml` for the voice, the speed and the enabled
flag; `--speed`/`--voice` override it. Speed goes to the synthesizer (the
engines' `speed` tensor), not to the player. It sends the text to
`POST /speak`. The Rust server makes one WAV for the whole text. The program
plays the WAV with `pw-play`. A second press stops the speech: the program
keeps a pid file and kills the old player. An empty selection gives exit
code 1; a disabled config exits silently. While it runs it writes
`$XDG_RUNTIME_DIR/souffleur-speak.state` (`buffering`, then `speaking`); the
tray polls that file to show its state.

## Data and storage

The program has no database. It keeps no user data on disk. The state lives in
three places only:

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
