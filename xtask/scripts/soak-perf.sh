#!/usr/bin/env bash
# Phase 8 re-measure of the PROJECT_BRIEF.md §10 budgets under Xvfb (Linux), with the
# same tools as docs/perf.md Phases 2–7: `--bench-startup` ("BENCH first pixel"), the
# `kinora_bench` debug lines ("navigation → pixel us=… cached=…", "video first frame"),
# "folder scanned ms=…", and /proc counters (VmRSS, utime+stime).
#
# Usage: soak-perf.sh <kinora binary> <test_data dir> <output dir> [--lite]
#   --lite: simulated Lite (`--lite --renderer=software`, `taskset -c 0-1`, 200 MB image
#           cache as on a 2 GB PC); default: Typical (`--renderer=hardware`, lite-mode off).
# Env: PERF_RUNS (5), KINORA_XVFB_DISPLAY (96), PERF_COLD=1 to also measure a cold start
#      (drops the page cache: needs root, as in the cloud container).
# Prints one line per metric; raw logs stay in <out>.
set -euo pipefail
BIN=$(realpath "$1"); DATA=$(realpath "$2"); OUT=$(realpath -m "$3"); MODE=${4:-typical}
RUNS=${PERF_RUNS:-5}
rm -rf "$OUT"; mkdir -p "$OUT"
SRC="$DATA/images/source.png"
# Test sets (as in Phase 2): one 12 MP JPEG; 60 × 12 MP JPEGs (hard links of 3 distinct
# files); 10,000 empty .jpg files plus one real photo; two 1080p30 H.264 clips.
mkdir -p "$OUT/one" "$OUT/f60" "$OUT/f10k" "$OUT/vid"
convert "$SRC" -resize 4000x3000! -quality 90 "$OUT/one/photo.jpg"
convert "$SRC" -resize 4000x3000! -flop -quality 90 "$OUT/f60/b.jpg"
convert "$SRC" -resize 4000x3000! -modulate 80,130 -quality 90 "$OUT/f60/c.jpg"
for i in $(seq -w 1 60); do
  case $((10#$i % 3)) in 0) f="$OUT/one/photo.jpg";; 1) f="$OUT/f60/b.jpg";; *) f="$OUT/f60/c.jpg";; esac
  ln "$f" "$OUT/f60/p$i.jpg"
done
rm "$OUT/f60/b.jpg" "$OUT/f60/c.jpg"
for i in $(seq -w 1 10000); do : > "$OUT/f10k/e$i.jpg"; done
cp "$OUT/one/photo.jpg" "$OUT/f10k/e00000.jpg"
for i in 1 2; do
  ffmpeg -loglevel error -f lavfi -i "testsrc2=size=1920x1080:rate=30:duration=10" \
    -f lavfi -i "sine=frequency=$((300 * i)):duration=10" -c:v libx264 -preset veryfast \
    -b:v 5M -pix_fmt yuv420p -c:a aac -shortest "$OUT/vid/v$i.mp4"
done

DISPLAY_NUM=:${KINORA_XVFB_DISPLAY:-96}
Xvfb "$DISPLAY_NUM" -screen 0 1366x768x24 -nolisten tcp &
XVFB=$!
APP=
cleanup() { [ -n "$APP" ] && kill "$APP" 2>/dev/null; kill $XVFB 2>/dev/null || true; }
trap cleanup EXIT
sleep 1
export DISPLAY=$DISPLAY_NUM RUST_LOG=info,kinora_bench=debug
if [ "$MODE" = "--lite" ]; then
  CFG='theme = "dark"\ncache-mb = 200\n'
  RUN=(taskset -c 0-1 "$BIN" --new-window --lite --renderer=software)
else
  CFG='theme = "dark"\nlite-mode = false\n'
  RUN=("$BIN" --new-window --renderer=hardware)
fi
N=0
fresh_config() { N=$((N + 1)); CONF="$OUT/conf$N"; mkdir -p "$CONF"; printf "$CFG" > "$CONF/settings.toml"; }
clean() { sed 's/\x1b\[[0-9;]*m//g' "$1"; }
start() { # start <file> <log>: launch, size the window like the other scripts
  fresh_config
  KINORA_CONFIG_DIR="$CONF" "${RUN[@]}" "$1" > "$2" 2>&1 &
  APP=$!
  sleep 3
  WIN=$(xdotool search --sync --name Kinora | head -1)
  xdotool windowsize "$WIN" 1366 740 || true; xdotool windowmove "$WIN" 0 0 || true
  sleep 1; xdotool windowfocus --sync "$WIN" 2>/dev/null || true
  xdotool mousemove 683 300; sleep 2
}
stop() { kill "$APP" 2>/dev/null || true; wait "$APP" 2>/dev/null || true; APP=; }
stats() { # stats <label> <unit>: numbers on stdin → min / median / mean / max
  sort -n | awk -v l="$1" -v u="$2" '{a[NR]=$1; s+=$1} END {if (!NR) {print l ": no data"; exit}
    printf "%s: n=%d min %.1f median %.1f mean %.1f max %.1f %s\n", l, NR, a[1], a[int((NR+1)/2)], s/NR, a[NR], u}'
}
echo "mode=$MODE binary=$BIN ($(stat -c %s "$BIN") bytes)"

# 1. Launch → first pixel (warm; then cold if asked).
for i in $(seq 1 "$RUNS"); do
  fresh_config
  KINORA_CONFIG_DIR="$CONF" "${RUN[@]}" --bench-startup "$OUT/one/photo.jpg" > "$OUT/bench$i.log" 2>&1 || true
  clean "$OUT/bench$i.log" | grep -oE 'ms=[0-9]+ BENCH first pixel|BENCH first pixel.*ms=[0-9]+' | grep -oE 'ms=[0-9]+' | cut -d= -f2
done | stats "first pixel 12 MP JPEG, warm" ms
if [ "${PERF_COLD:-0}" = 1 ]; then
  for i in $(seq 1 "$RUNS"); do
    sync; echo 3 > /proc/sys/vm/drop_caches
    fresh_config
    KINORA_CONFIG_DIR="$CONF" "${RUN[@]}" --bench-startup "$OUT/one/photo.jpg" > "$OUT/cold$i.log" 2>&1 || true
    clean "$OUT/cold$i.log" | grep -oE 'BENCH first pixel.*ms=[0-9]+|ms=[0-9]+ BENCH' | grep -oE 'ms=[0-9]+' | cut -d= -f2
  done | stats "first pixel 12 MP JPEG, cold (page cache dropped)" ms
fi

# 2. One 12 MP image open: RSS, threads, idle CPU (filmstrip on, nothing moving).
for i in $(seq 1 3); do
  start "$OUT/one/photo.jpg" "$OUT/one$i.log"
  sleep 3
  t0=$(awk '{print $14 + $15}' "/proc/$APP/stat")
  sleep 10
  t1=$(awk '{print $14 + $15}' "/proc/$APP/stat")
  echo "$(awk '/^VmRSS/ {print $2}' "/proc/$APP/status") $(awk '/^VmHWM/ {print $2}' "/proc/$APP/status") $((t1 - t0))" >> "$OUT/one.txt"
  stop
done
awk '{print $1 / 1024}' "$OUT/one.txt" | stats "RSS, one 12 MP image open" MB
awk '{print $2 / 1024}' "$OUT/one.txt" | stats "peak RSS (VmHWM), one 12 MP image" MB
awk -v hz="$(getconf CLK_TCK)" '{print 100 * $3 / hz / 10}' "$OUT/one.txt" | stats "idle CPU over 10 s (100 = one core)" "%"
for i in 1 2 3; do clean "$OUT/one$i.log" | grep -o 'kind=[A-Za-z]* target=[^ ]* w=[0-9]* h=[0-9]*' || true; done | sort | uniq -c | sed 's/^/  decodes: /'

# 3. Next/previous: preloaded (Right every 0.7 s) and not preloaded (4 presses 15 ms apart:
#    the last one is beyond the preload window on both tiers).
start "$OUT/f60/p01.jpg" "$OUT/nav.log"
for _ in $(seq 1 25); do xdotool key Right; sleep 0.7; done
xdotool key Home; sleep 1.5
for _ in $(seq 1 8); do
  xdotool key Right; sleep 0.015; xdotool key Right; sleep 0.015; xdotool key Right; sleep 0.015
  xdotool key Right; sleep 1.2
done
stop
clean "$OUT/nav.log" | grep 'navigation → pixel' | grep 'cached=true' | grep -oE 'us=[0-9]+' | cut -d= -f2 | awk '{print $1 / 1000}' | stats "next/prev, preloaded" ms
clean "$OUT/nav.log" | grep 'navigation → pixel' | grep 'cached=false' | grep -oE 'us=[0-9]+' | cut -d= -f2 | awk '{print $1 / 1000}' | stats "next/prev, not preloaded 12 MP" ms

# 4. Folder of 10,000 files: list ready.
for i in $(seq 1 "$RUNS"); do
  start "$OUT/f10k/e00000.jpg" "$OUT/f10k$i.log"
  stop
  clean "$OUT/f10k$i.log" | grep 'folder scanned' | grep -oE 'ms=[0-9]+' | sed -n 1p | cut -d= -f2
done | stats "folder of 10,000 files, list ready" ms

# 5. Video first frame: first video (mpv cold), then the next one (mpv warm).
for i in $(seq 1 3); do
  start "$OUT/vid/v1.mp4" "$OUT/vid$i.log"
  sleep 2; xdotool key Right; sleep 4
  stop
done
for i in 1 2 3; do clean "$OUT/vid$i.log" | grep 'video first frame' | sed -n 1p | grep -oE 'ms=[0-9]+' | cut -d= -f2; done | stats "video first frame, first video" ms
for i in 1 2 3; do clean "$OUT/vid$i.log" | grep 'video first frame' | sed -n 2p | grep -oE 'ms=[0-9]+' | cut -d= -f2; done | stats "video first frame, mpv warm" ms
clean "$OUT/vid1.log" | grep -oE 'video first frame.*backend=[A-Za-z"]+' | sed -n 1p | sed 's/^/  /'
