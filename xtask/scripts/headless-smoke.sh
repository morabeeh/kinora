#!/usr/bin/env bash
# Headless smoke test of the real app under Xvfb (Linux; CI and cloud sessions).
# Usage: headless-smoke.sh <kinora binary> <folder with test images> <output dir> [extra kinora args…]
# Opens the first image, flicks through the folder with the arrow keys, zooms, and saves a
# screenshot after each step. Exits non-zero if the app crashes or exits early.
set -euo pipefail
BIN=$1; DIR=$2; OUT=$3; shift 3
mkdir -p "$OUT"
DISPLAY_NUM=:${KINORA_XVFB_DISPLAY:-99}
Xvfb "$DISPLAY_NUM" -screen 0 1366x768x24 -nolisten tcp &
XVFB=$!
trap 'kill $XVFB 2>/dev/null || true' EXIT
sleep 1
export DISPLAY=$DISPLAY_NUM
export KINORA_CONFIG_DIR="$OUT/config"
FIRST=$(find "$DIR" -maxdepth 1 -type f | sort | head -1)
"$BIN" --new-window "$@" "$FIRST" > "$OUT/kinora.log" 2>&1 &
APP=$!
sleep 4
shot() { import -window root "$OUT/$1.png"; }
alive() { kill -0 $APP 2>/dev/null || { echo "kinora exited early"; cat "$OUT/kinora.log"; exit 1; }; }
WIN=$(xdotool search --sync --name Kinora | head -1)
xdotool windowfocus --sync "$WIN" 2>/dev/null || true
xdotool windowsize "$WIN" 1366 740 || true
sleep 1
shot 00-first; alive
COUNT=$(find "$DIR" -maxdepth 1 -type f | wc -l)
for i in $(seq 1 "$COUNT"); do
  xdotool key Right; sleep 1.2; alive
  shot "$(printf '%02d' "$i")-next"
done
xdotool key Home; sleep 1.5
xdotool key plus plus plus; sleep 1; shot zoom-in; alive
xdotool key ctrl+1; sleep 1.5; shot zoom-100; alive
xdotool key Down Down; sleep 0.5; shot pan; alive
xdotool key ctrl+0; sleep 0.5; xdotool key r; sleep 1; shot rotated; alive
xdotool key ctrl+q; sleep 1
if kill -0 $APP 2>/dev/null; then echo "kinora did not quit on Ctrl+Q"; kill $APP; exit 1; fi
echo "smoke test passed; screenshots in $OUT"
