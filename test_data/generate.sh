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

# Videos (tiny, 2 s, 160×90, with a 440 Hz tone): H.264/AAC MP4, HEVC MKV with an embedded
# subtitle track, an external .srt next to the MP4 (sub-auto=exact), and a truncated copy.
mkdir -p ../videos && cd ../videos
ffmpeg -v error -y -f lavfi -i "testsrc2=size=160x90:rate=25" -f lavfi -i "sine=frequency=440:sample_rate=44100" \
  -t 2 -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac -b:a 32k -movflags +faststart clip.mp4
printf '1\n00:00:00,000 --> 00:00:01,500\nHello from Kinora\n' > clip.srt
ffmpeg -v error -y -f lavfi -i "testsrc2=size=160x90:rate=25" -f lavfi -i "sine=frequency=660:sample_rate=44100" \
  -i clip.srt -t 2 -map 0:v -map 1:a -map 2:s -c:v libx265 -x265-params log-level=error -preset veryfast \
  -pix_fmt yuv420p -c:a aac -b:a 32k -c:s srt -metadata:s:a:0 language=eng clip-hevc.mkv
head -c "$(( $(stat -c %s clip.mp4) / 3 ))" clip.mp4 > truncated-clip.mp4
# The clip with a 90° display matrix (QA VID-ROTATE-ABORT: backend C aborted on these).
ffmpeg -v error -y -display_rotation 90 -i clip.mp4 -an -c copy -t 1 clip-rotated-90.mp4
