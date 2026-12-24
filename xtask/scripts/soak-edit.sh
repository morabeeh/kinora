#!/usr/bin/env bash
# Phase 8 soak test under Xvfb (Linux): repeated edit sessions, then repeated video
# open/close, while RSS, the thread count and the `edit-preview` thread are sampled.
#
# Part 1 (SOAK_SESSIONS, default 200): enter edit mode (E), drag a crop handle, open
#   Adjust and drag a slider, then leave: every 10th session saves a copy (Ctrl+S, then
#   End back to the original), the others press Esc → Discard. After each session the
#   `edit-preview` thread must be gone (`/proc/<pid>/task/*/comm`).
# Part 2 (SOAK_VIDEOS, default 100): a folder of photo, video, photo, video…: Right/Left
#   cycles through the videos (each one loaded into mpv and unloaded again).
#
# Usage: soak-edit.sh <kinora binary> <test_data dir> <output dir> [--lite]
# Env: SOAK_SESSIONS, SOAK_VIDEOS, SOAK_EXTRA_ENV (e.g. "MALLOC_ARENA_MAX=2"),
#      KINORA_XVFB_DISPLAY (98).
# Output: <out>/edit.csv, <out>/video.csv (n,t_s,rss_kb,hwm_kb,threads,preview_threads,fds)
#         and <out>/summary.txt. Exits non-zero if a preview thread outlives its session.
set -euo pipefail
BIN=$(realpath "$1"); DATA=$(realpath "$2"); OUT=$(realpath -m "$3"); MODE=${4:-typical}
SESSIONS=${SOAK_SESSIONS:-200}; VIDEOS=${SOAK_VIDEOS:-100}
rm -rf "$OUT"; mkdir -p "$OUT/kinora" "$OUT/photos" "$OUT/videos"
# `zz.jpg`: every copy ("zz (edited).jpg", "zz (edited 2).jpg"…) sorts before it, so End
# always returns to the original.
convert "$DATA/images/source.png" -resize 3000x2000! -quality 90 "$OUT/photos/zz.jpg"
for i in 1 2 3 4 5; do
  convert "$DATA/images/source.png" -resize 1920x1080! -quality 85 "$OUT/videos/p$i.jpg"
  cp "$DATA/videos/clip.mp4" "$OUT/videos/p$i-v.mp4"
done

DISPLAY_NUM=:${KINORA_XVFB_DISPLAY:-98}
Xvfb "$DISPLAY_NUM" -screen 0 1366x768x24 -nolisten tcp &
XVFB=$!
APP=
cleanup() { [ -n "$APP" ] && kill "$APP" 2>/dev/null; kill $XVFB 2>/dev/null || true; }
trap cleanup EXIT
sleep 1
export DISPLAY=$DISPLAY_NUM KINORA_CONFIG_DIR="$OUT/kinora" RUST_LOG=info,kinora_bench=debug
if [ "$MODE" = "--lite" ]; then
  printf 'theme = "dark"\ncache-mb = 200\n' > "$KINORA_CONFIG_DIR/settings.toml"
  RUN=(taskset -c 0-1 "$BIN" --new-window --lite --renderer=software)
else
  printf 'theme = "dark"\nlite-mode = false\n' > "$KINORA_CONFIG_DIR/settings.toml"
  RUN=("$BIN" --new-window --renderer=hardware)
fi
log() { sed 's/\x1b\[[0-9;]*m//g' "$OUT/kinora.log"; }
count() { log | grep -cE "$1" || true; }
fail() { echo "FAIL: $1"; import -window root "$OUT/failure.png" || true; tail -30 "$OUT/kinora.log"; exit 1; }
wait_log() { # wait_log <seconds> <regex> <count before>
  for _ in $(seq 1 $(($1 * 10))); do
    [ "$(count "$2")" -gt "$3" ] && return 0; sleep 0.1
  done
  return 1
}
start_app() { # start_app <file>
  # shellcheck disable=SC2086 # SOAK_EXTRA_ENV is a list of VAR=value words
  env ${SOAK_EXTRA_ENV:-} "${RUN[@]}" "$1" > "$OUT/kinora.log" 2>&1 &
  APP=$!
  sleep 4
  WIN=$(xdotool search --sync --name Kinora | head -1)
  xdotool windowsize "$WIN" 1366 740 || true; xdotool windowmove "$WIN" 0 0 || true; sleep 1
  xdotool windowfocus --sync "$WIN" 2>/dev/null || true
  xdotool mousemove 683 300; sleep 2
  kill -0 "$APP" 2>/dev/null || fail "kinora exited at start"
}
stop_app() {
  xdotool key ctrl+q; sleep 3
  kill -0 "$APP" 2>/dev/null && { echo "WARN: still running after Ctrl+Q"; kill "$APP"; }
  APP=
}
T0=$(date +%s.%N)
sample() { # sample <n> <csv>
  local s=/proc/$APP/status rss hwm thr prev fds t
  rss=$(awk '/^VmRSS/ {print $2}' $s); hwm=$(awk '/^VmHWM/ {print $2}' $s)
  thr=$(awk '/^Threads/ {print $2}' $s)
  prev=$(cat /proc/"$APP"/task/*/comm 2>/dev/null | grep -c '^edit-preview' || true)
  fds=$(find "/proc/$APP/fd" -mindepth 1 -maxdepth 1 2>/dev/null | wc -l)
  t=$(echo "$(date +%s.%N) - $T0" | bc)
  printf '%s,%.1f,%s,%s,%s,%s,%s\n' "$1" "$t" "$rss" "$hwm" "$thr" "$prev" "$fds" >> "$2"
}
drag() { # drag x0 y0 x1 y1
  xdotool mousemove "$1" "$2" mousedown 1; sleep 0.05
  for i in 1 2 3 4 5 6; do
    xdotool mousemove $(( $1 + ($3 - $1) * i / 6 )) $(( $2 + ($4 - $2) * i / 6 )); sleep 0.03
  done
  xdotool mouseup 1; sleep 0.3
}
enter_edit() {
  local n; n=$(count "edit mode")
  for _ in 1 2 3 4 5 6; do
    xdotool key e
    if wait_log 4 "edit mode" "$n"; then sleep 1; return 0; fi
  done
  fail "E enters edit mode (session $1)"
}

# ------------------------------------------------------------------ part 1: edit sessions
HEADER="n,t_s,rss_kb,hwm_kb,threads,preview_threads,fds"
echo "$HEADER" > "$OUT/edit.csv"
start_app "$OUT/photos/zz.jpg"
sample 0 "$OUT/edit.csv"
SAVED=0
for n in $(seq 1 "$SESSIONS"); do
  enter_edit "$n"
  [ "$(cat /proc/"$APP"/task/*/comm | grep -c '^edit-preview')" -ge 1 ] || fail "no preview thread in session $n"
  # Crop (UI_SPEC §3.8 geometry at 1366×740: a 3:2 photo at (58, 72), 930×620), then a
  # slider in the Adjust panel (as headless-edit.sh does).
  drag 58 72 $((100 + n % 40)) $((110 + n % 25))
  xdotool key a; sleep 0.4
  drag 1205 137 $((1240 + n % 50)) 137
  if [ $((n % 10)) = 0 ]; then
    c=$(count "edit saved")
    xdotool key ctrl+s
    wait_log 20 "edit saved" "$c" || fail "Ctrl+S saves a copy (session $n)"
    SAVED=$((SAVED + 1)); sleep 1
    xdotool key End; sleep 1.2
  else
    xdotool key Escape; sleep 0.5
    xdotool key Left; sleep 0.1; xdotool key Return; sleep 0.6
  fi
  sleep 0.5
  sample "$n" "$OUT/edit.csv"
  prev=$(tail -1 "$OUT/edit.csv" | cut -d, -f6)
  if [ "$prev" != 0 ]; then
    sleep 2; sample "$n" "$OUT/edit.csv"
    [ "$(tail -1 "$OUT/edit.csv" | cut -d, -f6)" = 0 ] || fail "edit-preview thread still alive 2.5 s after session $n"
  fi
  [ $((n % 20)) = 0 ] && echo "  session $n: $(tail -1 "$OUT/edit.csv")"
done
COPIES=$(find "$OUT/photos" -name 'zz (edited*' | wc -l)
[ "$COPIES" = "$SAVED" ] || fail "$SAVED copies saved, $COPIES on disk"
sleep 5; sample idle "$OUT/edit.csv"
EDIT_LOG="$OUT/kinora-edit.log"; cp "$OUT/kinora.log" "$EDIT_LOG"
stop_app

# ------------------------------------------------------------------ part 2: videos
echo "$HEADER" > "$OUT/video.csv"
start_app "$OUT/videos/p1.jpg"
sample 0 "$OUT/video.csv"
# Order: p1.jpg p1-v.mp4 p2.jpg … p5-v.mp4: Right ×9 to the end, Left ×9 back.
for n in $(seq 1 "$VIDEOS"); do
  key=Right; [ $(( (n - 1) / 9 % 2 )) = 1 ] && key=Left
  xdotool key "$key"; sleep 0.7
  sample "$n" "$OUT/video.csv"
  kill -0 "$APP" 2>/dev/null || fail "kinora exited (video step $n)"
  [ $((n % 20)) = 0 ] && echo "  video step $n: $(tail -1 "$OUT/video.csv")"
done
sleep 5; sample idle "$OUT/video.csv"
VIDEO_LOG="$OUT/kinora-video.log"; cp "$OUT/kinora.log" "$VIDEO_LOG"
stop_app

{
  echo "mode=$MODE sessions=$SESSIONS (saved $SAVED copies) video steps=$VIDEOS extra_env=${SOAK_EXTRA_ENV:-none}"
  echo "edit sessions logged: $(grep -c 'edit preview stats' "$EDIT_LOG" || true); video first frames: $(grep -c 'video first frame' "$VIDEO_LOG" || true)"
  echo "panics / ERROR lines: $(cat "$EDIT_LOG" "$VIDEO_LOG" | grep -cE 'panicked| ERROR ' || true)"
  python3 -I - "$OUT/edit.csv" "$OUT/video.csv" <<'EOF'
import csv, statistics, sys
for name, path in (("edit", sys.argv[1]), ("video", sys.argv[2])):
    rows = list(csv.DictReader(open(path)))
    mb = lambda r: int(r["rss_kb"]) / 1024
    steps = [r for r in rows if r["n"] not in ("0", "idle")]
    half = steps[len(steps) // 2:]
    xs = list(range(len(half))); ys = [mb(r) for r in half]
    mx, my = statistics.fmean(xs), statistics.fmean(ys)
    slope = 100 * sum((x - mx) * (y - my) for x, y in zip(xs, ys)) / sum((x - mx) ** 2 for x in xs)
    print(f"{name}: RSS MB start {mb(rows[0]):.0f} | after 10 % {mb(steps[len(steps)//10]):.0f} | "
          f"max {max(mb(r) for r in rows):.0f} | end {mb(steps[-1]):.0f} | idle {mb(rows[-1]):.0f}; "
          f"slope 2nd half {slope:+.2f} MB / 100 steps")
    thr = [int(r["threads"]) for r in rows]; fds = [int(r["fds"]) for r in rows]
    prev = [int(r["preview_threads"]) for r in steps]
    print(f"  threads start {thr[0]} max {max(thr)} end {thr[-1]}; fds start {fds[0]} max {max(fds)} end {fds[-1]}; "
          f"edit-preview threads after a session: max {max(prev)}")
EOF
} | tee "$OUT/summary.txt"
