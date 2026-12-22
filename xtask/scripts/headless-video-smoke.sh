#!/usr/bin/env bash
# Headless video smoke test under Xvfb (Linux; CI and cloud sessions).
# Usage: headless-video-smoke.sh <kinora binary> <test_data dir> <output dir> [extra kinora args…]
# Builds a mixed folder (photo, videos, broken video, photo), then: photo → video (plays,
# pauses, skips, mutes) → HEVC → truncated → photo → back → resize, with a screenshot per step.
# KINORA_VIDEO_BACKEND=software|window|texture picks the backend. Exits non-zero on a crash.
set -euo pipefail
BIN=$1; DATA=$2; OUT=$3; shift 3
mkdir -p "$OUT"
DIR="$OUT/media"; mkdir -p "$DIR"
cp "$DATA/images/source.png" "$DIR/a-photo.png"
cp "$DATA/videos/clip.mp4" "$DIR/b-clip.mp4"
cp "$DATA/videos/clip.srt" "$DIR/b-clip.srt"
cp "$DATA/videos/clip-hevc.mkv" "$DIR/c-hevc.mkv"
cp "$DATA/videos/truncated-clip.mp4" "$DIR/d-truncated.mp4"
cp "$DATA/images/source.png" "$DIR/e-photo.png"
DISPLAY_NUM=:${KINORA_XVFB_DISPLAY:-98}
Xvfb "$DISPLAY_NUM" -screen 0 1366x768x24 -nolisten tcp &
XVFB=$!
trap 'kill $XVFB 2>/dev/null || true' EXIT
sleep 1
export DISPLAY=$DISPLAY_NUM
export KINORA_CONFIG_DIR="$OUT/config"
"$BIN" --new-window "$@" "$DIR/a-photo.png" > "$OUT/kinora.log" 2>&1 &
APP=$!
sleep 4
shot() { import -window root "$OUT/$1.png"; }
alive() { kill -0 $APP 2>/dev/null || { echo "kinora exited early at $1"; tail -30 "$OUT/kinora.log"; exit 1; }; }
WIN=$(xdotool search --sync --name Kinora | head -1)
xdotool windowfocus --sync "$WIN" 2>/dev/null || true
xdotool windowsize "$WIN" 1366 740 || true
sleep 1
shot 0-photo; alive photo
xdotool key Right; sleep 1.5; shot 1-video; alive video
xdotool key space; sleep 0.5; shot 2-paused; alive pause
xdotool key l m; sleep 0.5; shot 3-skip-mute; alive skip
xdotool key Right; sleep 1.5; shot 4-hevc; alive hevc
xdotool key Right; sleep 1.5; shot 5-truncated; alive truncated
xdotool key Right; sleep 1.5; shot 6-photo; alive photo-again
xdotool key Left Left Left; sleep 2; shot 7-back; alive back
xdotool windowsize "$WIN" 900 600; sleep 1; shot 8-resized; alive resize
xdotool key ctrl+q; sleep 2
if kill -0 $APP 2>/dev/null; then echo "kinora did not quit on Ctrl+Q"; kill $APP; exit 1; fi
FRAMES=$(grep -c "video first frame" "$OUT/kinora.log" || true)
if [ "$FRAMES" -lt 3 ]; then echo "only $FRAMES videos showed a first frame"; tail -30 "$OUT/kinora.log"; exit 1; fi
echo "video smoke test passed ($FRAMES first frames); screenshots in $OUT"
