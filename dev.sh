#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$ROOT/server"
SOUFFLEUR_FRONTEND="$ROOT/frontend" cargo run --release --bin souffleur-server