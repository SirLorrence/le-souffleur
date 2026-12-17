# le souffleur v4 — the Rust engine (drop Python)

Status: ready to execute. Created 2026-12-17. Supersedes the Python sidecar.

## Goal

The runtime has two languages: **Rust** and **JavaScript**. Rust does extraction,
G2P, ONNX inference and WAV encoding. The Python sidecar is deleted. The
frontend does not change.

Proof: the frontend, the extension and `souffleur-speak` keep working with **zero
edits**. Every HTTP route keeps its shape and every voice id keeps its name.

## Why (measured 2026-12-17)

| | Python + torch | Python + onnx | Rust + ort |
|---|---|---|---|
| venv / deps on disk | 7.5 GB | 156 MB + models | none |
| languages | 3 | 3 | **2** |
| processes | 2 | 2 | **1** |
| GPU | cu124/cu128 maze | `onnxruntime-gpu` | `ort` `cuda` feature |

Rust crates that do the Python jobs (all verified on crates.io):

| Job | Python | Rust |
|---|---|---|
| Kokoro G2P | `misaki` | `misaki-rs` 0.12.0 (`espeak` feature) |
| Page extraction | `trafilatura` | `dom_smoothie` 0.20.0 |
| ONNX inference | `onnxruntime` | `ort` 2.0.0-rc.15 (`download-binaries`) |

## Non-goals

- No frontend or extension change. No new JS.
- No change to `souffleur-speak`.
- No change to the voice ids.
- No Kitten BART G2P port (see P2). Rare English words fall back to espeak-ng.
- No GPU work before P5. CPU is the default and stays the default.

## Rules

1. Do the phases in order. Do not skip or reorder.
2. Every task ends with **Verify**: run exactly that command, compare with
   **Expected**. If it fails after ONE honest fix attempt, STOP and write
   `NOTES.md` with the phase id, the failure, what you tried, and the last 20
   lines of output. Do not guess forward.
3. No `git push`. Do not switch to or merge into `main`. Work on branch `rust`.
4. Only edit the files named in the current phase. Log every deviation in
   `NOTES.md`.
5. Contracts are fixed:
   - `POST /synthesize` body `{text, voice_id}` → `audio/wav` body.
   - `POST /speak` body `{text, voice_id}` → `audio/wav` body.
   - `POST /extract` body `{url, text, html, source_url}` → extraction JSON.
   - `GET /voices`, `GET /tts/providers`, `POST /tts/elevenlabs` unchanged.
   - Kitten voice ids stay `kitten:<key>-<lang>`.
6. Do not add a dependency that is not named in this plan.
7. **Do not stop or restart ollama or llama-server.** Another agent uses that
   GPU. Never run `ollama stop`, `pkill`, or `systemctl restart ollama`.
8. One phase per commit. Use the commit message in the plan.

## Preconditions

- Branch `rust` from `main`.
- The Python sidecar still runs on `:8001` during P0–P2. It is the reference for
  A/B comparison. Do not delete it before P4.
- Model cache: `~/.cache/le-souffleur/` (created on first use).
  - `kokoro-v1.0.onnx` (311 MB), `voices-v1.0.bin` (27 MB) from
    `https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/`
  - Kitten files from `https://huggingface.co/KittenML/kitten-tts-2-mini/resolve/main/`:
    `config.json`, `vocab.json`, `kitten_tts_2_mini.onnx`, `voices_<lang>.npz`,
    `g2p/cmu_misaki_us.json`
- Reference audio for the A/B: `/tmp/ko-probe/out_af_heart.wav` (Python
  kokoro-onnx, `af_heart`, the sentence "The quick brown fox jumps over the lazy
  dog. Pack my box with five dozen liquor jugs.").
- Already in the repo: `server/assets/kokoro_vocab.json` (114 entries, the token
  table the Kokoro graph expects).

## Fact sheet (do not re-derive these)

Kokoro graph `kokoro-v1.0.onnx`:
- inputs: `tokens` int64 `[1, seq]`, `style` float32 `[1, 256]`, `speed` float32 `[1]`
- output: `audio` float32 `[len]`
- sample rate 24000
- `voices-v1.0.bin` is a **numpy `.npz` zip** (`np.load` reads it). Keys are
  voice ids: `af_heart`, `af_bella`, `am_michael`, `bm_george`, and 50 more.
  Each value is a float32 style table indexed by token count.

Kitten graph `kitten_tts_2_mini.onnx`:
- inputs: `input_ids` int64 `[1, T]`, `style` float32 `[1, 256]`, `speed` float32 `[1]`
- outputs: waveform float32 `[len]` **and** durations int64 `[frames]`
- sample rate 24000
- `voices_<lang>.npz` rows are float32 `[510, 256]`. Use row
  `min(token_count - 1, 509)`.
- token sequence: `[0] + phoneme_ids + [10, 0]`; `10` is the end token.
  Characters that are not in `vocab.json` are dropped; `(` and `)` become `,`.
- after inference: `spf = round(len(wave) / max(sum(durations), 1))`; drop
  `(dur[0]-1)*spf` samples at the start unless this is the first chunk; drop
  `(dur[-1]-1)*spf` at the end; apply ~5 ms fades
  (`f = min(120, len/8)`).
- chunks are joined with `0.15 s` of silence.

## Phases

### P0 — spike: `ort` loads Kokoro and speaks

Goal: prove `ort` + the Kokoro graph works on this machine before any refactor.

Do:
1. `git checkout -b rust`.
2. Add to `server/Cargo.toml`:
   ```toml
   ort = { version = "2.0.0-rc.15", features = ["download-binaries", "ndarray"] }
   ndarray = "0.17"
   zip = "9"
   npyz = "0.9"
   hound = "3"
   ```
3. Add `server/src/bin/spike-kokoro.rs`: read `~/.cache/le-souffleur/kokoro-v1.0.onnx`
   and `voices-v1.0.bin` (download them with `reqwest` if missing), load the
   voice `af_heart` from the npz, tokenize a fixed short phoneme string by hand
   (any 10 ids from `server/assets/kokoro_vocab.json`), run one inference, write
   `/tmp/spike-kokoro.wav` with `hound`.
4. `cargo run --release --bin spike-kokoro`.

Verify: `ls -l /tmp/spike-kokoro.wav && file /tmp/spike-kokoro.wav`

Expected: the file exists, `file` says `RIFF ... WAVE audio, Microsoft PCM, 16
bit, mono 24000 Hz`, size > 20000 bytes.

Then: `pw-play /tmp/spike-kokoro.wav` and confirm you hear sound (not silence,
not noise).

Commit: `feat(server): ort spike — Kokoro graph runs in Rust`

### P1 — Kokoro engine in Rust

Goal: `/synthesize` with a Kokoro voice id is served by Rust, matching the Python
output.

Do:
1. Add `server/src/tts/mod.rs`, `server/src/tts/kokoro.rs`, `server/src/tts/wav.rs`.
2. `tts/mod.rs` exposes `synthesize(text: &str, voice_id: &str) -> Result<(Vec<f32>, u32), TtsError>`
   and dispatches on the `kitten:` prefix later (P2 adds that arm).
3. `kokoro.rs`: load the model once with `std::sync::OnceLock`; keep the voice
   table in memory; G2P with `misaki-rs` (add
   `misaki-rs = { version = "0.12", features = ["espeak"] }`); map phonemes through
   `server/assets/kokoro_vocab.json` (drop unknown); split into chunks of at most
   510 phonemes; run each chunk; concatenate.

   misaki-rs API (exact):
   ```rust
   use misaki_rs::{G2P, Language};
   let g2p = G2P::new(Language::EnglishUS);   // or EnglishGB for bm_george
   let (phonemes, _tokens) = g2p.g2p("Hello, world!")?;   // -> String
   ```
   It embeds the lexicons, so no model download. It is English only (US + GB),
   which matches the 4 Kokoro voices: `af_` and `am_` are US, `bm_` is GB.
   Style row for a chunk: `min(token_len, rows) - 1` of the voice table.
   Graph token sequence: `[0] + ids + [0]`.
4. Route `POST /synthesize` in `server/src/main.rs` to `tts::synthesize` for any
   voice id that has no `kitten:` prefix. Keep the current proxy to the sidecar
   behind `SOUFFLEUR_TTS_LEGACY=1` for the A/B.
5. `wav.rs`: encode `PCM_16` mono 24 kHz with `hound`.

Verify:
```bash
curl -s -X POST localhost:8000/synthesize -H 'Content-Type: application/json' \
  -d '{"text":"The quick brown fox jumps over the lazy dog. Pack my box with five dozen liquor jugs.","voice_id":"af_heart"}' \
  -o /tmp/p1.wav && file /tmp/p1.wav
```
Expected: `RIFF ... WAVE audio, Microsoft PCM, 16 bit, mono 24000 Hz`, and the
duration is within 15% of the reference `/tmp/ko-probe/out_af_heart.wav`
(`ffprobe` or `soxi` if present, else compare byte sizes roughly).

Then: `pw-play /tmp/p1.wav` and confirm the words are intelligible.

Commit: `feat(server): Kokoro engine in Rust (ort + misaki-rs)`

### P2 — Kitten engine in Rust

Goal: `/synthesize` with `kitten:camille-fr` is served by Rust.

Do:
1. Add `server/src/tts/kitten.rs`.
2. Load `config.json`, `vocab.json`, `voices_<lang>.npz` from the cache.
   Parse the voice id: strip `kitten:`, then split at the **last** `-` for the
   language. Build the voice list from `config.json` `voices` (118 entries for
   mini) as `<key>-<lang>`.
3. Phonemes: look the text up in `g2p/cmu_misaki_us.json` for English, else use
   `espeak-rs` for the language code. Filter to characters in `vocab.json`.
4. Follow the Fact sheet for tokens, style row, trim and fades.
5. Route `POST /synthesize` for `kitten:` ids to `kitten::synthesize`. Keep the
   sidecar proxy behind `SOUFFLEUR_TTS_LEGACY=1`.
6. `GET /kitten/voices` is now served by Rust from `config.json`. Keep the JSON
   shape: `[{"id","name","lang","engine"}]`.

Verify:
```bash
curl -s -X POST localhost:8000/synthesize -H 'Content-Type: application/json' \
  -d '{"text":"Bonjour, ceci est un test.","voice_id":"kitten:camille-fr"}' -o /tmp/p2.wav && file /tmp/p2.wav
curl -s localhost:8000/kitten/voices | python3 -c "import json,sys; v=json.load(sys.stdin); print(len(v), sorted({x['lang'] for x in v}))"
```
Expected: `24000 Hz` mono PCM, and `118` voices with 16 languages.

Then: `pw-play /tmp/p2.wav` and confirm French is intelligible.

Commit: `feat(server): Kitten engine in Rust`

### P3 — extraction in Rust

Goal: `/extract` is served by Rust. trafilatura is gone.

Do:
1. Add `dom_smoothie = "0.20"` and `server/src/extract.rs`.
2. Port `backend/app/extract.py` behaviour: URL fetch via `reqwest`, HTML to
   readable text, keep the same JSON shape (`title`, `markdown`, segments, and
   whatever keys the frontend reads — read `frontend/js/api.js` and
   `frontend/js/app.js` first), and the same reference-section skip rule.
3. Port `backend/app/segment.py` (`split_sentences`, `strip_citations`) to Rust.
4. Route `POST /extract` to it.

Verify:
```bash
curl -s -X POST localhost:8000/extract -H 'Content-Type: application/json' \
  -d '{"url":"https://en.wikipedia.org/wiki/Wayland_(protocol)"}' | head -c 400
```
Expected: JSON with a `title` and a non-empty body, no HTML tags in the text.

Then: open `http://localhost:8000`, paste a real article URL, and confirm the
reader shows sections and the outline works.

Commit: `feat(server): extraction in Rust (dom_smoothie)`

### P4 — cut Python out

Goal: one process. Python is deleted.

Do:
1. Set `SOUFFLEUR_TTS_LEGACY` support out: delete the proxy code and the flag.
2. Delete `backend/`.
3. Rewrite `dev.sh` to `cargo run --release --bin souffleur-server` with
   `SOUFFLEUR_FRONTEND` set.
4. Update `README.md`: remove the Python setup section, the `uv` requirement, the
   Python 3.12 note, `kittenml`, the torch lines, the integration-test command.
   Keep ASD-STE100 style. Do not use em dashes or en dashes.
5. Delete `docs/architecture.md` sections that describe the sidecar, and update
   the diagram to one process.
6. Delete the Python test suite from the README test table. Keep Rust and node
   suites.

Verify:
```bash
./dev.sh &  # or nohup
sleep 8
curl -s localhost:8000/tts/providers | python3 -m json.tool | head -20
ls backend 2>&1 | head -1
```
Expected: providers list contains `kokoro-server` and `kitten`; `ls backend` says
`No such file or directory`.

Commit: `refactor: remove the Python sidecar — one Rust binary`

### P5 — GPU as an option

Goal: CPU stays the default; GPU is a flag.

Do:
1. `server/Cargo.toml`: add `ort = { ..., features = ["download-binaries","ndarray","cuda"] }`
   behind a cargo feature named `cuda` (default off).
2. Read `SOUFFLEUR_DEVICE` (`cpu` | `cuda`). Pass the execution providers to
   every `ort` session: `["CUDAExecutionProvider","CPUExecutionProvider"]` when
   `cuda`, else `["CPUExecutionProvider"]`.
3. Document in `README.md` and `docs/DAEMON.md`:
   `cargo build --release --features cuda` and `SOUFFLEUR_DEVICE=cuda ./dev.sh`.
   Note the requirement: CUDA 12 + cuDNN 9, and that the GPU competes with
   ollama.

Verify:
```bash
cargo build --release --features cuda 2>&1 | tail -3
SOUFFLEUR_DEVICE=cuda ./dev.sh &
sleep 10
curl -s -X POST localhost:8000/synthesize -H 'Content-Type: application/json' \
  -d '{"text":"GPU test.","voice_id":"af_heart"}' -o /tmp/p5.wav && file /tmp/p5.wav
```
Expected: the build succeeds; the WAV is `24000 Hz` mono PCM. If CUDA cannot
load, the log shows the CPU fallback and the request still succeeds.

Commit: `feat(server): optional CUDA execution provider`

## Risk register

| Risk | Where | Mitigation |
|---|---|---|
| `ort` is release-candidate only | P0 | Pin `2.0.0-rc.15`. If it fails, STOP at P0 and report. |
| Kitten phonemes differ from Python | P2 | cmu dict first, espeak fallback. A/B by ear. |
| Extraction quality drops | P3 | Compare 10 real article URLs against the Python output before the commit. |
| CUDA/cuDNN absent | P5 | CPU fallback must work; the flag is opt-in. |

## Acceptance

1. `cargo test` and `node --test 'frontend/test/**/*.test.js'` pass.
2. No `backend/` directory. No Python in the tree.
3. The browser reader plays Kokoro and Kitten voices.
4. `souffleur-speak` still reads a selection with `--voice kitten:camille-fr`.
5. `git log` shows one commit per phase on branch `rust`.
6. The user confirms by ear.
