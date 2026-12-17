# le souffleur v3 — Kitten-TTS 2 engine

Plan file: `/home/zro/Documents/CommonPlaceVault/Systems/le-souffleur-v3-kitten-plan.md`
In-repo home: `docs/design/plans/2026-12-17-kitten-tts-engine.md`
Repo: `/home/zro/repos/le-souffleur` · base: `main` @ `b903bd3` · branch: `kitten`
Date: 2026-12-17

## One-liner

Add Kitten-TTS 2 (tiny family, ONNX/CPU) as a fourth voice-picker engine, routed by
voice-id prefix, with zero changes to the Rust synthesis routes and zero changes to
the daemon binary.

## Established facts (probe, 2026-12-17)

- Distribution is `kittenml` (PyPI), not `kitten-tts`. Version installed: 0.9.9.
- Tiny family (class `KittenTTS2Tiny`, config type `KITTEN2_TINY`), all Apache-2.0:
  - **mini** — 89 MB on disk, 118 voice entries across 16 languages (11 en, 8 fr:
    camille, chloe, manon, louis, antoine, julien, mathis, etienne), warm 4.8x
    realtime on CPU. **Default.** NOTE: 9 voice keys (eleanor, martha, serena, iris,
    grace, edith, diana, otis, vincent) repeat across en/de/es/it/pt/ru — the key
    alone is NOT an identity, so voice ids are "<key>-<language>" (e.g. eleanor-en).
  - nano — 24 MB, 10 en voices, warm 11.4x. pico — 14 MB, 4 en voices, warm 14.1x.
- `KittenTTS(model, backend="onnx")` dispatches on config; tiny models load in ~0.2 s.
  `generate(text, voice=None, language=None, speed=1.0)` → float32 numpy @ 24 kHz.
  `voices(language=None)` → dicts with keys `key, name, description, language`.
- No word timestamps → proportional highlight fallback (same as kokoro-server engine).
- Kitten output is ~3.5x hotter than Kokoro (RMS 0.15–0.17 vs 0.047). Observe at
  acceptance; do not normalize yet.
- Dependency check done: `kittenml` keeps `torch==2.11.0+cu128` intact (needs >=2.6);
  it adds onnxruntime, torchaudio 2.11.1, and installs both `phonemizer` 3.6.0 and
  `phonemizer-fork` 3.3.2 — verified coexistence: pytest 25 pass, Kokoro synthesizes
  (RMS 0.0469), Kitten mini synthesizes en + fr.

## Architecture decisions

1. **CPU only** (`backend="onnx"`). The 5080 has ~0.7 GB free (ollama owns the rest and
   serves this assistant session); Kitten tiny does not need VRAM.
2. **Model is config, not code**: env `SOUFFLEUR_KITTEN_MODEL`, default
   `KittenML/kitten-tts-2-mini`. Switching to nano/pico is a one-env-var change; the
   voice picker adapts because voices are data-driven from the loaded model.
3. **Prefix routing**: a voice_id of the form `kitten:<key>-<lang>` selects the Kitten engine
   in the sidecar (`/synthesize` and `/synthesize_text`). Kokoro voice ids are untouched.
   This means: no new Rust synthesis routes, no `souffleur-speak` changes — the daemon
   gets Kitten voices for free via `--voice kitten:eleanor-en`.
4. **Frontend**: new `KittenServerEngine` (mirror of `kokoro-server.js`, id `kitten`)
   that sends `"kitten:" + voiceId` through the existing `synthesizeUrl`. Provider id
   `kitten` comes from Rust probing `GET /kitten/voices` on the sidecar (live, like
   elevenlabs). `extension/build.sh` copies `tts/*.js` wholesale — no change needed.
5. **Kitten full-text** (`/synthesize_text`): pass the whole text to one `generate()`
   call — Kitten chunks internally (its own GAP_S between chunks). No per-sentence loop.
6. **Unknown kitten voice → 422**, same posture as extraction errors.

## Rules

1. Work tasks in order. Each ends with Verify — run exactly the stated command, compare
   to Expected — then commit with the given message.
2. If Verify fails after ONE honest fix attempt: STOP, write `NOTES.md` (repo root) with
   task id, what failed, what was tried, last 20 lines of output. Do not guess forward.
3. Do NOT `git push`. Do NOT touch `main`. Branch: `kitten`. Push/merge only on user order.
4. Only edit files named in the current task (deviations for real bugs logged in NOTES.md).
5. Names and signatures are contracts: `synthesize(text, voice_id) -> (samples, sr)`
   mirrors `tts.synthesize`; engine `load(sentence, voiceId)` mirrors kokoro-server.
6. No new dependencies except `kittenml==0.9.9` (+ its resolved tree) in `backend/.venv`.
   Done in Phase 0.
7. Steps marked **[HUMAN]** require stopping to ask the human.
8. Small context → one phase per session; git repo state is the memory.

## Phase 0 — dependencies (DONE 2026-12-17)

- T0.1 — `uv pip install kittenml` into `backend/.venv` (pulls kittenml 0.9.9,
  onnxruntime 1.32.0, torchaudio 2.11.1, phonemizer 3.6.0, + tree; torch stays
  2.11.0+cu128).
  Verify: `cd backend && .venv/bin/pytest -q` → 25 passed, 1 deselected. Smoke: Kitten
  mini en (11 voices) + fr (8 voices) synthesize; Kokoro `af_heart` synthesizes
  (1.95 s audio, RMS 0.0469). **PASSED** — see Established facts.
  No commit (venv is not tracked; recorded here and in the daily log).

## Phase 1 — backend engine

- T1.1 — create `backend/app/kitten.py`:
  - `MODEL = os.environ.get("SOUFFLEUR_KITTEN_MODEL", "KittenML/kitten-tts-2-mini")`
  - lazy singleton `get_model()` → `KittenTTS(MODEL, backend="onnx")`
  - `UnknownVoice(Exception)`
  - `voice_language(key) -> str` (map built from `model.voices()`, all languages)
  - `list_voices() -> [{"id", "name", "lang"}]`
  - `synthesize(text, voice_id) -> (samples_float32, sample_rate)`; unknown key →
    `UnknownVoice`; passes `voice=` and resolved `language=` to `generate()`.
  Verify: `.venv/bin/pytest -q` → still green; `.venv/bin/python -c` smoke imports and
  lists voices. Commit: `feat(backend): kitten.py — lazy Kitten-TTS 2 tiny engine (cpu/onnx)`

- T1.2 — edit `backend/app/main.py`:
  - `GET /kitten/voices` → `list_voices()` (503 on load failure)
  - dispatch helper: voice_id startswith `kitten:` → strip prefix → `kitten.synthesize`,
    `UnknownVoice` → 422; otherwise → `tts.synthesize` (unchanged path)
  - used by both `/synthesize` and `/synthesize_text`; kitten text goes through as one
    `generate()` call (no sentence loop, no gap padding)
  - create `backend/tests/test_kitten.py`: monkeypatched dispatch tests (prefix routes to
    kitten, bare id routes to kokoro, unknown kitten voice → 422, `/kitten/voices` shape)
    + `@pytest.mark.integration` real en/fr synthesis.
  Verify: `.venv/bin/pytest -q` → 25 + new unit tests passed, 1 deselected.
  Commit: `feat(backend): /kitten/voices + voice-id prefix dispatch`

## Phase 2 — Rust provider advertisement

- T2.1 — edit `server/src/main.rs`: in `get_providers`, probe
  `GET {tts_url}/kitten/voices`; on success with a non-empty array push
  `Provider { id: "kitten", label: "Kitten-TTS 2 (local)", available: true, local: true,
  voices }`. Probe failure → no kitten entry (sidecar down = engine absent, same posture
  as elevenlabs). No synthesis-route changes.
  Verify: `cd server && cargo test` → green; `cargo build --release`; start stack
  (`nohup ./dev.sh >/tmp/devsh.log 2>&1 &`); `curl -s localhost:8000/tts/providers`
  shows the kitten provider with voices; `curl -s -X POST localhost:8000/synthesize
  -H 'content-type: application/json' -d '{"text":"Hi.","voice_id":"kitten:eleanor-en"}'
  --output /tmp/k.wav` → RIFF WAVE. Commit: `feat(server): advertise kitten provider`

## Phase 3 — frontend engine

- T3.1 — create `frontend/js/tts/kitten-server.js` (mirror of `kokoro-server.js`:
  id `kitten`, label `Kitten-TTS 2 (local)`, `load()` → `synthesizeUrl(sentence.text,
  "kitten:" + voiceId)`, `timings: null`); edit `frontend/js/tts/engines.js` to push
  `KittenServerEngine` when provider `kitten` is available, right after kokoro-server.
  Verify: `node --test 'frontend/test/**/*.test.js'` → 11 pass / 0 fail;
  `./extension/build.sh` → lib/tts/kitten-server.js exists.
  **[HUMAN]** browser: voice picker shows a "Kitten-TTS 2 (local)" group; play an en
  voice and an fr voice (mini); extension side panel still plays. Then commit:
  `feat(frontend): KittenServerEngine + registry`

## Phase 4 — daemon, docs, checkpoint

- T4.1 — daemon E2E, expect NO code change (prefix routing does the work):
  `printf 'Bonjour, ceci est un test.' | wl-copy`; `souffleur-speak --voice kitten:eleanor-en`
  → speaks; second press → stops; empty selection → exit 1.
  **[HUMAN]** confirm audible. Edit `docs/DAEMON.md`: document `--voice kitten:<key>`
  and the env override. Verify: daemon flow above. Commit: `docs: kitten voices for daemon`

- T4.2 — edit `README.md`: engine list gains Kitten-TTS 2 (local, CPU, Apache-2.0,
  16 languages); env table gains `SOUFFLEUR_KITTEN_MODEL`; note first-run model download
  (~91 MB for mini) and that misaki fetches `en-core-web-sm` via uv on first English
  synthesis (needs network + uv once).
  Verify: README renders, statements match code. Commit: `docs: readme — kitten engine`
  Then phase checkpoint empty commit: `chore: kitten engine live`.
  Push/merge to main: **[HUMAN]** — ask.

## Out of scope (named, not built)

- Browser WASM port of Kitten (no JS runtime exists upstream — own spike).
- The 1.7B `kitten-tts-2` flagship (Stellon non-commercial license; VRAM contention).
- GPU backend for Kitten (would fight ollama for the 5080).
- Voice cloning / reference audio; `[emotion]` tag passthrough in the UI.
- Gain normalization between Kitten (~3.5x hotter) and Kokoro — observe first.
- nano/pico as separate picker entries — the env override covers them.