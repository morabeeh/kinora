#!/usr/bin/env bash
# Regenerates the encoded fixtures in test_data/images from a synthetic source picture.
# All outputs are generated here (no third-party content) and are CC0-1.0.
# Needs: ImageMagick 6, heif-enc (libheif-examples + x265/aom plugins), cjxl, ffmpeg.
# Formats the Rust `image` crate can write (JPEG, PNG, GIF, BMP…) are generated inside
# the tests instead, so they need no committed files.
set -euo pipefail
cd "$(dirname "$0")/images"
# 96×64: blue→green gradient with a red 16×16 marker in the top-left corner.
convert -size 96x64 gradient:blue-green \
  -fill red -draw "rectangle 0,0 15,15" -depth 8 PNG24:source.png
heif-enc -q 60 -o photo.heic source.png
heif-enc -A -q 60 -o photo.avif source.png
cjxl -d 1 --quiet source.png photo.jxl
# Animated WebP and APNG: 3 frames, 32×24.
ffmpeg -v error -y -f lavfi -i "testsrc2=size=32x24:rate=5" -frames:v 3 -loop 0 anim.webp
ffmpeg -v error -y -f lavfi -i "testsrc2=size=32x24:rate=5" -frames:v 3 -plays 0 -f apng anim.png
# Truncated copies for robustness tests.
for f in photo.heic photo.avif photo.jxl anim.webp; do
  head -c "$(( $(stat -c %s "$f") / 2 ))" "$f" > "truncated-$f"
done
