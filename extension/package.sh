#!/usr/bin/env bash
# Package the extension directory into le-souffleur-extension-<version>.zip
# at the repo root. Run extension/build.sh first. The version comes from
# extension/manifest.json. build.sh is excluded; everything else is included.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(dirname "$SCRIPT_DIR")"

python3 - "$SCRIPT_DIR" "$ROOT" <<'EOF'
import json
import os
import sys
import zipfile

ext_dir, root = sys.argv[1], sys.argv[2]
with open(os.path.join(ext_dir, "manifest.json"), encoding="utf-8") as f:
    version = json.load(f)["version"]

out = os.path.join(root, f"le-souffleur-extension-{version}.zip")
if os.path.exists(out):
    os.remove(out)

with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as zf:
    for dirpath, dirnames, filenames in os.walk(ext_dir):
        for name in filenames:
            if name == "build.sh" or name == "package.sh":
                continue
            full = os.path.join(dirpath, name)
            arc = os.path.relpath(full, ext_dir)
            zf.write(full, arc)
print(out)
EOF
