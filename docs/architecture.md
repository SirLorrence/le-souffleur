# Architecture

le souffleur has one program and one helper. The Rust program does all the
work: it serves the frontend, it extracts the text, and it makes the speech.
The browser shows the text. The helper program reads your selection in other
applications.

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
        SRV --- KOK
        SRV --- KIT
        SPK -->|POST /speak| SRV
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

## The helper program

`souffleur-speak` reads the primary selection with `wl-paste`. It sends the
text to `POST /speak`. The Rust server makes one WAV for the whole text. The
program plays the WAV with `pw-play`. A second press stops the speech: the
program keeps a pid file and kills the old player. An empty selection gives
exit code 1.

## Data and storage

The program has no database. It keeps no user data on disk. The state lives in
three places only:

- The browser: the current text and the saved voice choice.
- The model cache in `~/.cache/le-souffleur/`: the model files.
- The pid file: the helper program only.

A session ends when you close the tab. The program keeps no history.

## Tests

| Suite | Command | What the tests cover |
|---|---|---|
| Rust | `cargo test` | The server, the extraction library, and the helper program logic. |
| Frontend | `node --test 'frontend/test/**/*.test.js'` | Pure logic: timing, parsing. |
