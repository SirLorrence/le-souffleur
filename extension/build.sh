#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(dirname "$SCRIPT_DIR")"

LIB_DIR="$ROOT/extension/lib"
mkdir -p "$LIB_DIR/tts"

cp "$ROOT/frontend/js/api.js" "$LIB_DIR/"
cp "$ROOT/frontend/js/server-launcher.js" "$LIB_DIR/"
cp "$ROOT/frontend/js/extract-wasm.js" "$LIB_DIR/"
cp "$ROOT/frontend/js/wasm.js" "$LIB_DIR/"
# wasm.js imports ../vendor/... which is correct for frontend/js/
# (resolves to frontend/vendor/) but resolves to extension/vendor/ (missing)
# for the lib copy. Point the extension copy at lib/vendor/ instead.
sed -i 's#"\.\./vendor/souffleur-wasm/#"./vendor/souffleur-wasm/#' "$LIB_DIR/wasm.js"
cp "$ROOT/frontend/js/reader.js" "$LIB_DIR/"
cp "$ROOT/frontend/js/sync.js" "$LIB_DIR/"
cp "$ROOT/frontend/js/player.js" "$LIB_DIR/"
cp "$ROOT/frontend/js/controls.js" "$LIB_DIR/"
cp "$ROOT/frontend/js/remote-config.js" "$LIB_DIR/"
cp "$ROOT/frontend/js/app.js" "$LIB_DIR/"
cp "$ROOT/frontend/js/tts/"*.js "$LIB_DIR/tts/"
cp "$ROOT/frontend/styles.css" "$LIB_DIR/"

# Vendored wasm build (T8.1): extension pages import from their own origin,
# so they need a copy under extension/lib/. rm -rf first keeps rebuilds
# idempotent (plain `cp -r` would nest vendor/ inside an existing vendor/).
rm -rf "$LIB_DIR/vendor"
cp -r "$ROOT/frontend/vendor" "$LIB_DIR/vendor"

echo "Build done: copied files into $LIB_DIR"
