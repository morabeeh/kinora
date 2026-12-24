#!/usr/bin/env bash
# QA matrix smoke test for Windows and macOS runners (and Linux with a display).
#
#   qa-desktop-smoke.sh <kinora binary> <test_data dir> <out dir> [rounds]
#
# Runs the real app in many modes, each `rounds` times (default 2), and writes a Markdown
# results table to <out dir>/results.md (also appended to $GITHUB_STEP_SUMMARY when set).
#
# Two kinds of case:
#   render  — `--bench-startup` must exit 0 within the timeout and log "BENCH first pixel".
#   survive — the app must still be running after N seconds (no crash on a hostile or video
#             file; these never draw a "first pixel" so they don't quit by themselves),
#             and its log must contain no "panic". The script then kills it.
# Every case gets a fresh KINORA_CONFIG_DIR, so the log is $cfg/logs/kinora*.log (the
# Windows release build has no console: the log file is the only output).
set -u -o pipefail

BIN=${1:?kinora binary}
DATA=${2:?test_data dir}
OUT=${3:?out dir}
ROUNDS=${4:-2}
[ -f "$BIN.exe" ] && BIN="$BIN.exe"
mkdir -p "$OUT"
OUT=$(cd "$OUT" && pwd)
DATA=$(cd "$DATA" && pwd)
RESULTS="$OUT/results.md"
printf '| case | round | result | seconds | note |\n|---|---|---|---|---|\n' > "$RESULTS"
FAILS=0
TOTAL=0

# Hostile and exotic inputs made on the fly (not in git).
HOSTILE="$OUT/hostile"
rm -rf "$HOSTILE"; mkdir -p "$HOSTILE/folder.jpg" "$HOSTILE/Ünïcødé 写真 🎞 #%;'"
: > "$HOSTILE/empty.jpg"
head -c 4096 /dev/urandom > "$HOSTILE/random.png" 2>/dev/null || printf 'not a png' > "$HOSTILE/random.png"
cp "$DATA/images/photo.jxl" "$HOSTILE/photo-really-jxl.png"            # wrong extension
cp "$DATA/images/photo.jxl" "$HOSTILE/Ünïcødé 写真 🎞 #%;'/фото é 😀 ‮rtl.jxl"
cp "$DATA/images/source.png" "$HOSTILE/.hidden leading dot.png"
long=$(printf 'n%.0s' $(seq 200)); cp "$DATA/images/source.png" "$HOSTILE/$long.png"

# Windows (Git Bash): MSYS rewrites arguments that look like POSIX paths, and splits ones
# with ';' as path lists (a file named "a;b" broke). Pass native paths, convert nothing.
if [ -n "${WINDIR:-}" ] && command -v cygpath > /dev/null; then
  export MSYS2_ARG_CONV_EXCL='*'
  native() { cygpath -w "$1"; }
else
  native() { printf '%s' "$1"; }
fi

log_of() { cat "$1"/logs/kinora*.log 2>/dev/null; }
# grep the files directly: `cat … | grep -q` under pipefail fails with SIGPIPE when grep
# stops early, which would turn "found" into "not found".
logs_have() { grep -qsi -- "$2" "$1"/logs/kinora*.log "$1/stdout.log"; }

# run_case <name> <mode render|survive> <seconds> <env assignments...> -- <args...>
run_case() {
  local name=$1 mode=$2 secs=$3; shift 3
  local envs=()
  while [ $# -gt 0 ] && [ "$1" != "--" ]; do envs+=("$1"); shift; done
  shift
  local a args=()
  for a in "$@"; do
    case "$a" in /*) args+=("$(native "$a")") ;; *) args+=("$a") ;; esac
  done
  set -- "${args[@]+"${args[@]}"}"
  local round
  for round in $(seq "$ROUNDS"); do
    TOTAL=$((TOTAL + 1))
    local cfg="$OUT/cfg/$(echo "$name" | tr -c 'A-Za-z0-9' '_')-$round"
    rm -rf "$cfg"; mkdir -p "$cfg"
    local start=$SECONDS result=PASS note=""
    env KINORA_CONFIG_DIR="$cfg" "${envs[@]+"${envs[@]}"}" "$BIN" "$@" > "$cfg/stdout.log" 2>&1 &
    local pid=$!
    local alive=1
    for _ in $(seq $((secs * 2))); do
      if ! kill -0 "$pid" 2>/dev/null; then alive=0; break; fi
      sleep 0.5
    done
    local code=0
    if [ "$mode" = render ]; then
      if [ $alive = 1 ]; then
        kill "$pid" 2>/dev/null; wait "$pid" 2>/dev/null
        result=FAIL; note="did not quit within ${secs}s"
      else
        wait "$pid"; code=$?
        if [ $code -ne 0 ]; then result=FAIL; note="exit code $code"
        elif ! logs_have "$cfg" "BENCH first pixel"; then
          result=FAIL; note="no first pixel in the log"
        fi
      fi
    else
      if [ $alive = 0 ]; then
        wait "$pid"; code=$?
        result=FAIL; note="exited early (code $code)"
      else
        kill "$pid" 2>/dev/null; wait "$pid" 2>/dev/null
      fi
    fi
    if logs_have "$cfg" "panic"; then
      result=FAIL; note="$note panic in log"
    fi
    if [ "$result" = FAIL ]; then
      FAILS=$((FAILS + 1))
      echo "::group::FAIL $name (round $round): $note"
      log_of "$cfg" | tail -40; tail -20 "$cfg/stdout.log"
      echo "::endgroup::"
    fi
    printf '| %s | %s | %s | %s | %s |\n' "$name" "$round" "$result" "$((SECONDS - start))" "$note" >> "$RESULTS"
    echo "$result  $name (round $round) $note"
  done
}

IMG="$DATA/images"
VID="$DATA/videos"

# --- Images, every renderer and Lite ---
for f in photo.jxl photo.heic photo.avif anim.webp anim.png source.png; do
  for r in "" "--renderer=software" "--renderer=hardware"; do
    run_case "render $f ${r:-default}" render 60 -- --bench-startup --new-window $r "$IMG/$f"
  done
done
run_case "render photo.jxl --lite" render 60 -- --bench-startup --new-window --lite "$IMG/photo.jxl"
run_case "render photo.jxl --lite --renderer=software" render 60 -- --bench-startup --new-window --lite --renderer=software "$IMG/photo.jxl"

# --- Scale factors (Slint) ---
for s in 1 1.25 1.5 2; do
  run_case "render photo.heic scale $s" render 60 SLINT_SCALE_FACTOR=$s -- --bench-startup --new-window "$IMG/photo.heic"
done

# --- Exotic file names ---
run_case "render unicode/emoji/RTL path" render 60 -- --bench-startup --new-window "$HOSTILE/Ünïcødé 写真 🎞 #%;'/фото é 😀 ‮rtl.jxl"
run_case "render leading-dot name" render 60 -- --bench-startup --new-window "$HOSTILE/.hidden leading dot.png"
run_case "render 204-char name" render 60 -- --bench-startup --new-window "$HOSTILE/$long.png"
run_case "render wrong extension (jxl as .png)" render 60 -- --bench-startup --new-window "$HOSTILE/photo-really-jxl.png"

# --- Hostile files: must not crash (error card stays up) ---
for f in truncated-photo.avif truncated-photo.heic truncated-photo.jxl truncated-anim.webp; do
  run_case "survive $f" survive 8 -- --new-window "$IMG/$f"
  run_case "survive $f software" survive 8 -- --new-window --renderer=software "$IMG/$f"
done
run_case "survive 0-byte file" survive 8 -- --new-window "$HOSTILE/empty.jpg"
run_case "survive random bytes .png" survive 8 -- --new-window "$HOSTILE/random.png"
run_case "survive directory named .jpg" survive 8 -- --new-window "$HOSTILE/folder.jpg"
run_case "survive missing file" survive 8 -- --new-window "$HOSTILE/does-not-exist.png"
run_case "survive no file" survive 8 -- --new-window

# --- Video, every backend, both renderers ---
for f in clip.mp4 clip-hevc.mkv truncated-clip.mp4; do
  for b in texture window software; do
    run_case "survive video $f backend=$b" survive 12 KINORA_VIDEO_BACKEND=$b -- --new-window "$VID/$f"
    run_case "survive video $f backend=$b software" survive 12 KINORA_VIDEO_BACKEND=$b -- --new-window --renderer=software "$VID/$f"
  done
done

{
  echo "## QA desktop smoke: $(uname -s 2>/dev/null) $(uname -m 2>/dev/null) — $((TOTAL - FAILS))/$TOTAL passed"
  echo
  cat "$RESULTS"
} > "$OUT/summary.md"
[ -n "${GITHUB_STEP_SUMMARY:-}" ] && cat "$OUT/summary.md" >> "$GITHUB_STEP_SUMMARY"
echo "$((TOTAL - FAILS))/$TOTAL passed"
[ "$FAILS" -eq 0 ]
