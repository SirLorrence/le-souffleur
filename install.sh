#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
(cd server && cargo build --release --bin souffleur)
exec server/target/release/souffleur install