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