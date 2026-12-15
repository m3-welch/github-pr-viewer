#!/bin/sh
# Regenerate docs/screenshots/*.png from the built-in demo data.
# Needs: python3 with pyte and Pillow, node with Playwright (Chromium).
set -eu
cd "$(dirname "$0")/../.."
cargo build --release --locked
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
python3 scripts/screenshots/shoot.py target/release/gh-pr-viewer "$tmp"
node scripts/screenshots/render.js "$tmp"
# A 256-colour palette keeps the colours exact at a third of the size.
python3 - "$tmp" docs/screenshots <<'PY'
import os, sys
from PIL import Image
src, dst = sys.argv[1], sys.argv[2]
for f in sorted(os.listdir(src)):
    if f.endswith(".png"):
        im = Image.open(os.path.join(src, f)).convert("RGB")
        im.quantize(256, method=Image.Quantize.FASTOCTREE, dither=Image.Dither.NONE).save(
            os.path.join(dst, f), optimize=True)
        print("docs/screenshots/" + f)
PY
