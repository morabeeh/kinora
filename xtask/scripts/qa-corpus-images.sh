#!/usr/bin/env bash
# Hostile image corpus for QA of kinora_decode (docs/qa/corpus.md). Never commit the output.
#
#   qa-corpus-images.sh gen <out dir>                 # generate <out>/files + <out>/expect.tsv
#   qa-corpus-images.sh run <out dir> [probe args…]   # decode every file through qa_probe
#   qa-corpus-images.sh app <out dir> <kinora binary> # open every file in the real app (Xvfb)
#
# Needs: python3 + Pillow + numpy, ImageMagick 6 (convert), cjpeg/jpegtran (libjpeg-turbo-progs),
# heif-enc (libheif-examples), avifenc (libavif-bin), cjxl (libjxl-tools), cwebp/img2webp
# (webp), exiftool, gifsicle. Missing tools only skip their files (listed in skipped.txt).
# `run` builds the qa_probe example (release) and runs each file under `prlimit --as` and
# `timeout`, so a hang, an OOM or a panic shows up as a row of its own in results.tsv.
# Env: QA_MEM (address-space limit, default 6G), QA_TIMEOUT (seconds, default 10),
# QA_SEEDS (bit-flip copies per base file, default 12), QA_APP_SKIP (regex, `app` only),
# QA_APP_ONLY (regex, `app` only), QA_APP_ISOLATE=1 (`app`: each file alone in a folder).
set -euo pipefail
MODE=${1:?usage: qa-corpus-images.sh gen|run|app <out dir> …}
OUT=${2:?out dir}
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
QA_MEM=${QA_MEM:-6G}
QA_TIMEOUT=${QA_TIMEOUT:-10}
export QA_SEEDS=${QA_SEEDS:-12}

gen() {
  rm -rf "$OUT/files" "$OUT/work"
  mkdir -p "$OUT/files" "$OUT/work"
  (cd "$ROOT" && cargo build -q --release -p kinora_decode --example qa_probe)
  export QA_PROBE="$ROOT/target/release/examples/qa_probe"
  # The generator is plain Python; run isolated (-I) from a neutral directory.
  (cd "$OUT/work" && python3 -I "$ROOT/xtask/scripts/qa_corpus_gen.py" "$OUT")
  # Special files: a directory, a FIFO and a dangling symlink with image names.
  mkdir -p "$OUT/files/special-directory.jpg"
  mkfifo "$OUT/files/special-fifo.png"
  ln -sf /nonexistent/target.png "$OUT/files/special-dangling-link.png"
  ln -sf special-loop-b.jpg "$OUT/files/special-loop-a.jpg"
  ln -sf special-loop-a.jpg "$OUT/files/special-loop-b.jpg"
  printf 'special-directory.jpg\terr\tdirectory with an image name\n' >> "$OUT/expect.tsv"
  printf 'special-fifo.png\terr\tFIFO: must not block for ever\n' >> "$OUT/expect.tsv"
  printf 'special-dangling-link.png\terr\tdangling symlink\n' >> "$OUT/expect.tsv"
  printf 'special-loop-a.jpg\terr\tsymlink loop\n' >> "$OUT/expect.tsv"
  printf 'special-loop-b.jpg\terr\tsymlink loop\n' >> "$OUT/expect.tsv"
  echo "corpus: $(find "$OUT/files" -mindepth 1 -maxdepth 1 | wc -l) files in $OUT/files"
}

# Classifies one probe line against its expectation. Prints PASS/FAIL + reason.
judge() {
  python3 -I - "$@" <<'PY'
import sys
name, expect, status, line = sys.argv[1:5]
cols = line.split("\t")
kind = cols[0] if cols else ""
def field(prefix):
    for c in cols:
        if c.startswith(prefix):
            return c[len(prefix):]
    return ""
fail = None
if status == "timeout":
    fail = "HANG (timeout)"
elif status == "oom":
    fail = "OOM / abort under the memory limit"
elif status == "crash":
    fail = "CRASH (signal / abort)"
elif kind not in ("ok", "err", "none"):
    fail = "no result line"
else:
    for want in expect.split(";"):
        if want in ("any", ""):
            continue
        if want == "ok" and kind != "ok":
            fail = "expected a picture, got: " + (cols[-1] if cols else "")
        elif want == "err" and kind == "ok":
            fail = "expected an error, got a picture"
        elif want.startswith("quad="):
            if kind != "ok":
                fail = "expected a picture, got: " + cols[-1]
            elif field("quad=") != want[5:]:
                fail = f"wrong orientation/colours: quad={field('quad=')} want {want[5:]}"
        elif want.startswith("rgb="):
            if kind != "ok":
                fail = "expected a picture, got: " + cols[-1]
            else:
                got = [int(v) for v in field("centre=").split(",")[:3]]
                exp = [int(v) for v in want[4:].split(",")]
                if max(abs(a - b) for a, b in zip(got, exp)) > 8:
                    fail = f"wrong colour: centre={got} want {exp}"
        elif want.startswith("last="):
            got = field("last=")
            if got in ("", "-"):
                fail = "expected animation frames"
            else:
                g = [int(v) for v in got.split(",")[:3]]
                exp = [int(v) for v in want[5:].split(",")]
                if max(abs(a - b) for a, b in zip(g, exp)) > 8:
                    fail = f"wrong colour in the animation: last={g} want {exp}"
        elif want.startswith("frames>="):
            n = int(field("frames=") or 0)
            if n < int(want[8:]):
                fail = f"expected >= {want[8:]} frames, got {n}"
        elif want.startswith("frames="):
            if field("frames=") != want[7:]:
                fail = f"expected {want[7:]} frames, got {field('frames=')}"
        elif want.startswith("size="):
            if kind != "ok" or cols[2] != want[5:]:
                fail = f"expected size {want[5:]}, got {cols[2] if len(cols) > 2 else '-'}"
        elif want.startswith("msg~"):
            if want[4:].lower() not in line.lower():
                fail = f"error message lacks '{want[4:]}': {cols[-1]}"
        elif want.startswith("maxms="):
            ms = int(field("ms=") or 0)
            if ms > int(want[6:]):
                fail = f"too slow: {ms} ms > {want[6:]} ms"
if kind == "err" and not fail:
    msg = cols[-1]
    if "0 × 0 pixels" in msg:
        fail = "unhelpful error: " + msg
print(("FAIL\t" + fail) if fail else "PASS\t")
PY
}

run() {
  (cd "$ROOT" && cargo build -q --release -p kinora_decode --example qa_probe)
  local probe="$ROOT/target/release/examples/qa_probe"
  local results="$OUT/results${QA_TAG:-}.tsv"
  shift 2
  : > "$results"
  local pass=0 fail=0
  while IFS=$'\t' read -r name expect note; do
    [ -n "$name" ] || continue
    local file="$OUT/files/$name" line status=ok rc=0 start end
    start=$(date +%s%N)
    line=$(timeout -s KILL "$QA_TIMEOUT" prlimit --as="$(numfmt --from=iec "$QA_MEM")" \
      "$probe" probe "$file" "$@" 2>"$OUT/work/stderr.txt") || rc=$?
    end=$(date +%s%N)
    if [ "$rc" -eq 137 ]; then status=timeout
    elif [ "$rc" -ne 0 ]; then
      if grep -q -E "memory allocation|out of memory|Cannot allocate" "$OUT/work/stderr.txt"; then status=oom; else status=crash; fi
      line="$line $(tr '\n' ' ' < "$OUT/work/stderr.txt" | head -c 300)"
    fi
    if grep -q "panicked" "$OUT/work/stderr.txt" 2>/dev/null; then
      # A caught panic still means a decoder bug worth knowing about (it becomes "damaged").
      note="$note [caught panic: $(grep -m1 panicked "$OUT/work/stderr.txt" | head -c 200)]"
    fi
    local verdict
    verdict=$(judge "$name" "$expect" "$status" "$line")
    case $verdict in PASS*) pass=$((pass + 1));; *) fail=$((fail + 1));; esac
    printf '%s\t%s\t%s\t%s\twall_ms=%s\t%s\t%s\n' "${verdict%%$'\t'*}" "$name" "$expect" \
      "${verdict#*$'\t'}" "$(( (end - start) / 1000000 ))" "$line" "$note" >> "$results"
  done < "$OUT/expect.tsv"
  echo "pass=$pass fail=$fail (details: $results)"
  grep "^FAIL" "$results" | cut -f2,4 | head -100 || true
}

# Opens every corpus file in the release app under Xvfb with a memory limit, one start per
# file, and checks it is still alive (and responsive to Ctrl+Q) after a few seconds.
app() {
  local bin=${3:?kinora binary}
  local results="$OUT/app-results.tsv"
  : > "$results"
  local display=:${KINORA_XVFB_DISPLAY:-97}
  Xvfb "$display" -screen 0 1280x720x24 -nolisten tcp &
  local xvfb=$!
  trap 'kill $xvfb 2>/dev/null || true; wait $xvfb 2>/dev/null || true' RETURN
  sleep 1
  local pass=0 fail=0
  while IFS=$'\t' read -r name expect note; do
    [ -n "$name" ] || continue
    # QA_APP_SKIP: regex of names to skip (e.g. '^(flip|trunc)-' for a faster pass).
    if [ -n "${QA_APP_SKIP:-}" ] && [[ $name =~ $QA_APP_SKIP ]]; then continue; fi
    if [ -n "${QA_APP_ONLY:-}" ] && ! [[ $name =~ $QA_APP_ONLY ]]; then continue; fi
    local file="$OUT/files/$name" cfg="$OUT/work/app-config"
    rm -rf "$cfg"
    # QA_APP_ISOLATE=1: open each file alone in its own folder, so filmstrip thumbnails and
    # preloading of *neighbouring* hostile files do not mix into the result.
    if [ "${QA_APP_ISOLATE:-0}" = 1 ]; then
      rm -rf "$OUT/work/iso" && mkdir -p "$OUT/work/iso"
      cp -a "$file" "$OUT/work/iso/" 2>/dev/null || true
      file="$OUT/work/iso/$name"
    fi
    DISPLAY=$display KINORA_CONFIG_DIR=$cfg prlimit --as="$(numfmt --from=iec "$QA_MEM")" \
      "$bin" --new-window "$file" > "$OUT/work/app.log" 2>&1 &
    local pid=$! verdict=PASS why=""
    local waited=0
    while [ $waited -lt 40 ] && kill -0 $pid 2>/dev/null; do
      if DISPLAY=$display xdotool search --name Kinora >/dev/null 2>&1; then break; fi
      sleep 0.25; waited=$((waited + 1))
    done
    sleep 2.5
    if ! kill -0 $pid 2>/dev/null; then
      verdict=FAIL; why="exited early: $(tail -c 300 "$OUT/work/app.log" | tr '\n' ' ')"
    else
      local win
      win=$(DISPLAY=$display xdotool search --name Kinora 2>/dev/null | head -1 || true)
      [ -n "$win" ] && DISPLAY=$display xdotool windowfocus --sync "$win" 2>/dev/null || true
      DISPLAY=$display xdotool key ctrl+q 2>/dev/null || true
      local n=0
      while [ $n -lt 40 ] && kill -0 $pid 2>/dev/null; do sleep 0.25; n=$((n + 1)); done
      if kill -0 $pid 2>/dev/null; then
        verdict=FAIL; why="did not quit within 10 s of Ctrl+Q (UI hung?)"
        kill -9 $pid 2>/dev/null || true
      fi
    fi
    wait $pid 2>/dev/null || true
    if grep -q "panicked" "$OUT/work/app.log"; then
      # A caught (or parked) decoder panic is worth knowing about, but only a dead or hung
      # app is a failure.
      why="$why [caught panic: $(grep -m1 -o 'panicked at [^ ]*' "$OUT/work/app.log" | head -c 160)]"
    fi
    case $verdict in PASS) pass=$((pass + 1));; *) fail=$((fail + 1));; esac
    printf '%s\t%s\t%s\n' "$verdict" "$name" "$why" >> "$results"
  done < "$OUT/expect.tsv"
  echo "app: pass=$pass fail=$fail (details: $results)"
  grep "^FAIL" "$results" | head -50 || true
}

case $MODE in
  gen) gen ;;
  run) run "$@" ;;
  app) app "$@" ;;
  *) echo "unknown mode $MODE" >&2; exit 2 ;;
esac
