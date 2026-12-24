#!/usr/bin/env bash
# QA environment matrix (Linux): runs the real app in simulated hardware tiers and display
# set-ups and records one row per run in <out>/matrix.tsv (docs/qa/matrix.md summarises it).
#
#   qa-env-matrix.sh <kinora binary> <test_data dir> <out dir> [rounds] [filter regex]
#
# Per case: fresh config (theme, Lite), a display (Xvfb at the case's resolution, or a
# headless Weston for Wayland), a CPU set (taskset) and a memory cap (cgroup v1 memory
# controller when writable, else prlimit --as). Then a scripted session — open photo,
# next ×N, zoom in/100 %/fit, rotate, info panel, filmstrip, video play/pause, back to a
# photo — with screenshots, and Ctrl+Q. A run passes when the app never died, quit with
# exit code 0 on Ctrl+Q, logged no panic, and its screenshots aren't blank.
# Wayland cases can't send keys (no xdotool), so they check start-up (--bench-startup)
# and 10 s of video playback only.
set -u -o pipefail
BIN=$(realpath "${1:?kinora binary}")
DATA=$(realpath "${2:?test_data dir}")
OUT=${3:?out dir}
ROUNDS=${4:-3}
FILTER=${5:-.}
mkdir -p "$OUT"; OUT=$(realpath "$OUT")
TSV="$OUT/matrix.tsv"
[ -f "$TSV" ] || printf 'case\tround\tresult\tstartup_ms\tpeak_mb\tsecs\tnote\n' > "$TSV"

# --- Media: test_data plus generated "real-world" sizes (not in git) ---
MEDIA="$OUT/media"
if [ ! -f "$MEDIA/.done" ]; then
  rm -rf "$MEDIA"; mkdir -p "$MEDIA"
  cp "$DATA/images/source.png" "$MEDIA/a-small.png"
  ffmpeg -loglevel error -f lavfi -i testsrc2=size=6000x4000 -frames:v 1 -q:v 3 "$MEDIA/b-24mp.jpg"
  cp "$DATA/images/photo.heic" "$MEDIA/c-photo.heic"
  ffmpeg -loglevel error -f lavfi -i testsrc2=size=4000x3000 -frames:v 1 "$MEDIA/d-12mp.png"
  cp "$DATA/images/photo.jxl" "$MEDIA/e-photo.jxl"
  cp "$DATA/images/photo.avif" "$MEDIA/f-photo.avif"
  cp "$DATA/images/anim.webp" "$MEDIA/g-anim.webp"
  ffmpeg -loglevel error -f lavfi -i testsrc2=size=3840x2160:rate=30 -f lavfi -i sine=frequency=440 \
    -t 6 -c:v libx264 -pix_fmt yuv420p -preset ultrafast -c:a aac -shortest "$MEDIA/h-4k.mp4"
  cp "$DATA/videos/clip-hevc.mkv" "$MEDIA/i-hevc.mkv"
  cp "$DATA/images/truncated-photo.jxl" "$MEDIA/j-broken.jxl"
  cp "$DATA/images/source.png" "$MEDIA/k-last.png"
  touch "$MEDIA/.done"
fi

CG_ROOT=/sys/fs/cgroup/memory
CG_OK=0
if mkdir -p "$CG_ROOT/kinora-qa-probe" 2>/dev/null; then rmdir "$CG_ROOT/kinora-qa-probe"; CG_OK=1; fi

DISP_N=110
start_display() { # <x11|wayland> <WxH>
  DISP_N=$((DISP_N + 1))
  if [ "$1" = wayland ]; then
    export XDG_RUNTIME_DIR="$OUT/xdg-run"; mkdir -p "$XDG_RUNTIME_DIR"; chmod 700 "$XDG_RUNTIME_DIR"
    local w=${2%x*} h=${2#*x}
    weston --backend=headless --width="$w" --height="$h" --socket="wl-qa-$DISP_N" --idle-time=0 \
      > "$OUT/weston-$DISP_N.log" 2>&1 &
    DISP_PID=$!
    for _ in $(seq 40); do [ -S "$XDG_RUNTIME_DIR/wl-qa-$DISP_N" ] && break; sleep 0.25; done
    unset DISPLAY; export WAYLAND_DISPLAY="wl-qa-$DISP_N"
  else
    Xvfb ":$DISP_N" -screen 0 "${2}x24" -nolisten tcp > /dev/null 2>&1 &
    DISP_PID=$!
    for _ in $(seq 40); do [ -e "/tmp/.X11-unix/X$DISP_N" ] && break; sleep 0.25; done
    unset WAYLAND_DISPLAY; export DISPLAY=":$DISP_N"
  fi
}
stop_display() { kill "$DISP_PID" 2>/dev/null; wait "$DISP_PID" 2>/dev/null; }

# Launch the app in the case's CPU set + memory cap. Sets APP (pid) and CG (cgroup or "").
launch() { # <cores> <mem MB|0> <log> <args...>
  local cores=$1 mem=$2 log=$3; shift 3
  CG=""
  local pre=()
  if [ "$mem" != 0 ]; then
    if [ $CG_OK = 1 ]; then
      CG="$CG_ROOT/kinora-qa-$$-$RANDOM"; mkdir -p "$CG"
      echo $((mem * 1024 * 1024)) > "$CG/memory.limit_in_bytes"
      echo $((mem * 1024 * 1024)) > "$CG/memory.memsw.limit_in_bytes" 2>/dev/null || true
    else
      pre=(prlimit --as=$(( (mem + 2048) * 1024 * 1024 )))   # virtual: +2 GB for mappings
    fi
  else
    if [ $CG_OK = 1 ]; then CG="$CG_ROOT/kinora-qa-$$-$RANDOM"; mkdir -p "$CG"; fi
  fi
  bash -c 'if [ -n "$1" ]; then echo $$ > "$1/cgroup.procs"; fi; shift; exec "$@"' _ "$CG" \
    "${pre[@]+"${pre[@]}"}" taskset -c "$cores" "$BIN" "$@" > "$log" 2>&1 &
  APP=$!
}
peak_mb() { if [ -n "$CG" ] && [ -f "$CG/memory.max_usage_in_bytes" ]; then echo $(( $(cat "$CG/memory.max_usage_in_bytes") / 1048576 )); else echo "-"; fi; }
drop_cg() { [ -n "$CG" ] && rmdir "$CG" 2>/dev/null; CG=""; }
blank() { # 1 if the canvas (screenshot minus the bars) shows (almost) nothing but background.
  # Counts pixels that differ from the most common colour: a standard deviation can't see
  # a small photo shown 1:1 on a 4K screen.
  python3 -I -W ignore - "$1" <<'PY' && echo 1 || echo 0
import sys
from PIL import Image
im = Image.open(sys.argv[1]).convert("RGB")
w, h = im.size
im = im.crop((0, int(h * 0.08), w, int(h * 0.85)))
im.thumbnail((960, 960))
pixels = list(im.getdata())
bg = max(set(pixels), key=pixels.count)
other = sum(1 for p in pixels if max(abs(a - b) for a, b in zip(p, bg)) > 12)
sys.exit(0 if other < 60 else 1)
PY
}

# case <name> <x11|wayland> <WxH> <scale> <cores> <memMB> <theme> <lite true|false|auto> <backend|-> <args...>
run_case() {
  local name=$1 disp=$2 res=$3 scale=$4 cores=$5 mem=$6 theme=$7 lite=$8 backend=$9; shift 9
  [[ "$name" =~ $FILTER ]] || return 0
  local round
  for round in $(seq "$ROUNDS"); do
    local dir="$OUT/runs/$name/$round"
    rm -rf "$dir"; mkdir -p "$dir/config"
    export KINORA_CONFIG_DIR="$dir/config"
    printf 'theme = "%s"\nsingle-instance = false\n' "$theme" > "$dir/config/settings.toml"
    [ "$lite" != auto ] && printf 'lite-mode = %s\n' "$lite" >> "$dir/config/settings.toml"
    export SLINT_SCALE_FACTOR=$scale
    if [ "$backend" != - ]; then export KINORA_VIDEO_BACKEND=$backend; else unset KINORA_VIDEO_BACKEND; fi
    local t0=$SECONDS result=PASS note="" startup="-" peak="-"
    start_display "$disp" "$res"

    # 1. Start-up time to the first pixel of the 24 MP JPEG.
    launch "$cores" "$mem" "$dir/bench.log" --bench-startup --new-window "$@" "$MEDIA/b-24mp.jpg"
    local bpid=$APP
    for _ in $(seq 120); do kill -0 $bpid 2>/dev/null || break; sleep 0.5; done
    if kill -0 $bpid 2>/dev/null; then kill $bpid; wait $bpid 2>/dev/null; result=FAIL; note="bench: no first pixel in 60 s;"
    else
      wait $bpid; local c=$?
      [ $c -ne 0 ] && { result=FAIL; note="bench exit $c;"; }
      startup=$(sed 's/\x1b\[[0-9;]*m//g' "$dir/bench.log" | sed -n 's/.*BENCH first pixel ms=\([0-9]*\).*/\1/p' | head -1)
      startup=${startup:--}
    fi
    drop_cg

    # 2. Scripted session.
    RUST_LOG=info,kinora=debug,kinora_decode=debug launch "$cores" "$mem" "$dir/kinora.log" --new-window "$@" "$MEDIA/a-small.png"
    local died=""
    alive() { kill -0 $APP 2>/dev/null || { [ -z "$died" ] && died=$1; return 1; }; }
    if [ "$disp" = x11 ]; then
      local win=""
      for _ in $(seq 40); do win=$(xdotool search --name Kinora 2>/dev/null | head -1); [ -n "$win" ] && break; alive start || break; sleep 0.5; done
      if [ -n "$win" ]; then
        local w=${res%x*} h=${res#*x}
        xdotool windowmove "$win" 0 0 2>/dev/null; xdotool windowsize "$win" "$w" "$((h - 20))" 2>/dev/null
        sleep 1; xdotool windowfocus --sync "$win" 2>/dev/null
        local k
        shot() { import -window root "$dir/$1.png" 2>/dev/null; }
        sleep 1; shot 01-small; alive small
        xdotool key Right; sleep 3; shot 02-24mp; alive 24mp
        xdotool key Right; sleep 2; shot 03-heic; alive heic
        xdotool key Right; sleep 3; shot 04-12mp-png; alive png
        xdotool key plus plus plus; sleep 1; xdotool key ctrl+1; sleep 1.5; shot 05-zoom100; alive zoom
        xdotool key Down Down Right; xdotool key ctrl+0; sleep 1; xdotool key r; sleep 1.5; shot 06-rotated; alive rotate
        xdotool key i; sleep 1; shot 07-info; alive info
        xdotool key i f; sleep 2; shot 08-filmstrip; alive filmstrip
        xdotool key f; for k in 1 2; do xdotool key Right; sleep 2; alive "next-$k"; done
        shot 09-anim; alive anim
        xdotool key Right; sleep 4; shot 10-4k-video; alive 4k-video
        xdotool key space; sleep 1; xdotool key space; sleep 2; alive pause
        xdotool key Right; sleep 3; shot 11-hevc; alive hevc
        xdotool key Right; sleep 2; shot 12-broken; alive broken
        xdotool key Right; sleep 2; xdotool key Home; sleep 2; shot 13-home; alive home
        xdotool key ctrl+q
        for _ in $(seq 20); do kill -0 $APP 2>/dev/null || break; sleep 0.5; done
        if kill -0 $APP 2>/dev/null; then kill $APP; wait $APP 2>/dev/null; result=FAIL; note="$note no quit on Ctrl+Q;"
        else wait $APP; local c=$?; [ $c -ne 0 ] && { result=FAIL; note="$note exit code $c;"; }; fi
        for k in 02-24mp 03-heic 05-zoom100 10-4k-video; do
          [ -f "$dir/$k.png" ] && [ "$(blank "$dir/$k.png")" = 1 ] && { result=FAIL; note="$note blank $k;"; }
        done
      else
        result=FAIL; note="$note no window;"; kill $APP 2>/dev/null
      fi
    else
      sleep 6; alive start
      kill $APP 2>/dev/null; wait $APP 2>/dev/null
      # Video for 10 s.
      drop_cg
      launch "$cores" "$mem" "$dir/video.log" --new-window "$@" "$MEDIA/h-4k.mp4"
      sleep 10; alive wayland-video
      kill $APP 2>/dev/null; wait $APP 2>/dev/null
      grep -q "video first frame" "$dir/video.log" || note="$note (no 'video first frame' logged);"
      cat "$dir/video.log" >> "$dir/kinora.log"
    fi
    [ -n "$died" ] && { result=FAIL; note="$note died at $died;"; }
    peak=$(peak_mb); drop_cg
    if grep -qi "panic" "$dir"/*.log; then result=FAIL; note="$note panic;"; fi
    if grep -q "ERROR" "$dir/kinora.log"; then note="$note ERROR lines: $(grep -c ERROR "$dir/kinora.log");"; fi
    stop_display
    printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$name" "$round" "$result" "$startup" "$peak" "$((SECONDS - t0))" "$note" >> "$TSV"
    echo "$result $name #$round startup=${startup}ms peak=${peak}MB $note"
  done
}

SW=--renderer=software
HW=--renderer=hardware
# --- Hardware tiers (brief §7.6): cores, memory, renderer, Lite ---
run_case tier-low-1c-1.5G-lite      x11 1366x768  1 0     1536 dark true  -  --lite $SW
run_case tier-medlow-2c-3G          x11 1366x768  1 0-1   3072 dark auto  -  $SW
run_case tier-medium-4c-6G-hw       x11 1920x1080 1 0-3   6144 dark false -  $HW
run_case tier-high-4c-nocap-hw      x11 1920x1080 1 0-3   0    dark false -  $HW
run_case tier-low-1c-768M-lite      x11 1024x600  1 0     768  dark true  -  --lite $SW
# --- Renderer × backend ---
for b in texture window software; do
  run_case "backend-$b-hw"          x11 1366x768  1 0-3   0    dark false $b $HW
  run_case "backend-$b-sw"          x11 1366x768  1 0-3   0    dark false $b $SW
  run_case "backend-$b-lite-1c"     x11 1366x768  1 0     1536 dark true  $b --lite $SW
done
# --- Scale factors × resolutions ---
for res in 1024x600 1366x768 1920x1080 3840x2160; do
  for s in 1 1.25 1.5 2; do
    run_case "res-$res-scale-$s"    x11 "$res"    "$s" 0-3 0   dark auto  -  $SW
  done
done
# --- Themes ---
for t in light dark system; do
  run_case "theme-$t-hw"            x11 1366x768  1 0-3   0    "$t" false - $HW
  run_case "theme-$t-lite"          x11 1366x768  1 0-3   0    "$t" true  - --lite $SW
done
# --- Wayland (headless Weston) ---
run_case wayland-sw                 wayland 1366x768 1 0-3 0 dark auto - $SW
run_case wayland-hw                 wayland 1366x768 1 0-3 0 dark false - $HW
run_case wayland-lite-1c            wayland 1366x768 1 0 1536 dark true - --lite $SW
run_case wayland-scale-2            wayland 1920x1080 2 0-3 0 dark auto - $SW
echo "done: $TSV"
