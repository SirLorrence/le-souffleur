# NOTES.md — deviations and failures during plan execution

Plan: the v4 rust plan (completed, removed; see git history)

## P0 — spike: ort loads Kokoro and speaks

Deviation 1: `npyz = "0.8"` in the plan needs `features = ["npz"]` to read
`voices-v1.0.bin` (a numpy .npz zip). `NpzArchive` is only exported when that
feature is on. Cargo.toml now has `npyz = { version = "0.8", features = ["npz"] }`.

Deviation 2: the plan pinned `ndarray = "0.16"`, but ort 2.0.0-rc.15 depends on
ndarray 0.17. With 0.16 in the graph there are two incompatible ndarray
versions and `Tensor::from_array` fails to resolve (E0277, multiple crate
versions). Fixed by using `ndarray = "0.17"` so there is one ndarray in the
graph. This is the ONE honest fix attempt for P0; it resolved the build.

Note: during the P0 run (12:23:53) the plan file itself was edited externally
(not by this agent): the P0 dependency block now reads `ndarray = "0.17"`,
`zip = "9"`, `npyz = "0.9"`. server/Cargo.toml was aligned with that updated
plan (npyz 0.9.1 + zip 9.9.0); the spike re-ran with the same output
(78000 samples, peak 0.5415, no clipping), so P0 verification passes on both
sets of versions.

Deviation 3: the plan's spike step says "download them with reqwest if
missing". The model files were pre-downloaded to /tmp/ko-probe/ and copied to
~/.cache/le-souffleur/ per execution instructions, so the spike binary only
errors out with the download URL when a file is missing instead of fetching.

Result: P0 succeeded (see commit feat(server): ort spike — Kokoro graph runs in Rust).
## P1 — Kokoro engine in Rust

Deviation 1: added `server/build.rs` (not in the plan's file list). espeak-rs-sys
0.1.9 vendors espeak-ng and configures it with cmake, which auto-detects the
system `libsonic` (present on this machine via speech-dispatcher/espeak-ng) and
compiles sonic calls into `wavegen.c` — but the crate never emits
`cargo:rustc-link-lib=sonic`, so the final binary failed to link with
`undefined symbol: sonicCreateStream`. (Upstream CI machines presumably lack
libsonic, where espeak-ng's cmake FetchContent-decodes it as an object library
and linking works.) `build.rs` links `sonic`/`pcaudio` on unix when those
system libs exist, matching what cmake detected. This was the ONE honest fix
attempt for the link failure; it resolved it.

Deviation 2: the plan's fact sheet says the voice table arrays are `[rows, 256]`,
but every entry in `voices-v1.0.bin` is actually 3-D `[510, 1, 256]`. The
loader now accepts any shape and flattens trailing axes (rows = axis 0,
dim = product of the rest), so it is shape-agnostic.

Observation: misaki-rs 0.12's lib name is `misaki_rs` (crate `misaki-rs`),
and `G2P::new(lang)` is infallible (returns `Self`, not `Result`). The plan's
API sketch matches otherwise.

Result: P1 verified — /tmp/p1.wav is RIFF WAVE PCM 16-bit mono 24000 Hz,
6.08 s vs 5.59 s reference (+8.8%, within 15%), peak 0.591 / rms 0.0700
(reference 0.584 / 0.0742), no clipping; `cargo test` 8 passed; legacy proxy
(SOUFFLEUR_TTS_LEGACY=1 → :8001 sidecar) still serves /synthesize.

## P2 — Kitten engine in Rust

Deviation 1: the plan's espeak voice table says `fr -> "fr-fr"`, but
`espeak_SetVoiceByName("fr-fr")` inside the espeak-ng copy bundled in
espeak-rs-sys 0.1.9 returns an error (`Failed to set eSpeak-ng voice to:
`fr-fr``), while the system espeak-ng CLI accepts `-v fr-fr`. Plain `"fr"`
is accepted by the bundled library and produces plausible French phonemes
(`bɔ̃ʒˈuʁ...`, checked via the phoneme-probe test and pw-play exit status). The table now maps `fr -> "fr"`; every other entry of the
plan table was left as given. This was the ONE honest fix attempt; it resolved
the failure. (Plain names like `de`, `pt-br` would need the same treatment if
the bundled library rejects them — not exercised yet because their voice files
are not in the cache; see Observation 1.)

Observation 1: `~/.cache/le-souffleur/kitten-tts-2-mini/` only contains
`voices_en.npz` and `voices_fr.npz`. Requests for the other 14 languages fail
with `missing voice file: .../voices_<lang>.npz` (HTTP 502) until those files
are downloaded from the same HuggingFace repo. Not a code bug; the plan's
Preconditions list all `voices_<lang>.npz` as downloads.

Observation 2: `vocab.json` does contain `"("` (id 12) and `")"` (id 13), but
per the execution instructions `(` and `)` are mapped to the id of `,`
instead; everything else follows the plan's token rules (`[0] + ids + [10, 0]`,
510-token chunks, style row `min(token_len - 1, 509)`, duration-based trim,
f = min(120, len/8) fades, 0.15 s silence between chunks).

Result: P2 verified — /tmp/p2-fr.wav and /tmp/p2-en.wav are RIFF WAVE PCM
16-bit mono 24000 Hz; durations 2.73 s vs 2.92 s reference (-6.5%) and 3.38 s
vs 3.40 s (-0.6%); no clipped samples; `GET /kitten/voices` serves 118 voices
across 16 languages; `/speak` with `kitten:` ids is served in-process; unknown
`kitten:` voice → 422; `SOUFFLEUR_TTS_LEGACY=1` still proxies /synthesize to
the sidecar (checked on a :8010 test instance); `cargo test` 13 passed (P2 state).

Deviation 2 (found during post-commit re-verification): ort 2.0.0-rc.15 allows
only ONE `Environment` per process (`environment.rs`: the second
`ort::init().build()` returns "only one environment is allowed per process").
`kokoro.rs` and `kitten.rs` each built their own env, so whichever engine
initialized second failed every request with HTTP 502 (the P2 verification only
exercised `kitten:` voices, so this went unnoticed). Fix: a single shared
`ort_env()` in `server/src/tts/mod.rs`, used by both engines. This required a
two-line edit to `server/src/tts/kokoro.rs`, a file outside the plan's P2 edit
list — logged here first, per execution rule 4.

Observation 3 (ja routing divergence, accepted): the shipped Python frontend
(`kittenml .../phonemize_v2.py`) routes `ja` through misaki (`misaki.ja.JAG2P`),
while the P2 brief's espeak table says `ja -> "ja"`. misaki-rs 0.12 has no
Japanese `Language` variant (only `EnglishUS`, plus `EnglishGB` behind a
feature), so the Rust engine must use espeak for `ja`. No `voices_ja.npz` is in
the local cache, so no P2 parity check was possible; re-check when ja voice
files are downloaded. (`zh` is not a Kitten language at all, so the Python
frontend's zh/misaki path has no Kitten counterpart.)

## P3 — extraction in Rust (dom_smoothie + sentencex), commit 47e2c2a

P3 replaced the Python sidecar's page extraction with in-process Rust. New
files `server/src/extract.rs` + `server/src/segment.rs`; `/extract` now routes
in-process (text → html → url precedence; `url` still uses `arxiv::fetch_html`;
`SOUFFLEUR_TTS_LEGACY=1` still proxies to the sidecar). `cargo test` 24 passed.
Wikipedia A/B: same title, matching substantive section titles; Rust output is
cleaner than the trafilatura baseline (which leaked raw `|---|` table syntax as
segments). Segment counts differ (Rust 1870 vs Python 464) — expected, since
dom_smoothie + sentencex segment finer than trafilatura + pysbd.

Deviation 1 (added `clean_markdown`, not in the port spec): dom_smoothie's
`TextMode::Markdown` keeps inline images, links and HTML entities, while the
Python path's trafilatura markdown kept none of them. The reader speaks every
segment aloud, so un-cleaned output would vocalise raw URLs. `extract.rs`
therefore post-processes the markdown before segmentation: strip `![alt](url)`
images, unwrap `[text](url)` links to their text, and decode the basic HTML
entities. Only the escaped-bracket citation text (`\[1\]`) survives, and that
matches the trafilatura baseline (which also left `\[1\]`). This is an addition
beyond "port the Python logic exactly", logged per execution rule 4.

Fact correction 1 (dependency API): the P3 brief said `article.title` is a
`StrTendril`; dom_smoothie 0.20.0 actually exposes `Article.title: String` and
`Article.text_content: StrTendril`. Used the real API (`.to_string()` on the
tendril). No behavioural impact.

Observation (concurrent work, not committed here): the working tree carries an
uncommitted loudness-normalisation change in `server/src/tts/mod.rs`
(`normalize_loudness`, TARGET_RMS) made by a concurrent process during the P3
run, and a separate commit `cec7877` ("share one ORT environment between
engines") landed mid-run. Neither is part of P3; the P3 commit contains only
`Cargo.toml`, `Cargo.lock`, `main.rs`, `extract.rs`, `segment.rs`.

## P4: the Python sidecar is deleted (2026-12-17)

- The Python path is gone from the tree. `git rm -r backend` removed the
  FastAPI sidecar; the project is one Rust binary on port 8000. To recover the
  Python path, use git history: `git show <pre-P4-commit>:backend/` or check
  out the commit before the P4 deletion commit.
- `server/src/main.rs`: removed the `legacy_tts` flag, the `SOUFFLEUR_TTS_URL`
  and `SOUFFLEUR_TTS_LEGACY` env reads, `proxy_extract`, and every legacy
  branch in /extract, /synthesize, /speak. The in-process path is the only
  path. `reqwest::Client` stays: arxiv.rs (and, at the time, the then-removed
  ElevenLabs proxy) used it. (2026-12: the ElevenLabs proxy and engine have
  been removed entirely; reqwest is now used only by arxiv.rs.)
- `dev.sh` now starts only the Rust server. `.gitignore`: dropped the Python
  lines (`backend/.venv/`, `__pycache__/`, `*.pyc`, `.pytest_cache/`).
- README.md, docs/architecture.md rewritten; docs/DAEMON.md sidecar wording
  fixed. New README section "Download the models" with the exact download
  commands.
- Deviation 1: the README "Environment variables" bullet for
  `SOUFFLEUR_KITTEN_MODEL` previously said the program downloads the model on
  first use. The Rust server does not auto-download, so the bullet now points
  to the "Download the models" section instead.
- Deviation 2: the `.gitignore` removal went slightly beyond the brief: the
  `__pycache__/`, `*.pyc`, and `.pytest_cache/` lines were removed too, since
  no Python remains in the tree.
- Note: a few Rust source comments (server/src/extract.rs, segment.rs) still
  say "port of backend/app/*.py". They describe the origin of the port and are
  kept as history.
- Historical entries above this section (P2/P3 logs) and `docs/plans/` still
  mention the sidecar; they are records of past states and were left as written.
  One comment in `frontend/js/tts/kitten-server.js` also mentions the sidecar;
  the execution rules forbid changes under frontend/, so it stays.

## P5 — GPU as an optional feature (2026-12-17)

- API names that actually exist in ort 2.0.0-rc.15 (the brief's guesses differ):
  the module is `ort::ep`, not `ort::execution_providers`; the provider type is
  `ort::ep::CUDA` (not `CUDAExecutionProvider`), and `ort::ep::CPU` is also
  exported unconditionally. `CUDA::default().build()` yields an
  `ort::ep::ExecutionProviderDispatch`; `SessionBuilder::with_execution_providers`
  takes `impl AsRef<[ExecutionProviderDispatch]>`. `cargo tree -e features`
  confirmed: default build has no `cuda` feature on ort-sys; `--features cuda`
  adds it and download-binaries fetches libonnxruntime_providers_cuda.so.
- Type wrinkle: `with_execution_providers` returns `Result<_, Error<SessionBuilder>>`
  while the old chain used `Result<_, Error<()>>`, so the engine loaders were
  restructured from one `.and_then()` chain to three `map_err` steps. Behaviour
  unchanged.
- Build: default `cargo build --release` OK (CPU-only, verified via cargo tree);
  `cargo test` 24 passed / 0 failed; `cargo build --release --features cuda` OK.
- Runtime CUDA verification SKIPPED: nvidia-smi showed 15307/16303 MiB used,
  ~1 GiB free, below the 4 GiB threshold. The CUDA path must be measured on an
  idle GPU.
- Observed anyway (cuda-enabled binary, ~1 GiB free VRAM): with
  `SOUFFLEUR_DEVICE=cuda` synthesis FAILS with
  "BFCArena::AllocateRawInternal ... Failed to allocate memory ... 2097152".
  So the claim "ort falls back to CPU when the CUDA provider fails to
  initialise" is NOT true here: EP registration fails silently but session
  creation with the CUDA EP then hard-fails on OOM. README says so explicitly.
- `SOUFFLEUR_DEVICE=banana` (cuda-enabled binary): warning on stderr
  (`souffleur: warning: unknown SOUFFLEUR_DEVICE "banana"; using CPU`) and
  synthesis works on CPU. `SOUFFLEUR_DEVICE` unset on the cuda-enabled binary:
  CPU synthesis works (valid 24 kHz WAV returned).
- Housekeeping note: stale `souffleur-server` test instances that were
  listening on 8000/8001 (left over from an earlier session) were terminated
  by the P5 cleanup `pkill -f souffleur-server`. ollama (port 11434) and
  llama-server (port 42689) processes were checked and are untouched.

## WASM extraction crate (2026-12-17, branch `wasm`)

Plan: docs/plans/2026-12-17-wasm.md — executed in full. Deviations and notes:

1. The `wasm` crate exports TWO functions (`extract_html` + `extract_text`),
   where the plan's layout section said "one function". The plan's own step 5
   requires the smoke test to assert "a plain-text path works", and the server
   has a text path (pasted text wins over html in `post_extract`), so both
   entry points are exported from both the library crate and the wasm bindings.
2. `server/Cargo.lock` was deleted; the workspace lockfile is now the root
   `Cargo.lock` (committed). `.gitignore` changed `server/target/` to
   `/target/` (the workspace shares one target dir) and adds `/wasm/pkg/`.
3. `server/Cargo.toml` dropped `dom_smoothie`, `sentencex`, and `regex`
   (they moved to `crates/souffleur-extract`); it gained
   `souffleur-extract = { path = "../crates/souffleur-extract" }`.
4. `server/src/main.rs`: `mod extract; mod segment;` removed; `post_extract`
   now calls `souffleur_extract::extract_text` / `extract_html`. The library
   returns the JSON as a String; main.rs parses it back into a `serde_json`
   Value for the `Json` response, so the HTTP response bytes are unchanged
   (spot-checked text path, html path, and the 422 "Provide url, text, or
   html" error on a scratch port 8123).
5. The old combined `extract(text, html, source_url)` entry point was replaced
   by the two explicit functions (hard rule 7: minimal public API). The
   "Provide url, text, or html" guard lived in `main.rs` already and is
   untouched, so behavior is preserved.
6. Pre-existing behavior observation (NOT introduced here, preserved as is):
   dom_smoothie's Markdown mode escapes square brackets (`[12]` becomes
   `\[12\]`), so `strip_citations` does not remove citation markers that
   arrive escaped from HTML extraction. The smoke test therefore does not
   assert citation stripping on the HTML path (it does exercise the pipeline
   end to end).

Verification: `cargo test` at the workspace root — 24 tests green (6 in
souffleur-extract, 18 in server), same count as before the refactor.
`cargo build -p souffleur-wasm --target wasm32-unknown-unknown --release`
succeeds (dom_smoothie 0.20 and sentencex 0.1 both compile for wasm32; no
stubbing or forking needed). wasm-pack 0.15.2 (`cargo install wasm-pack`)
built `--target web` and `--target nodejs` into `wasm/pkg/`;
`node wasm/test/smoke.mjs` prints OK.

## T7.1 deviation (2026-12-17)
`toml = "0.8"` added to server/Cargo.toml in T7.1 (supervisor-approved): the plan's
config.rs needs it, but the plan only adds it in T7.4 Step 1. T7.4 will not re-add it.

`use souffleur_server::config;` added to server/src/main.rs in T7.1 (supervisor-approved):
cargo 1.99.1 no longer propagates server/build.rs's `cargo:rustc-link-lib=sonic/pcaudio`
to sibling bin targets when the package also has a lib target — the flags only reach the
lib unit, and propagate to a bin via rlib metadata only if the bin consumes the lib.
Without this import the bin fails to link (undefined sonic symbols). The import is unused
until T7.2; the warning is left as-is per supervisor.

## T7.2 deviation (2026-12-17)
The plan's T7.2 Step 1/2 says to replace `vec![1.0f32]` with `vec![speed]` in kokoro.rs
and kitten.rs, but that line lives inside each engine's private `run_chunk` helper, not in
`synthesize`. Minimal consequence: added a `speed: f32` parameter to `run_chunk` in both
engines and passed it from `synthesize`. Also updated the one in-file test call site
(`kokoro::synthesize("", "af_heart")` -> `("", "af_heart", 1.0)`). The unused
`use souffleur_server::config;` warning in main.rs remains as-is per the T7.1 note above.

## T7.3 deviation (2026-12-17)
`dialoguer = "0.12"` and `ksni = "0.3"` added to server/Cargo.toml in T7.3 (plan-sanctioned:
the plan's T7.3 Verify note says to do T7.4's Step 1 first if the build is needed here).
`toml = "0.8"` was already present from T7.1 — not duplicated. No `[[bin]]` sections exist in
server/Cargo.toml (cargo auto-discovers src/bin/*.rs), so none added. The copied souffleur.rs
emits 4 expected warnings (unused `MultiSelect` import; dead-code `ask_yes`/`sh`/`home`) until
T7.4 replaces the `cmd_install` stub; left as-is per "copy the plan code exactly".

## T7.5 deviation (2026-12-17)
The plan's T7.5 code block was written against a different ksni callback signature
than the pinned ksni 0.3.9 (Cargo.lock). It failed to compile with 4× E0593:
`RadioGroup.select` is `Box<dyn Fn(&mut T, usize) + Send>` (2 params, plan used 3)
and `StandardItem.activate` is `Box<dyn Fn(&mut T) + Send>` (1 param, plan used 2).
Supervisor-approved minimal fix: dropped the extra closure parameter at the 4 sites
(two `select`, two `activate`). Everything else in the file is byte-exact per the
plan. The vault plan doc was NOT edited (per supervisor instruction).

## T8.1 deviation (2026-12-17)
wasm-pack 0.15.2 writes a `.gitignore` containing `*` into `wasm/pkg/`, and that
nested ignore also applies to the copied `frontend/vendor/souffleur-wasm/` — the
vendored output (meant to be committed) was ignored, and root-level negation
patterns cannot override a nested .gitignore (verified with `git check-ignore`).
Deviation: `wasm/build.sh` gained one line after the copy —
`rm -f ../frontend/vendor/souffleur-wasm/.gitignore`. The root `.gitignore`
needed no change (`frontend/vendor/` was not previously ignored).

Observation: the plan lists the vendor output as `souffleur_wasm.js` +
`souffleur_wasm_bg.wasm`; wasm-pack also emits `package.json`,
`souffleur_wasm.d.ts`, `souffleur_wasm_bg.wasm.d.ts`. The whole `pkg/` dir is
copied per the plan's script; the extras are harmless type/package metadata.

Deviation (extension/build.sh): the plan's Step-4 snippet assumed
`mkdir -p "$LIB_DIR"` was needed; the existing script already defines `$ROOT` /
`$LIB_DIR` and creates `$LIB_DIR` via `mkdir -p "$LIB_DIR/tts"`, so only the
`cp -r` line was added, prefixed with `rm -rf "$LIB_DIR/vendor"` for idempotent
rebuilds (plain `cp -r` would nest `vendor/` inside an existing `vendor/` on the
second run).

## T8.2 deviation (2026-12-17)
The plan's T8.2 step 2 has `extension/sidepanel.js` import `extractLocal` from
`./lib/extract-wasm.js`, but neither T8.1's nor T8.2's plan steps added a
`cp` of `frontend/js/extract-wasm.js` into `extension/lib/` (T8.1 only copied
the `vendor/` dir). Without it the panel import 404s at runtime. Approved
deviation (supervisor, 2026-12-17): added
`cp "$ROOT/frontend/js/extract-wasm.js" "$LIB_DIR/"` to `extension/build.sh`,
next to the other frontend/js copies. The module's relative import
`../vendor/souffleur-wasm/souffleur_wasm.js` then resolves to the already-copied
`extension/lib/vendor/`.

## Highlight sync / speed cap 2x / ElevenLabs removal (2026-12-19)

- New endpoint `POST /synthesize-timing` (server/src/main.rs): base64 WAV plus
  per-word timings. `/synthesize` is unchanged (souffleur-speak/tray still use
  it). The web client falls back to it only when the new route is missing
  (404/405).
- Kitten timings are real: the graph emits one duration per graph token
  (frame = `[0] + ids + [END, 0]`, so `ids.len() + 3` durations; 1 unit = 600
  samples at 24 kHz). Spans map back onto words via runs of the space token
  (id 16) in the id stream; a boundary count mismatch makes the server return
  `timings: null` rather than a wrong schedule.
- Gotcha: espeak drops the space that follows clause punctuation it emits
  (e.g. `"mˈɔ̃d.səsˌi"`), which merges words and silently destroyed word-boundary
  counting. `phonemize` now splits the text at clause punctuation and
  phonemizes each clause separately, rejoining with single spaces. Do not
  "simplify" this back to one espeak call.
- Kokoro has no per-token durations in its ONNX graph; it gets a
  syllable-weighted schedule with punctuation dwell (`syllable_schedule` in
  kokoro.rs). It is an approximation, not real alignment.
- Client: engines call `/synthesize-timing` via `api.js synthesize()`;
  `timing.js` validates the array (`sanitizeTimings`); `audio-engine.js`
  drops the timings if the count doesn't match the sentence's word count and
  falls back to `proportionalSchedule`. Word highlight now tracks real audio
  time at any playback rate.
- ElevenLabs is removed entirely (frontend engine, server proxy, provider
  list, docs). Speed is capped at 2.0x everywhere (was 4.5x); CLI/tray were
  already capped at 2.0.

## CPU/GPU device switch in the tray (2026-12-19)

- New `Device` (`Cpu`/`Cuda`) in `server/src/config.rs`; persisted as
  `device = "cpu" | "cuda"` in `~/.config/souffleur/config.toml` (default
  `cpu`; missing key keeps old configs valid).
- The tray (`souffleur-tray`) has a "Device" submenu: CPU / GPU (CUDA). The
  GPU entry is disabled unless the binary is built with `--features cuda`
  (`cfg!(feature = "cuda")`, same package/features as the server). The
  selected device is written to the config; the tray poll loop re-reads the
  config like it already did for `enabled`.
- The server picks the device per synthesis: `SOUFFLEUR_DEVICE` (if set) wins,
  else the config file. Engines are no longer `OnceLock<Engine>`; they live in
  `EngineSlot<T>` (tts/mod.rs) = device-keyed `RwLock<Option<(Device, Arc<Engine>)>>`.
  A device change drops the old sessions and builds new ones with the new
  execution providers; an in-flight synthesis keeps its Arc and finishes on
  the old engine. `kitten::voices()` uses `get_cached` so listing voices
  never forces a device switch. Failed builds keep the old engine cached and
  report the error (self-heals once the cause is fixed).
- `SOUFFLEUR_DEVICE=cuda` on a non-cuda build now logs a warning and runs on
  CPU (before: same, via the `other =>` arm). `SOUFFLEUR_DEVICE` set to a
  value that is neither `cpu` nor `cuda` now falls back to the config file
  (with a warning) instead of silently forcing CPU.
- **CUDA silently fell back to CPU for months.** ort's static build dlopens
  `libonnxruntime_providers_shared.so` (then the cuda provider) from the
  **directory containing the executable** — not cwd, not LD_LIBRARY_PATH, not
  the ld cache. The ORT logger never printed the failure (no logger wired up,
  and EP registration failures are swallowed by default), so the CUDA build
  looked installed but always ran on CPU. With the .so files next to the
  binary the same build engages CUDA (~1.9 GB GPU on kokoro). Found by:
  (1) `nvidia-smi` showing no souffleur process during synthesis, (2)
  `LD_DEBUG=libs` showing zero cuda/cudnn library loads, (3) error surfaces
  only via `error_on_failure()` on the dispatch. Fix: `souffleur install`
  now copies `libonnxruntime_providers_{shared,cuda}.so` next to the binary
  (from target/release) when present, and the CUDA build probes for them at
  startup (warns + falls back to CPU if absent). Verified on this machine:
  CUDA synth OK with libs beside the binary (~1.9 GB VRAM), CPU fallback +
  warning without. Also fixed by the same work: installer's systemd unit now
  uses `%h` as WorkingDirectory and ExecStart points at ~/.local/bin instead
  of target/release, so installs no longer depend on the checkout.
- - Not verified: actual CUDA inference for the new path — engines are built
  with the same `execution_providers()` logic as before, but VRAM on this
  machine was ~full earlier (see P5), so the cuda build was only
  `cargo check --features cuda`ed, not run. GPU inference itself was last
  verified 2026-12-17 (see P5).
- Installer fixes (2026-12-20): running `./install.sh` non-interactively used
  to "succeed" while installing *nothing* — dialoguer's `interact()` fails
  without a TTY and `unwrap_or_default()` turned that into an empty
  selection, so only the installer binary itself was refreshed. Installer
  now refuses to run without a TTY unless `--yes` is passed (accepts all
  defaults: all components, current voice/speed kept, no model download),
  unknown flags are rejected, and a failed prompt exits 2 instead of
  defaulting. Also fixed: binaries and provider .so's are now installed via
  copy-to-temp + rename(2) — the old plain `fs::copy` failed silently with
  ETXTBSY when souffleur-server/souffleur-tray were running, so the install
  reported success but kept the old binaries; provider libs (dlopen'ed by
  the running server) are covered by the same fix. CUDA is auto-detected
  via nvidia-smi (`--cuda` / `--no-cuda` to override); the CUDA provider
  libs are found in ort's download cache (`~/.cache/ort.pyke.io/dfbin/...`)
  instead of only target/release, where they never land, so the
  "CUDA stays disabled" note no longer appears on every install.
- Install is now ollama-style (2026-12-20): plain `./install.sh` does a clean,
  unattended install — builds (CUDA auto-detected), stops the running
  souffleur-server, atomically replaces all binaries + provider libs, (re)writes
  the systemd unit and enables --now, restarts the tray (kill + respawn, only
  with a graphical session), re-registers the native messaging host, rebuilds
  the extension, keeps config/models/language filter. Exits 1 if the build or
  any binary copy fails; build failure aborts before anything is touched.
  `--interactive` keeps the old wizard; `--with-models` downloads all models;
  `--cuda`/`--no-cuda` override detection; the old `--yes` is accepted and
  ignored. `interactive` mode also gained the same atomic-install path.
- Install entry-point UX (2026-12-20, round 2): plain `./install.sh` in a terminal
  now runs the interactive wizard again (that's what users expect from a TTY).
  Non-TTY (scripts/CI) or `--yes` gets the unattended ollama-style clean install.
  The wizard also got: language multi-select defaults to the current
  ~/.cache/le-souffleur/languages filter instead of all-16, it restarts the
  systemd service after install (previously you kept running the old binary),
  and the tray is respawned with setsid so it survives the installer exiting
  (it was dying via SIGHUP when the session ended).
- Installer browser launch (2026-12-20): "Open chrome://extensions?" used xdg-open,
  which fails on this machine (no x-www-browser/firefox/etc. on PATH) and spewed errors.
  Now opens via probe order: $BROWSER → brave/brave-browser/google-chrome(-stable)/chromium
  on PATH → /opt/brave-bin/brave, /opt/google/chrome/google-chrome → flatpak
  (com.brave.Browser / com.google.Chrome / org.chromium.Chromium, verified installed).
  Detached (setsid, stdio null) via shared spawn_detached helper; falls back to a
  printed note if nothing is found. Verified end-to-end: opened in brave.

## 2026-12-20 — tray ↔ extension voice/speed sync
The tray/CLI own `~/.config/souffleur/config.toml`; the browser kept speed in
`chrome.storage.local["pill.speed"]` and voice in `localStorage["souffleur.voice"]`
/ `pill.voice` — the two never met. Now the server re-exposes the config file as
`GET/POST /config` (merge on write, validates speed 0.25–4.0, unknown voice ids
allowed). The shared frontend module `remote-config.js` maps between the file's
voice id (`af_heart`, `kitten:<id>`) and the UI value (`kokoro-server:af_heart`,
`kitten:<id>`); Web Speech / in-browser Kokoro voices have no server counterpart
and are never pushed — a browser-only selection is left alone by the sync
(explicit choice wins over the shared file). Direction: browser-side changes POST
(panel slider debounced 250 ms; voice select on change; pill via offscreen);
both panel and inline session poll `/config` every 2 s and apply tray changes
(never while the control is focused); the offscreen pill player also polls while
a session exists and applies speed to the live player (voice applies from the
next sentence); the tray re-reads config.toml every 200 ms as before. Trade-off:
sync rides the HTTP API — if the server is down, both sides keep their local
state and silently re-sync on the next poll.

## 2026-12-20 — extension: right-click selection read fixed; side panel removed; pill gains "page" button
The "Read this with le souffleur" right-click menu never worked: `overlaps()` in
`extension/content.js` used `compareBoundaryPoints(END_TO_START)` with `> 0` on both
sides, which is only true when both ranges end before the other begins — impossible —
so `selectionSpan()` always returned null and the panel always showed "Select some
text inside the page first." Fixed to the correct strict-overlap comparison
(`< 0 && < 0`) and E2E-verified: right-clicked selection maps to segments, playback
starts, and the pill renders the selection length (0:03).

The side panel is gone (sidepanel.html/js, inline.js, `sidePanel` permission and
`side_panel` key removed; the "Open le souffleur panel" context-menu item removed).
Its two jobs were rehomed:
- Right-click read: the context-menu handler now snapshots the selection via the
  content script, slices the segment list, and starts an offscreen session playing
  just the selection; the pill is shown with prepared=true. Flash-on-failure replaces
  the old in-panel error message.
- Clean-page read mode: the pill grew a "page" button (document icon). Clicking it
  sends `souffleur:open-page`; the service worker snapshots the tab's outerHTML into
  chrome.storage.session (8 MiB cap) and opens extension/reader.html in a new tab —
  a read-mode view of the article using the same frontend reader modules
  (extract-wasm + Reader + Player). Verified end-to-end in headless Brave: pill
  play/pause state from offscreen, button position, reader route renders 15
  sentences + outline from the live page, title set from extraction.

Verification: headless-Brave CDP harness (article page over local http.server,
an extension loaded via --load-extension, CDP for selection/pill/reader assertions).
`node --test frontend/test/*.test.js` → 28 pass. `extension/build.sh` re-run to
refresh lib/ copies. Extension version bumped to 0.7.0.
