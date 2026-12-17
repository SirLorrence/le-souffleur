# NOTES.md — deviations and failures during plan execution

Plan: docs/plans/2026-12-17-rust-engine.md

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
