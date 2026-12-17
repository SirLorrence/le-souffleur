# Architecture

le souffleur has three programs and one helper. The browser shows the text. The
Rust server moves the data. The Python program makes the speech. The helper
program reads your selection in other applications.

## The big picture

```
browser or extension ──HTTP :8000──▶ Rust server (axum) ──HTTP :8001──▶ Python sidecar (FastAPI)
       │                                   │                                │
       │ Web Speech / WebGPU                 │  POST /speak                     │
       │ (speech stays in the browser)       │  ◀── souffleur-speak helper       │
       ▼                                   ▼        (wl-paste → pw-play)       ▼
   speakers                              speakers                      Kokoro engine (torch)
                                                                          Kitten engine (onnx, CPU)
                                                                          ElevenLabs proxy (cloud)
                                                                                │
                                                                                ▼
                                                                      Hugging Face model cache
```

The Rust server is the only program that the browser talks to. The browser never
talks to the Python sidecar. The Rust server never talks to a cloud service
except for the ElevenLabs proxy.

## The programs

| Path | Language | Job |
|---|---|---|
| `frontend/` | JavaScript (ES modules) | The reader UI. No build step and no bundler. The browser loads the files as they are. |
| `server/` | Rust (axum) | Serves the frontend files. Proxies `/extract` and `/synthesize` to the sidecar. Aggregates the engine list at `/tts/providers`. Proxies ElevenLabs at `/tts/elevenlabs`. |
| `backend/` | Python (FastAPI) | Extracts text from a page. Makes speech with Kokoro and Kitten. Routes a voice id to the right engine. |
| `extension/` | JavaScript (Manifest-V3) | The Chrome side panel. It wraps the same frontend modules. `extension/build.sh` copies the shared modules into `extension/lib/`. |
| `server/src/bin/souffleur-speak.rs` | Rust | The helper program. It reads the primary selection and plays speech. See [DAEMON.md](DAEMON.md). |

## How a page becomes speech

1. You give the program a URL or text. The frontend sends it to `POST /extract`.
2. The Rust server forwards the request to the Python sidecar.
3. The sidecar uses trafilatura for a web page and pysbd for sentence splitting.
   The sidecar returns the sentences as JSON.
4. You pick a voice. The picker stores the choice in the browser
   (`localStorage`, key `souffleur.voice`).
5. You press play. The player asks the engine for each sentence in order.
6. The engine sends the sentence text and the voice id to `POST /synthesize`.
7. The Rust server forwards the request to the sidecar.
8. The sidecar routes the voice id (see the next section). The engine returns
   samples. The sidecar encodes them as WAV bytes.
9. The frontend plays the WAV with the Web Audio API.
10. The highlighter follows the speech. Only the ElevenLabs engine returns
    word timings. All other engines return none, so the frontend spreads the
    highlight over the sentence length with the proportional schedule in
    `frontend/js/tts/timing.js`.

## Voice identity and routing

The voice id is the routing key. The picker stores the value as
`engineId:voiceId`. The frontend splits this value with `parseVoiceValue`.

The Python sidecar routes on a prefix:

- A voice id that starts with `kitten:` goes to the Kitten engine.
- Every other voice id goes to the Kokoro engine.

The Kitten voice id has the form `<key>-<language>`, for example
`kitten:eleanor-en`. The key alone is not an identity: 9 Kitten keys repeat
across languages. The language part makes the identity unique.

The Rust server and the helper program pass the voice id through verbatim. This
is why adding the Kitten engine needed no change in those two programs.

## Ports and environment variables

| Variable | Default | Meaning |
|---|---|---|
| `SOUFFLEUR_PORT` | `8000` | The port of the Rust server. |
| `SOUFFLEUR_TTS_URL` | `http://127.0.0.1:8001` | Where the Rust server finds the sidecar. |
| `SOUFFLEUR_FRONTEND` | `../frontend` | The directory of the frontend files. |
| `SOUFFLEUR_KITTEN_MODEL` | `KittenML/kitten-tts-2-mini` | The Kitten model that the sidecar loads. |
| `ELEVENLABS_API_KEY` | (none) | Your ElevenLabs key. Without it the program hides the ElevenLabs engine. |
| `ELEVENLABS_MODEL_ID` | `eleven_multilingual_v2` | The ElevenLabs model. |

`dev.sh` sets the port variables and starts both programs.

## The engines

| Engine id | Where the speech is made | Notes |
|---|---|---|
| `kokoro-server` | Python sidecar, torch | The default engine. 4 voices. |
| `kitten` | Python sidecar, onnx, CPU | 118 voices in 16 languages with the mini model. |
| `webspeech` | The operating system | Web Speech API. The voices depend on your system. |
| `kokoro-browser` | The browser, WebGPU | Kokoro runs inside Chrome or Chromium. |
| `elevenlabs` | The cloud | The key stays on the server. The key never reaches the browser. |

The frontend shows only the engines that are available. The Rust server builds
the engine list by probing: it always lists the Kokoro voices, it adds the
ElevenLabs provider when the key is set, and it live-probes the sidecar for the
Kitten voices. A probe failure means the engine is absent. The program does not
fail.

## The helper program

`souffleur-speak` reads the primary selection with `wl-paste`. It sends the text
to `POST /speak`. The sidecar makes one WAV for the whole text. The program
plays the WAV with `pw-play`. A second press stops the speech: the program keeps
a pid file and kills the old player. An empty selection gives exit code 1.

## Data and storage

The program has no database. It keeps no user data on disk. The state lives in
three places only:

- The browser: the current text and the saved voice choice.
- The Hugging Face cache: the model files.
- The pid file: the helper program only.

A session ends when you close the tab. The program keeps no history.

## Tests

| Suite | Command | What it covers |
|---|---|---|
| Python unit | `cd backend && .venv/bin/pytest` | Extraction, routing, voice ids. No model download. |
| Python integration | `cd backend && .venv/bin/pytest -m integration` | Real Kokoro and Kitten synthesis. Slow. |
| Rust | `cd server && cargo test` | The server and the helper program logic. |
| Frontend | `node --test 'frontend/test/**/*.test.js'` | Pure logic: timing, parsing. |
