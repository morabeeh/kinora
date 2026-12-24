#!/usr/bin/env bash
# Tab-order probe (QA, a11y F1) that needs no AT-SPI: starts Kinora under Xvfb, opens a
# file, presses Tab / Shift+Tab and finds the focus ring in a screenshot after each key
# (pixels of the dark theme's accent colour #4cc2ff that weren't there before the first
# Tab). Prints one line per key: "<n> <key> x0,y0-x1,y1" (the ring's box) or "none".
#
# Usage: qa-ux-tab.sh <kinora binary (release)> <file to open> <out dir> [WxH] [tabs] [extra kinora args…]
# Env: QA_BACKTABS (Shift+Tab presses after the Tabs, default 6), KINORA_XVFB_DISPLAY,
# QA_POINTER (x,y to park the pointer; default the window centre).
# Exits non-zero if the app dies.
set -euo pipefail
BIN=$(realpath "$1"); FILE=$(realpath "$2"); OUT=$(realpath -m "$3")
SIZE=${4:-1366x740}; TABS=${5:-24}
shift 3; [ $# -gt 0 ] && shift; [ $# -gt 0 ] && shift
W=${SIZE%x*}; H=${SIZE#*x}
rm -rf "$OUT"; mkdir -p "$OUT/config"
export KINORA_CONFIG_DIR="$OUT/config"
printf 'theme = "dark"\n' > "$OUT/config/settings.toml"
DISPLAY_NUM=:${KINORA_XVFB_DISPLAY:-95}
Xvfb "$DISPLAY_NUM" -screen 0 "$((W + 64))x$((H + 64))x24" -nolisten tcp 2>/dev/null &
XVFB=$!
export DISPLAY=$DISPLAY_NUM
trap 'kill $XVFB 2>/dev/null || true' EXIT
sleep 1
FIND="$OUT/ring.py"
cat > "$FIND" <<'EOF'
import sys
import numpy as np
from PIL import Image
def mask(path):
    a = np.asarray(Image.open(path).convert("RGB")).astype(int)
    return (abs(a[..., 0] - 0x4c) < 12) & (abs(a[..., 1] - 0xc2) < 12) & (abs(a[..., 2] - 0xff) < 12)
new = mask(sys.argv[2]) & ~mask(sys.argv[1])
ys, xs = np.nonzero(new)
print("none" if len(xs) < 8 else f"{xs.min()},{ys.min()}-{xs.max()},{ys.max()}")
EOF
"$BIN" --new-window "$@" "$FILE" > "$OUT/kinora.log" 2>&1 &
APP=$!
sleep 4
WIN=$(xdotool search --sync --name Kinora | head -1)
xdotool windowsize "$WIN" "$W" "$H" || true
xdotool windowmove "$WIN" 0 0 || true
sleep 1
xdotool windowfocus --sync "$WIN" 2>/dev/null || true
xdotool mousemove ${QA_POINTER:-$((W / 2)),$((H / 2))} 2>/dev/null || xdotool mousemove $((W / 2)) $((H / 2))
sleep 1.5
import -window root -crop "${W}x${H}+0+0" "$OUT/base.png"
step() {  # <n> <key>
  xdotool key "$2"; sleep 0.4
  import -window root -crop "${W}x${H}+0+0" "$OUT/$2-$1.png"
  echo "$1 $2 $(python3 "$FIND" "$OUT/base.png" "$OUT/$2-$1.png")"
}
for i in $(seq 1 "$TABS"); do step "$i" Tab; done
for i in $(seq 1 "${QA_BACKTABS:-6}"); do step "$i" shift+Tab; done
kill -0 $APP 2>/dev/null || { echo "kinora died"; cat "$OUT/kinora.log"; exit 1; }
xdotool key ctrl+q; sleep 1; kill $APP 2>/dev/null || true
