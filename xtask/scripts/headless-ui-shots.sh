#!/usr/bin/env bash
# Screenshots of every Phase 4 screen (docs/design/UI_SPEC.md §3) under Xvfb at 1366×768.
# Usage: headless-ui-shots.sh <kinora binary> <media folder> <output dir> [extra kinora args…]
# Environment: SLINT_SCALE_FACTOR (1, 1.25, 1.5, 2), KINORA_THEME (system|light|dark),
# KINORA_LITE_MODE (true|false; unset = automatic — llvmpipe under Xvfb switches Lite on).
# The folder should hold photos, one broken file and one video (sorted by name: the video
# last, the broken file just before it). Exits non-zero if the app crashes.
set -euo pipefail
BIN=$1; DIR=$2; OUT=$3; shift 3
mkdir -p "$OUT/config"
DISPLAY_NUM=:${KINORA_XVFB_DISPLAY:-98}
Xvfb "$DISPLAY_NUM" -screen 0 1366x768x24 -nolisten tcp &
XVFB=$!
trap 'kill $XVFB 2>/dev/null || true' EXIT
sleep 1
export DISPLAY=$DISPLAY_NUM
export KINORA_CONFIG_DIR="$OUT/config"
printf 'theme = "%s"\n' "${KINORA_THEME:-dark}" > "$OUT/config/settings.toml"
if [ -n "${KINORA_LITE_MODE:-}" ]; then printf 'lite-mode = %s\n' "$KINORA_LITE_MODE" >> "$OUT/config/settings.toml"; fi
SCALE=${SLINT_SCALE_FACTOR:-1}
px() { python3 -c "print(round($1 * $SCALE))"; }
shot() { import -window root "$OUT/$1.png"; }

start() {
  "$BIN" --new-window "$@" > "$OUT/kinora-$RUN.log" 2>&1 &
  APP=$!
  sleep 4
  WIN=$(xdotool search --sync --name Kinora | head -1)
  xdotool windowsize "$WIN" 1366 740 || true
  xdotool windowmove "$WIN" 0 0 || true
  sleep 1
  xdotool windowfocus --sync "$WIN" 2>/dev/null || true
}
alive() { kill -0 $APP 2>/dev/null || { echo "kinora exited early"; cat "$OUT/kinora-$RUN.log"; exit 1; }; }
quit() { xdotool key ctrl+q; sleep 1; kill $APP 2>/dev/null || true; }

# 1. Empty start screen (no file).
RUN=empty; start "$@"
xdotool mousemove 683 400; sleep 0.5; shot 01-empty; alive
quit

FIRST=$(find "$DIR" -maxdepth 1 -type f -name 'beach*' | head -1)
[ -n "$FIRST" ] || FIRST=$(find "$DIR" -maxdepth 1 -type f | sort | head -1)
RUN=viewer; start "$@" "$FIRST"
xdotool mousemove 683 300; sleep 0.6; shot 02-image; alive
xdotool mousemove "$(px 40)" 370; sleep 0.6; shot 03-edge-arrow; alive
xdotool key f; sleep 2.5; xdotool mousemove 683 300; sleep 0.5; shot 04-filmstrip; alive
xdotool key i; sleep 1.5; shot 05-info; alive
xdotool key i f; sleep 1
# ⋯ More: second button from the right in the top bar.
xdotool mousemove $((1366 - $(px 8) - $(px 36) - $(px 4) - $(px 18))) "$(px 24)" click 1; sleep 0.6; shot 06-more-menu; alive
xdotool key Escape; sleep 0.3
xdotool key question; sleep 0.8; shot 07-shortcuts; alive
xdotool key Escape; sleep 0.3
xdotool key ctrl+comma; sleep 0.8; shot 08-settings-general; alive
for i in 1 2 3 4; do
  xdotool mousemove "$(px 110)" $(( $(px 48) + $(px 12) + $(px 40) * i + $(px 18) )) click 1; sleep 0.6
  shot "$(printf '%02d' $((8 + i)))-settings-$i"; alive
done
xdotool key Escape; sleep 0.5
xdotool key ctrl+plus 2>/dev/null || true
xdotool key plus plus plus; sleep 1; xdotool mousemove 683 301; sleep 0.3; shot 13-zoomed; alive
xdotool key ctrl+0; sleep 0.5
xdotool mousemove 683 380 click 1; sleep 0.9; shot 14-chrome-hidden; alive
xdotool key End; sleep 0.5; xdotool key Left; sleep 1.5; xdotool mousemove 683 50; sleep 0.5; shot 15-error; alive
xdotool key End; sleep 3; xdotool mousemove 683 600; sleep 0.5; shot 16-video; alive
xdotool key space; sleep 0.8; shot 17-video-paused; alive
xdotool key Home; sleep 1.5
xdotool key F11; sleep 1.5; shot 18-fullscreen; alive
xdotool mousemove 600 300; sleep 0.3; xdotool mousemove 610 310; sleep 0.5; shot 19-fullscreen-chrome; alive
xdotool key Escape; sleep 1
quit
echo "UI screenshots in $OUT"
