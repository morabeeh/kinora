#!/usr/bin/env bash
# Phase 8 soak test under Xvfb (Linux): a long walk through a folder of 5,000 mixed files
# (mostly JPEG incl. 12 MP, plus PNG/WebP/AVIF/HEIC/JXL and a few videos), two laps, while
# RSS, peak RSS, thread count and open file descriptors are sampled every few seconds.
# The built-in slideshow (F5, 1 s interval) runs first for a short while; then the walk
# continues with the Right arrow key (a 1 s slideshow would need 83 min per lap).
#
# Usage: soak-slideshow.sh <kinora binary> <test_data dir> <output dir> [--lite]
#   --lite: simulated Lite PC (`--lite --renderer=software`, `taskset -c 0-1`, image cache
#           200 MB as on a 2 GB PC); default: Typical (`--renderer=hardware`, lite-mode off).
# Env: SOAK_FILES (5000), SOAK_LAPS (2), SOAK_STEP (seconds between key presses, 0.15),
#      SOAK_SAMPLE (seconds between samples, 2), SOAK_SLIDESHOW (seconds of F5 slideshow, 20),
#      SOAK_FOLDER (reuse a generated folder), SOAK_EXTRA_ENV (e.g. "MALLOC_ARENA_MAX=2"),
#      KINORA_XVFB_DISPLAY (97), SOAK_TRIM=1 (at the end: glibc `malloc_stats()` into the
#      log and `malloc_trim(0)` through gdb, RSS before/after: allocator retention or live).
# Output: <out>/samples.csv (t_s,lap,step,nav_count,rss_kb,hwm_kb,threads,fds) and
#         <out>/summary.txt (start / plateau / max / end RSS, slope per 1,000 images).
# Needs: Xvfb, xdotool, ImageMagick (convert), ffmpeg is not needed (videos come from
# test_data), heif-enc (HEIC), cjxl (JXL), python3 (summary).
set -euo pipefail
BIN=$(realpath "$1"); DATA=$(realpath "$2"); OUT=$(realpath -m "$3"); MODE=${4:-typical}
FILES=${SOAK_FILES:-5000}; LAPS=${SOAK_LAPS:-2}; STEP=${SOAK_STEP:-0.15}
SAMPLE=${SOAK_SAMPLE:-2}; SLIDESHOW=${SOAK_SLIDESHOW:-20}
rm -rf "$OUT"; mkdir -p "$OUT/kinora"
FOLDER=${SOAK_FOLDER:-$OUT/folder}

# ------------------------------------------------------------------ test folder
# A few distinct source images, hard-linked under 5,000 names (no disk cost; Kinora sees
# 5,000 separate files). Names are f00000…: a deterministic shuffle mixes the formats.
generate() {
  local src="$FOLDER/.src" i ext
  mkdir -p "$src"
  local base="$DATA/images/source.png"
  convert "$base" -resize 4000x3000! -quality 90 "$src/j12a.jpg"
  convert "$base" -resize 4000x3000! -flop -modulate 90,120 -quality 85 "$src/j12b.jpg"
  convert "$base" -resize 3000x2000! -quality 90 "$src/j6.jpg"
  convert "$base" -resize 1920x1080! -quality 88 "$src/j2.jpg"
  convert "$base" -resize 800x600! -quality 80 "$src/j05.jpg"
  convert "$base" -resize 1920x1080! "$src/p.png"
  convert "$base" -resize 2000x1500! -quality 85 "$src/w.webp"
  cp "$DATA/images/photo.avif" "$src/a.avif"
  cp "$DATA/images/photo.heic" "$src/h.heic"
  cp "$DATA/images/photo.jxl" "$src/x.jxl"
  convert "$base" -resize 3000x2000! "$src/big.png"
  heif-enc -q 80 -o "$src/h12.heic" "$src/j12a.jpg" >/dev/null
  cjxl -q 85 "$src/j6.jpg" "$src/x6.jxl" >/dev/null 2>&1
  cp "$DATA/videos/clip.mp4" "$src/v.mp4"
  cp "$DATA/videos/clip-hevc.mkv" "$src/v.mkv"
  # Shares in ‰: 12 MP JPEG 200+200, 6 MP 150, 2 MP 150, small 50 (JPEG 75 %), PNG 80,
  # WebP 80, AVIF 25, HEIC 25+15, JXL 25+15, videos 5+5 (= 50 videos in 5,000 files).
  local pool=()
  add() { local n=$1 f=$2; for _ in $(seq 1 "$n"); do pool+=("$f"); done; }
  add 200 j12a.jpg; add 200 j12b.jpg; add 150 j6.jpg; add 150 j2.jpg; add 50 j05.jpg
  add 70 p.png; add 10 big.png; add 80 w.webp; add 25 a.avif; add 25 h.heic; add 15 h12.heic
  add 25 x.jxl; add 15 x6.jxl; add 5 v.mp4; add 5 v.mkv
  local n=${#pool[@]}
  for i in $(seq 0 $((FILES - 1))); do
    # 7919 is prime and coprime with the pool size (1,000): a fixed permutation.
    local f=${pool[$(( (i * 7919) % n ))]}
    ext=${f##*.}
    ln "$src/$f" "$FOLDER/$(printf 'f%05d' "$i").$ext"
  done
  echo "$FILES" > "$FOLDER/.generated"
}
if [ "$(cat "$FOLDER/.generated" 2>/dev/null)" != "$FILES" ]; then
  rm -rf "$FOLDER"; mkdir -p "$FOLDER"; generate
fi
echo "folder: $FOLDER ($(find "$FOLDER" -maxdepth 1 -type f -name 'f*' | wc -l) files)"
find "$FOLDER" -maxdepth 1 -type f -name 'f*' | sed 's/.*\.//' | sort | uniq -c | tr '\n' ' '; echo

# ------------------------------------------------------------------ start Kinora
DISPLAY_NUM=:${KINORA_XVFB_DISPLAY:-97}
Xvfb "$DISPLAY_NUM" -screen 0 1366x768x24 -nolisten tcp &
XVFB=$!
APP=; SAMPLER=
cleanup() {
  [ -n "$SAMPLER" ] && kill "$SAMPLER" 2>/dev/null
  [ -n "$APP" ] && kill "$APP" 2>/dev/null
  kill $XVFB 2>/dev/null || true
}
trap cleanup EXIT
sleep 1
export DISPLAY=$DISPLAY_NUM KINORA_CONFIG_DIR="$OUT/kinora" RUST_LOG=info,kinora_bench=debug
# Lite: the image cache a 2 GB PC gets (10 % of RAM = 200 MB, brief §7.6); this container
# has 16 GB, so without it Lite would use the 256 MB clamp.
if [ "$MODE" = "--lite" ]; then
  printf 'theme = "dark"\ncache-mb = 200\n[slideshow]\ninterval-seconds = 1\n' > "$KINORA_CONFIG_DIR/settings.toml"
  RUN=(taskset -c 0-1 "$BIN" --new-window --lite --renderer=software)
else
  printf 'theme = "dark"\nlite-mode = false\n[slideshow]\ninterval-seconds = 1\n' > "$KINORA_CONFIG_DIR/settings.toml"
  RUN=("$BIN" --new-window --renderer=hardware)
fi
FIRST=$(find "$FOLDER" -maxdepth 1 -type f -name 'f*' | sort | sed -n 1p)
# shellcheck disable=SC2086 # SOAK_EXTRA_ENV is a list of VAR=value words
env ${SOAK_EXTRA_ENV:-} "${RUN[@]}" "$FIRST" > "$OUT/kinora.log" 2>&1 &
APP=$!
sleep 4
WIN=$(xdotool search --sync --name Kinora | head -1)
xdotool windowsize "$WIN" 1366 740 || true; xdotool windowmove "$WIN" 0 0 || true; sleep 1
xdotool windowfocus --sync "$WIN" 2>/dev/null || true
xdotool mousemove 683 300; sleep 2
kill -0 "$APP" || { echo "FAIL: kinora exited at start"; tail -30 "$OUT/kinora.log"; exit 1; }
log() { sed 's/\x1b\[[0-9;]*m//g' "$OUT/kinora.log"; }

# ------------------------------------------------------------------ sampler
STATE="$OUT/.state"; echo "0 0" > "$STATE"
echo "t_s,lap,step,nav_count,rss_kb,hwm_kb,threads,fds" > "$OUT/samples.csv"
sample_loop() {
  local t0; t0=$(date +%s.%N)
  while kill -0 "$APP" 2>/dev/null; do
    local st rss hwm thr fds nav t
    st=$(cat "$STATE")
    rss=$(awk '/^VmRSS/ {print $2}' "/proc/$APP/status" 2>/dev/null || echo 0)
    hwm=$(awk '/^VmHWM/ {print $2}' "/proc/$APP/status" 2>/dev/null || echo 0)
    thr=$(awk '/^Threads/ {print $2}' "/proc/$APP/status" 2>/dev/null || echo 0)
    fds=$(find "/proc/$APP/fd" -mindepth 1 -maxdepth 1 2>/dev/null | wc -l)
    nav=$(grep -c "navigation → pixel\|video first frame" "$OUT/kinora.log" || true)
    t=$(echo "$(date +%s.%N) - $t0" | bc)
    printf '%.1f,%s,%s,%s,%s,%s,%s\n' "$t" "${st% *}" "${st#* }" "$nav" "$rss" "$hwm" "$thr,$fds" >> "$OUT/samples.csv"
    sleep "$SAMPLE"
  done
}
sample_loop & SAMPLER=$!

# ------------------------------------------------------------------ walk
wait_scan() { for _ in $(seq 1 100); do grep -q "folder scanned" "$OUT/kinora.log" && return 0; sleep 0.1; done; return 1; }
wait_scan || { echo "FAIL: folder not scanned"; exit 1; }
grep -m1 "folder scanned" "$OUT/kinora.log"
echo "slideshow (F5, 1 s) for ${SLIDESHOW} s"
xdotool key F5; sleep "$SLIDESHOW"; xdotool key Escape; sleep 1
xdotool key Home; sleep 1
for lap in $(seq 1 "$LAPS"); do
  echo "lap $lap: $((FILES - 1)) × Right, ${STEP} s apart"
  for step in $(seq 1 $((FILES - 1))); do
    echo "$lap $step" > "$STATE"
    xdotool key Right
    sleep "$STEP"
    if [ $((step % 500)) = 0 ]; then
      kill -0 "$APP" 2>/dev/null || { echo "FAIL: kinora exited (lap $lap, step $step)"; tail -30 "$OUT/kinora.log"; exit 1; }
      echo "  $step: $(tail -1 "$OUT/samples.csv")"
    fi
  done
  sleep 3
  [ "$lap" -lt "$LAPS" ] && { xdotool key Home; sleep 2; }
done
echo "idle 20 s"; echo "$LAPS idle" > "$STATE"; sleep 20
kill -0 "$APP" 2>/dev/null || { echo "FAIL: kinora exited at the end"; exit 1; }
sleep "$SAMPLE"; kill "$SAMPLER" 2>/dev/null; SAMPLER=
if [ "${SOAK_TRIM:-0}" = 1 ]; then
  rss() { awk '/^VmRSS/ {printf "%.0f", $2 / 1024}' "/proc/$APP/status"; }
  before=$(rss)
  gdb -p "$APP" -batch -ex 'call (void)malloc_stats()' -ex 'call (int)malloc_trim(0)' >/dev/null 2>&1 || true
  sleep 1
  echo "malloc_trim(0): RSS $before MB -> $(rss) MB" > "$OUT/trim.txt"
fi
xdotool key ctrl+q; sleep 3
kill -0 "$APP" 2>/dev/null && { echo "WARN: still running after Ctrl+Q"; kill "$APP"; }
APP=

# ------------------------------------------------------------------ summary
{
  echo "mode=$MODE files=$FILES laps=$LAPS step=${STEP}s extra_env=${SOAK_EXTRA_ENV:-none}"
  echo "painted images: $(log | grep -c 'navigation → pixel' || true), video first frames: $(log | grep -c 'video first frame' || true), decode failures: $(log | grep -c 'decode failed' || true)"
  echo "panics / ERROR lines: $(log | grep -cE 'panicked| ERROR ' || true)"
  [ -f "$OUT/trim.txt" ] && cat "$OUT/trim.txt"
  log | grep -A3 '^Total (incl. mmap)' | sed 's/^/  malloc_stats: /' || true
  python3 -I - "$OUT/samples.csv" <<'EOF'
import csv, statistics, sys
rows = [r for r in csv.DictReader(open(sys.argv[1])) if int(r["rss_kb"]) > 0]
mb = lambda kb: int(kb) / 1024
walk = [r for r in rows if r["lap"] not in ("0",) and r["step"] != "idle"]
def slope(rs):  # MB per 1,000 painted items (least squares on nav_count)
    xs = [int(r["nav_count"]) for r in rs]; ys = [mb(r["rss_kb"]) for r in rs]
    if len(xs) < 3 or max(xs) == min(xs): return float("nan")
    mx, my = statistics.fmean(xs), statistics.fmean(ys)
    return 1000 * sum((x - mx) * (y - my) for x, y in zip(xs, ys)) / sum((x - mx) ** 2 for x in xs)
def per_hour(rs):
    xs = [float(r["t_s"]) for r in rs]; ys = [mb(r["rss_kb"]) for r in rs]
    if len(xs) < 3: return float("nan")
    mx, my = statistics.fmean(xs), statistics.fmean(ys)
    return 3600 * sum((x - mx) * (y - my) for x, y in zip(xs, ys)) / sum((x - mx) ** 2 for x in xs)
start = mb(rows[0]["rss_kb"])
lap1 = [r for r in walk if r["lap"] == "1"]
lap2 = [r for r in walk if r["lap"] == "2"]
tail = lap1[len(lap1) // 5:]
plateau = statistics.median(mb(r["rss_kb"]) for r in tail) if tail else float("nan")
print(f"RSS MB: start {start:.0f} | plateau (lap 1 after 20 %) {plateau:.0f} | "
      f"max {max(mb(r['rss_kb']) for r in rows):.0f} | end (idle) {mb(rows[-1]['rss_kb']):.0f} | "
      f"peak VmHWM {mb(rows[-1]['hwm_kb']):.0f}")
for name, rs in (("lap 1 (after 20 %)", tail), ("lap 2", lap2)):
    if rs:
        print(f"slope {name}: {slope(rs):+.2f} MB / 1,000 items, {per_hour(rs):+.1f} MB / h; "
              f"RSS {min(mb(r['rss_kb']) for r in rs):.0f}–{max(mb(r['rss_kb']) for r in rs):.0f} MB")
if lap1 and lap2:
    print(f"lap 2 median − lap 1 median: {statistics.median(mb(r['rss_kb']) for r in lap2) - plateau:+.1f} MB")
thr = [int(r["threads"]) for r in rows]; fds = [int(r["fds"]) for r in rows]
print(f"threads: start {thr[0]}, min {min(thr)}, max {max(thr)}, end {thr[-1]}")
print(f"open fds: start {fds[0]}, min {min(fds)}, max {max(fds)}, end {fds[-1]}")
EOF
} | tee "$OUT/summary.txt"
