#!/usr/bin/env bash
# Signal handling under Xvfb (Linux): Kinora must quit on SIGTERM (logout, `systemctl stop`,
# `kill`) at any moment, also while a video with audio is starting and no audio server
# exists (mpv then falls back to SDL audio, whose signal handlers used to swallow SIGTERM:
# docs/qa/REPORT.md, VID-SIGTERM).
#
#   qa-signals.sh <kinora binary> <out dir> [tries]
#
# Sends SIGTERM 0.0, 0.2, 0.4 … s after start; each try must end within 4 s.
set -u -o pipefail
BIN=$(realpath "${1:?kinora binary}")
OUT=${2:?out dir}
TRIES=${3:-20}
mkdir -p "$OUT"; OUT=$(realpath "$OUT")
VID="$OUT/audio-video.mp4"
[ -f "$VID" ] || ffmpeg -loglevel error -f lavfi -i testsrc2=size=1280x720:rate=30 -f lavfi -i sine=frequency=440 \
  -t 8 -c:v libx264 -pix_fmt yuv420p -preset ultrafast -c:a aac -shortest "$VID"
DISPLAY_NUM=:${KINORA_XVFB_DISPLAY:-96}
Xvfb "$DISPLAY_NUM" -screen 0 1366x768x24 -nolisten tcp > /dev/null 2>&1 &
XVFB=$!
trap 'kill $XVFB 2>/dev/null || true' EXIT
sleep 1
export DISPLAY=$DISPLAY_NUM
FAILS=0
for backend in software window; do
  for i in $(seq 0 $((TRIES - 1))); do
    delay=$(python3 -c "print($i * 0.2)")
    cfg="$OUT/cfg-$backend-$i"; rm -rf "$cfg"
    KINORA_CONFIG_DIR="$cfg" KINORA_VIDEO_BACKEND=$backend "$BIN" --new-window --renderer=software "$VID" > "$OUT/$backend-$i.log" 2>&1 &
    pid=$!
    sleep "$delay"
    kill -TERM "$pid" 2>/dev/null
    gone=0
    for _ in $(seq 40); do kill -0 "$pid" 2>/dev/null || { gone=1; break; }; sleep 0.1; done
    if [ $gone = 0 ]; then
      FAILS=$((FAILS + 1))
      echo "FAIL backend=$backend: still running 4 s after SIGTERM sent at ${delay}s ($(grep SigCgt /proc/$pid/status 2>/dev/null))"
      kill -9 "$pid"
    fi
    wait "$pid" 2>/dev/null
  done
done
echo "signals: $FAILS failures in $((2 * TRIES)) tries"
[ "$FAILS" -eq 0 ]
