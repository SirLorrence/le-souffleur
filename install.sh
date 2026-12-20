#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
cargo build --release --bin souffleur
exec target/release/souffleur install "$@"