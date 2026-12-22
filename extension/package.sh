#!/usr/bin/env bash
# Package the extension directory into le-souffleur-extension-<version>.zip
# at the repo root. Run extension/build.sh first. The version comes from
# extension/manifest.json. build.sh and package.sh are excluded; everything
# else, including models/, is included.
#
# English Kitten-TTS 2 model files are downloaded from Hugging Face before
# zipping (pinned revision). Set SKIP_MODEL_DOWNLOAD=1 to skip the download
# for quick local repacks. Files already present with the right size are not
# downloaded again, but they are still packaged; on a clean checkout a SKIP
# pack contains no models/ directory.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(dirname "$SCRIPT_DIR")"

HF_REVISION="8e89ae2a718ee4bb893c67d67657e520e6112faf"
HF_BASE="https://huggingface.co/KittenML/kitten-tts-2-mini/resolve/${HF_REVISION}"
MODELS_DIR="$SCRIPT_DIR/models/kitten"

# relpath:expected size in bytes
MODELS=(
  "kitten_tts_2_mini.onnx:82711386"
  "config.json:18475"
  "vocab.json:1324"
  "g2p/cmu_misaki_us.json:3418388"
  "voices_en.npz:5747328"
)

if [ "${SKIP_MODEL_DOWNLOAD:-0}" = "1" ]; then
  echo "WARNING: SKIP_MODEL_DOWNLOAD=1 is set. Models will be MISSING from the zip." >&2
else
  for entry in "${MODELS[@]}"; do
    rel="${entry%%:*}"
    size="${entry##*:}"
    dest="$MODELS_DIR/$rel"
    if [ -f "$dest" ] && [ "$(stat -c%s "$dest")" = "$size" ]; then
      echo "models/kitten/$rel: already present ($size bytes), skipping download"
      continue
    fi
    mkdir -p "$(dirname "$dest")"
    echo "Downloading models/kitten/$rel ..."
    curl -fSL --retry 3 -o "$dest" "$HF_BASE/$rel"
    actual="$(stat -c%s "$dest")"
    if [ "$actual" != "$size" ]; then
      rm -f "$dest"
      echo "error: models/kitten/$rel is $actual bytes, expected $size bytes. Deleted the file; refusing to package a corrupt model." >&2
      exit 1
    fi
  done
fi

total=0
if [ -d "$MODELS_DIR" ]; then
  while IFS= read -r f; do
    s="$(stat -c%s "$f")"
    total=$((total + s))
    printf 'bundled: %s (%s bytes)\n' "${f#"$SCRIPT_DIR"/}" "$s"
  done < <(find "$MODELS_DIR" -type f | sort)
fi
echo "model files total: $total bytes"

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
