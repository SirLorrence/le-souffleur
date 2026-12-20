//! Shared pure helpers for le souffleur.
//!
//! Everything in this crate is free of I/O, async and platform APIs so it
//! compiles for both the native server and `wasm32-unknown-unknown` (see the
//! `wasm` crate). Keep it that way.

pub mod arxiv;
pub mod loudness;
pub mod timing;
pub mod wav;
pub mod words;
