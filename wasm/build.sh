#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
wasm-pack build --target web --release
rm -rf ../frontend/vendor/souffleur-wasm
mkdir -p ../frontend/vendor
cp -r pkg ../frontend/vendor/souffleur-wasm
# wasm-pack writes a .gitignore ("*") into pkg; the vendored output is committed,
# so the nested ignore must not survive into frontend/vendor.
rm -f ../frontend/vendor/souffleur-wasm/.gitignore