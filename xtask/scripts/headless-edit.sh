#!/usr/bin/env bash
# Scripted Phase 6 test under Xvfb (Linux): edit mode — crop by dragging a handle,
# rotate, a slider drag, undo/redo, Save a copy (EXIF kept, original untouched), lossless
# rotation of a JPEG, leaving with unsaved edits (Discard), Save over the original with its
# confirmation, and a HEIC original saved as a copy.
#
# Usage: headless-edit.sh <kinora binary> <test_data/images> <output dir> <image_info binary>
# Needs python3 with Pillow to write a JPEG with EXIF + GPS (skipped otherwise).
# Prints PASS/FAIL per check; exits non-zero on the first failure. Also prints the
# preview frame times (`edit preview` lines) for docs/perf.md.
set -euo pipefail
BIN=$(realpath "$1"); IMAGES=$(realpath "$2"); OUT=$(realpath -m "$3"); INFO=$(realpath "$4")
rm -rf "$OUT"; mkdir -p "$OUT"
PHOTOS="$OUT/photos"; mkdir -p "$PHOTOS" "$OUT/kinora"
if python3 -c "import PIL" 2>/dev/null; then
  python3 - "$PHOTOS/photo.jpg" <<'EOF'
import sys
from PIL import Image
w, h = 3000, 2000
im = Image.new("RGB", (w, h))
px = im.load()
for y in range(0, h, 4):
    for x in range(0, w, 4):
        c = (x * 255 // w, y * 255 // h, 128)
        for dy in range(4):
            for dx in range(4):
                px[x + dx, y + dy] = c
ex = Image.Exif()
ex[0x010F] = "KinoraTest"; ex[0x0110] = "Cam 1"; ex[0x0112] = 1
ex[0x8825] = {1: "N", 2: (52.0, 22.0, 1.0), 3: "E", 4: (4.0, 53.0, 30.0)}
im.save(sys.argv[1], quality=90, exif=ex)
EOF
  HAVE_EXIF=1
else
  convert "$IMAGES/source.png" -resize 3000x2000! -quality 90 "$PHOTOS/photo.jpg"
  HAVE_EXIF=0
fi
cp "$IMAGES/photo.heic" "$PHOTOS/z-phone.heic"
ORIGINAL_SUM=$(md5sum "$PHOTOS/photo.jpg" | cut -d' ' -f1)

DISPLAY_NUM=:${KINORA_XVFB_DISPLAY:-94}
Xvfb "$DISPLAY_NUM" -screen 0 1366x768x24 -nolisten tcp &
XVFB=$!
APP=
cleanup() { [ -n "$APP" ] && kill "$APP" 2>/dev/null; kill $XVFB 2>/dev/null || true; }
trap cleanup EXIT
sleep 1
export DISPLAY=$DISPLAY_NUM KINORA_CONFIG_DIR="$OUT/kinora" RUST_LOG=info,kinora_bench=debug
printf 'theme = "dark"\nlite-mode = false\n' > "$KINORA_CONFIG_DIR/settings.toml"

STEP=0
shot() { STEP=$((STEP + 1)); import -window root "$OUT/$(printf '%02d' $STEP)-$1.png"; }
pass() { echo "PASS: $1"; }
fail() { echo "FAIL: $1"; shot failure; echo "--- log"; tail -30 "$OUT/kinora.log"; exit 1; }
alive() { kill -0 "$APP" 2>/dev/null || fail "kinora exited early"; }
log() { sed 's/\x1b\[[0-9;]*m//g' "$OUT/kinora.log"; }
wait_log() { # wait_log <seconds> <regex>: until the log has a new match
  local limit=$1 pattern=$2 before; before=${3:-0}
  for _ in $(seq 1 $((limit * 10))); do
    [ "$(log | grep -cE "$pattern")" -gt "$before" ] && return 0; sleep 0.1
  done
  return 1
}
count() { log | grep -cE "$1" || true; }
title() { xdotool getwindowname "$WIN"; }
drag() { # drag x0 y0 x1 y1: press, move in 10 steps, release
  xdotool mousemove "$1" "$2" mousedown 1; sleep 0.1
  for i in $(seq 1 10); do
    xdotool mousemove $(( $1 + ($3 - $1) * i / 10 )) $(( $2 + ($4 - $2) * i / 10 )); sleep 0.03
  done
  xdotool mouseup 1; sleep 0.5
}
enter_edit() { # E works once the photo is decoded: retry while it is still loading
  local n; n=$(count "edit mode")
  for _ in 1 2 3 4; do
    xdotool key e
    if wait_log 4 "edit mode" "$n"; then sleep 1.5; return 0; fi
  done
  fail "E enters edit mode"
}

"$BIN" --new-window ${KINORA_TEST_ARGS:---renderer=hardware} "$PHOTOS/photo.jpg" > "$OUT/kinora.log" 2>&1 &
APP=$!
sleep 4
WIN=$(xdotool search --sync --name Kinora | head -1)
xdotool windowsize "$WIN" 1366 740 || true; xdotool windowmove "$WIN" 0 0 || true; sleep 1
xdotool windowfocus --sync "$WIN" 2>/dev/null || true
xdotool mousemove 683 300; sleep 2
alive

# Canvas geometry at 1366×740 (UI_SPEC §3.8): a 3:2 photo is shown 930×620 at (58, 72).
enter_edit; shot edit-crop
pass "edit mode opened"
# --- Crop: drag the top-left handle 10 % inwards, then rotate right.
drag 58 72 151 134; shot cropped
xdotool key r; sleep 1; shot rotated
# --- Adjust: drag Brightness to the right; undo and redo it.
xdotool key a; sleep 1
drag 1205 137 1290 137; shot adjusted
before=$(count "edit preview")
xdotool key ctrl+z; sleep 0.8; xdotool key ctrl+y; sleep 0.8
[ "$(count "edit preview")" -gt "$before" ] || fail "Ctrl+Z / Ctrl+Y re-render the preview"
pass "crop drag, rotate, slider drag, undo/redo"
# --- Save a copy.
n=$(count "edit saved")
xdotool key ctrl+s
wait_log 20 "edit saved" "$n" || fail "Ctrl+S saves a copy"
COPY="$PHOTOS/photo (edited).jpg"
[ -f "$COPY" ] || fail "copy written as 'photo (edited).jpg'"
INFO_OUT=$("$INFO" "$COPY")
echo "  copy: $INFO_OUT"
echo "$INFO_OUT" | grep -qE "^1800x2700 " || fail "copy is cropped 10 % and rotated: 1800x2700 ($INFO_OUT)"
echo "$INFO_OUT" | grep -q "orientation=Normal" || fail "orientation reset after re-encoding"
if [ "$HAVE_EXIF" = 1 ]; then
  echo "$INFO_OUT" | grep -q "exif=yes gps=yes" || fail "EXIF and GPS kept in the copy"
fi
[ "$(md5sum "$PHOTOS/photo.jpg" | cut -d' ' -f1)" = "$ORIGINAL_SUM" ] || fail "original untouched"
[ -z "$(find "$PHOTOS" -name '*.kinora-tmp*' -o -name '.*tmp*')" ] || fail "no temporary files left"
sleep 1; shot saved-copy
[ "$(title)" = "photo (edited).jpg – Kinora" ] || fail "the copy is shown after saving (title: $(title))"
pass "Save a copy: cropped + rotated, EXIF/GPS kept, original untouched, copy shown"

# --- Unsaved edits: Esc asks; Discard (← from the default button) leaves without saving.
xdotool key Home; sleep 1.5
enter_edit
xdotool key r; sleep 0.8
xdotool key Escape; sleep 0.8; shot unsaved-dialog
xdotool key Left; sleep 0.2; xdotool key Return; sleep 1
[ "$(find "$PHOTOS" -name '*.jpg' | wc -l)" = 2 ] || fail "Discard saves nothing"
pass "Esc with unsaved edits asks; Discard leaves without saving"

# --- Lossless rotation: rotate only, Save a copy → no re-encoding.
enter_edit
xdotool key r; sleep 0.8
n=$(count "edit saved")
xdotool key ctrl+s
wait_log 20 "edit saved" "$n" || fail "rotation-only save"
log | grep "edit saved" | tail -1 | grep -q "LosslessJpeg" || fail "rotation-only JPEG saved losslessly ($(log | grep 'edit saved' | tail -1))"
pass "rotation-only JPEG edit saved without re-encoding"

# --- Save over the original (asks once), from the edit bar's Save button.
# Name order: "photo (edited) (edited).jpg", "photo (edited).jpg", "photo.jpg", "z-phone.heic".
xdotool key End; sleep 1.5; xdotool key Left; sleep 1.5
[ "$(title)" = "photo.jpg – Kinora" ] || fail "original shown again (title: $(title))"
enter_edit
xdotool key R; sleep 0.8
n=$(count "edit saved")
xdotool mousemove 1217 24 click 1; sleep 1; shot overwrite-dialog
xdotool key Return
wait_log 20 "edit saved" "$n" || fail "Save over the original"
[ "$(md5sum "$PHOTOS/photo.jpg" | cut -d' ' -f1)" != "$ORIGINAL_SUM" ] || fail "original replaced"
"$INFO" "$PHOTOS/photo.jpg" | grep -q "^2000x3000 " || fail "replaced original is rotated ($("$INFO" "$PHOTOS/photo.jpg"))"
pass "Save (replace) asks, then replaces the original atomically"

# --- HEIC original: no Save button, the copy is a JPEG.
xdotool key End; sleep 2
[ "$(title)" = "z-phone.heic – Kinora" ] || fail "HEIC shown (title: $(title))"
enter_edit; shot heic-edit
xdotool key a; sleep 0.5; drag 1205 196 1260 196
n=$(count "edit saved")
xdotool key ctrl+s
wait_log 20 "edit saved" "$n" || fail "HEIC edit saved"
[ -f "$PHOTOS/z-phone (edited).jpg" ] || fail "HEIC saved as 'z-phone (edited).jpg' ($(ls "$PHOTOS"))"
pass "HEIC original saved as a JPEG copy"

# --- Ctrl+Q with unsaved edits asks instead of quitting; Esc keeps editing.
enter_edit
xdotool key r; sleep 0.5; xdotool key ctrl+q; sleep 1
alive; shot quit-asks
xdotool key Escape; sleep 0.5
alive
pass "Ctrl+Q with unsaved edits asks first"
xdotool key ctrl+q; sleep 0.8; xdotool key Left; sleep 0.2; xdotool key Return; sleep 1.5
kill -0 "$APP" 2>/dev/null && fail "Discard from the quit question closes Kinora"
APP=
pass "Discard from the quit question closes Kinora"

echo "--- preview frames"
log | grep -E "edit preview stats" || true
log | grep "edit preview ms" | sed -E 's/.*ms="([0-9.]+)".*w=([0-9]+) h=([0-9]+).*/\1 \2x\3/' | sort -n | awk '{a[NR]=$1} END {if (NR) printf "  %d frames, median %.1f ms, max %.1f ms\n", NR, a[int((NR+1)/2)], a[NR]}'
echo "all edit checks passed; screenshots in $OUT"
