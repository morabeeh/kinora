#!/usr/bin/env bash
# Scripted Phase 5 test under Xvfb (Linux): Open with, Delete → Trash + Undo, Rename (F2),
# live folder watching, Copy / Copy path, Show in folder, Set as wallpaper.
#
# Usage: headless-file-actions.sh <kinora binary> <image folder> <output dir> [clipboard_read binary]
#
# Everything runs in a private sandbox: a temporary photo folder, XDG data/config
# folders with two fake applications (`.desktop` files whose Exec writes its arguments
# to a log), and fake `xdg-open` / `gsettings` programs first in PATH that log their
# arguments instead of touching a desktop. Each check prints PASS or FAIL; the script
# exits non-zero on the first failure. Screenshots of every step go to the output dir.
set -euo pipefail
BIN=$(realpath "$1"); IMAGES=$(realpath "$2"); OUT=$(realpath -m "$3"); CLIP=${4:-}
rm -rf "$OUT"; mkdir -p "$OUT"
SANDBOX="$OUT/sandbox"
PHOTOS="$SANDBOX/photos"
mkdir -p "$PHOTOS" "$SANDBOX/data/applications" "$SANDBOX/config" "$SANDBOX/bin" "$SANDBOX/kinora"
# Four photos (PNG sources are fine: the app sniffs content).
for name in a-beach b-forest c-city d-snow; do cp "$IMAGES/source.png" "$PHOTOS/$name.png"; done
cp "$IMAGES/photo.avif" "$PHOTOS/e-night.avif"
cp "$IMAGES/truncated-photo.heic" "$PHOTOS/f-broken.heic"

# Fake apps for "Open with". Viewer Two is the default for image/png.
for app in viewer-one viewer-two; do
  cat > "$SANDBOX/bin/$app" <<EOF
#!/bin/sh
echo "$app \$*" >> "$SANDBOX/launched.log"
EOF
  chmod +x "$SANDBOX/bin/$app"
done
cat > "$SANDBOX/data/applications/viewer-one.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Viewer One
Exec=$SANDBOX/bin/viewer-one --open %f
MimeType=image/png;image/avif;image/heic;
EOF
cat > "$SANDBOX/data/applications/viewer-two.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Viewer Two
Exec="$SANDBOX/bin/viewer-two" %U
MimeType=image/png;
EOF
printf '[Default Applications]\nimage/png=viewer-two.desktop;\n' > "$SANDBOX/config/mimeapps.list"
# Fake desktop tools.
for tool in xdg-open gsettings; do
  cat > "$SANDBOX/bin/$tool" <<EOF
#!/bin/sh
echo "$tool \$*" >> "$SANDBOX/tools.log"
EOF
  chmod +x "$SANDBOX/bin/$tool"
done
: > "$SANDBOX/launched.log"; : > "$SANDBOX/tools.log"

DISPLAY_NUM=:${KINORA_XVFB_DISPLAY:-97}
Xvfb "$DISPLAY_NUM" -screen 0 1366x768x24 -nolisten tcp &
XVFB=$!
APP=
cleanup() { [ -n "$APP" ] && kill "$APP" 2>/dev/null; kill $XVFB 2>/dev/null || true; }
trap cleanup EXIT
sleep 1
export DISPLAY=$DISPLAY_NUM
export KINORA_CONFIG_DIR="$SANDBOX/kinora"
export XDG_DATA_HOME="$SANDBOX/data" XDG_DATA_DIRS="$SANDBOX/none" XDG_CONFIG_HOME="$SANDBOX/config"
export XDG_CONFIG_DIRS="$SANDBOX/none" XDG_CURRENT_DESKTOP=X-Cinnamon
export PATH="$SANDBOX/bin:$PATH"
# No session bus here: Show in folder must fall back to xdg-open.
unset DBUS_SESSION_BUS_ADDRESS
printf 'theme = "dark"\nlite-mode = false\nconfirm-delete = true\n' > "$KINORA_CONFIG_DIR/settings.toml"

STEP=0
shot() { STEP=$((STEP + 1)); import -window root "$OUT/$(printf '%02d' $STEP)-$1.png"; }
pass() { echo "PASS: $1"; }
fail() { echo "FAIL: $1"; shot "failure"; echo "--- log"; tail -40 "$OUT/kinora.log"; exit 1; }
alive() { kill -0 "$APP" 2>/dev/null || fail "kinora exited early"; }
title() { xdotool getwindowname "$WIN"; }
wait_for() { # wait_for <seconds> <command…>: retry until the command succeeds
  local limit=$1; shift
  for _ in $(seq 1 $((limit * 10))); do if "$@" >/dev/null 2>&1; then return 0; fi; sleep 0.1; done
  return 1
}
title_is() { [ "$(title)" = "$1 – Kinora" ]; }
click() { xdotool mousemove "$1" "$2" click 1; }

"$BIN" --new-window ${KINORA_TEST_ARGS:---renderer=hardware} "$PHOTOS/a-beach.png" > "$OUT/kinora.log" 2>&1 &
APP=$!
sleep 4
WIN=$(xdotool search --sync --name Kinora | head -1)
xdotool windowsize "$WIN" 1366 740 || true
xdotool windowmove "$WIN" 0 0 || true
sleep 1
xdotool windowfocus --sync "$WIN" 2>/dev/null || true
xdotool mousemove 683 300; sleep 0.8
alive; shot start
wait_for 5 title_is a-beach.png || fail "first photo shown (title: $(title))"
pass "opened a-beach.png"

# --- Open with: top-bar button (wide layout: Delete, Info, Open with, Filmstrip, ⋯, ⛶).
OPEN_WITH_X=${KINORA_OPEN_WITH_X:-1180}
click "$OPEN_WITH_X" 24; sleep 1.2; shot open-with-menu; alive
# Default (Viewer Two) is the first row; rows are 36 px from y = 48 + 4 + 4.
click 1250 $((48 + 8 + 18)); sleep 1.5; alive
wait_for 5 grep -q "viewer-two file://$PHOTOS/a-beach.png" "$SANDBOX/launched.log" \
  || fail "Open with → Viewer Two (launched: $(cat "$SANDBOX/launched.log"))"
pass "Open with launched the default app with a file:// URI (%U)"
# The choice is remembered and the other app works with %f.
click "$OPEN_WITH_X" 24; sleep 1.2; shot open-with-again
click 1250 $((48 + 8 + 36 + 18)); sleep 1.5
wait_for 5 grep -q "viewer-one --open $PHOTOS/a-beach.png" "$SANDBOX/launched.log" \
  || fail "Open with → Viewer One (launched: $(cat "$SANDBOX/launched.log"))"
pass "Open with launched the second app with a path (%f)"
grep -q 'image/png' "$KINORA_CONFIG_DIR/settings.toml" && grep -q 'viewer-one.desktop' "$KINORA_CONFIG_DIR/settings.toml" \
  || fail "Open with choice remembered in settings.toml"
pass "Open with history saved"

# --- Rename (F2): the name without extension is selected; typing replaces it.
xdotool key F2; sleep 0.8; shot rename-field; alive
xdotool type --delay 40 "golden-beach"; sleep 0.3; xdotool key Return; sleep 1
[ -f "$PHOTOS/golden-beach.png" ] && [ ! -e "$PHOTOS/a-beach.png" ] || fail "file renamed on disk"
wait_for 5 title_is golden-beach.png || fail "title shows the new name (title: $(title))"
shot renamed
pass "Rename (F2) renamed the file and updated the view in place"
# Esc cancels a rename.
xdotool key F2; sleep 0.6; xdotool type "nope"; xdotool key Escape; sleep 0.8
[ -f "$PHOTOS/golden-beach.png" ] || fail "Esc cancels the rename"
pass "Esc cancels the rename"
# The renamed file moved to its new place in name order: b-forest … golden-beach.
xdotool key Home; sleep 1
wait_for 5 title_is b-forest.png || fail "list re-sorted after rename: first (title: $(title))"
xdotool key End; sleep 1
wait_for 5 title_is golden-beach.png || fail "list re-sorted after rename: last (title: $(title))"
pass "the renamed item was re-sorted in the list"

# --- Delete → Trash (with confirmation) and Undo.
xdotool key Home; sleep 1
wait_for 5 title_is b-forest.png || fail "first item is b-forest.png (title: $(title))"
xdotool key Delete; sleep 0.8; shot delete-confirm; alive
xdotool key Return; sleep 1.5; shot deleted
[ ! -e "$PHOTOS/b-forest.png" ] || fail "deleted file left the folder"
[ -f "$SANDBOX/data/Trash/files/b-forest.png" ] || fail "deleted file is in the Trash"
grep -q "Path=$PHOTOS/b-forest.png" "$SANDBOX/data/Trash/info/b-forest.png.trashinfo" || fail "trashinfo has the original path"
wait_for 5 title_is c-city.png || fail "next item shown after delete (title: $(title))"
pass "Delete moved the file to the Trash and showed the next item"
xdotool key ctrl+z; sleep 1.5; shot undone
[ -f "$PHOTOS/b-forest.png" ] || fail "Undo restored the file"
[ ! -e "$SANDBOX/data/Trash/info/b-forest.png.trashinfo" ] || fail "Undo removed the trashinfo"
wait_for 5 title_is b-forest.png || fail "restored item shown (title: $(title))"
pass "Ctrl+Z restored the file and showed it"
# "Don't ask again": Tab to the check box, Space, Enter… the dialog's focus order is
# check box → Cancel → Move to Trash; Enter on the check box toggles it.
xdotool key Delete; sleep 0.8
xdotool key Tab; sleep 0.2; xdotool key space; sleep 0.2; xdotool key Tab Tab; sleep 0.2; xdotool key Return; sleep 1.5
[ ! -e "$PHOTOS/b-forest.png" ] || fail "second delete"
grep -q 'confirm-delete = false' "$KINORA_CONFIG_DIR/settings.toml" || fail "Don't ask again saved"
pass "Don't ask again turned the confirmation off"
xdotool key ctrl+z; sleep 1.5
xdotool key Delete; sleep 1.5; shot delete-no-confirm
[ ! -e "$PHOTOS/b-forest.png" ] || fail "delete without confirmation"
pass "Del without confirmation"
xdotool key ctrl+z; sleep 1.5
[ -f "$PHOTOS/b-forest.png" ] || fail "second Undo"
pass "Undo again"

# --- Live folder watching: a file copied in appears, a file deleted outside disappears.
cp "$IMAGES/source.png" "$PHOTOS/z-new.png"; sleep 1.5
xdotool key End; sleep 1.2
wait_for 5 title_is z-new.png || fail "new file appears in the list (title: $(title))"
pass "a file added by another program shows up"
rm "$PHOTOS/z-new.png"; sleep 1.5
wait_for 5 bash -c "[ \"\$(xdotool getwindowname $WIN)\" != 'z-new.png – Kinora' ]" \
  || fail "the shown file disappeared from the list"
shot after-external-delete
pass "a file deleted by another program leaves the list (title: $(title))"

# --- Copy path / Copy image.
xdotool key Home; sleep 1
if [ -n "$CLIP" ]; then
  xdotool key ctrl+shift+c; sleep 0.8
  "$CLIP" | grep -q "text: $PHOTOS/b-forest.png" || fail "Copy path ($("$CLIP"))"
  pass "Ctrl+Shift+C copied the path"
  xdotool key ctrl+c; sleep 2.5; shot copied
  "$CLIP" | grep -q "image: " || fail "Copy image ($("$CLIP"))"
  pass "Ctrl+C copied the image ($("$CLIP" | grep image))"
fi

# --- Show in folder (no D-Bus here → xdg-open on the folder) and wallpaper (gsettings).
xdotool key ctrl+q; sleep 1; APP=
# The ⋯ menu entries are tested through their commands; reopen and use the menu.
"$BIN" --new-window ${KINORA_TEST_ARGS:---renderer=hardware} "$PHOTOS/c-city.png" > "$OUT/kinora-2.log" 2>&1 &
APP=$!
sleep 4
WIN=$(xdotool search --sync --name Kinora | head -1)
xdotool windowsize "$WIN" 1366 740 || true; xdotool windowmove "$WIN" 0 0 || true; sleep 1
xdotool windowfocus --sync "$WIN" 2>/dev/null || true
xdotool mousemove 683 300; sleep 0.5
MORE_X=${KINORA_MORE_X:-1300}
# Rows of the ⋯ menu for a photo at the wide width (see the 12-more-menu screenshot).
ROW_SHOW_IN_FOLDER=262; ROW_WALLPAPER=334
click "$MORE_X" 24; sleep 1; shot more-menu; alive
click 1150 $ROW_SHOW_IN_FOLDER; sleep 1.5
wait_for 5 grep -q "xdg-open $PHOTOS\$" "$SANDBOX/tools.log" \
  || fail "Show in folder fell back to xdg-open on the folder ($(cat "$SANDBOX/tools.log"))"
pass "Show in folder (no D-Bus file manager) opened the folder"
click "$MORE_X" 24; sleep 1; click 1150 $ROW_WALLPAPER; sleep 2
wait_for 5 grep -q "gsettings set org.cinnamon.desktop.background picture-uri file://$KINORA_CONFIG_DIR/data/wallpaper/wallpaper-.*\.png" "$SANDBOX/tools.log" \
  || fail "wallpaper set through Cinnamon's gsettings key ($(cat "$SANDBOX/tools.log"))"
pass "Set as wallpaper (PNG, copied to Kinora's data folder)"
# An AVIF is converted to JPEG first.
xdotool key End; sleep 1; xdotool key Left Left; sleep 1.5
wait_for 5 title_is e-night.avif || fail "e-night.avif shown (title: $(title))"
click "$MORE_X" 24; sleep 1; click 1150 $ROW_WALLPAPER; sleep 3
wait_for 8 grep -q "picture-uri file://$KINORA_CONFIG_DIR/data/wallpaper/wallpaper-.*\.jpg" "$SANDBOX/tools.log" \
  || fail "AVIF wallpaper converted to JPEG ($(cat "$SANDBOX/tools.log"))"
[ "$(find "$KINORA_CONFIG_DIR/data/wallpaper" -type f | wc -l)" = 1 ] || fail "only the newest wallpaper copy is kept"
pass "Set as wallpaper (AVIF → JPEG, older copy removed)"

# --- Error card: Open with… is focused, Enter opens the menu; Show in folder works too.
xdotool key Right; sleep 2
wait_for 5 title_is f-broken.heic || fail "broken file shown (title: $(title))"
shot error-card
xdotool key Return; sleep 1.5; shot error-open-with
click 1250 $((48 + 8 + 18)); sleep 1.5
wait_for 5 grep -q "f-broken.heic" "$SANDBOX/launched.log" || fail "Open with from the error card"
pass "the error card's Open with… (Enter) lists apps and launches one"

# --- Settings → Set Kinora as default viewer…
xdotool key ctrl+comma; sleep 1; shot settings-general
DEFAULT_X=${KINORA_DEFAULT_X:-1230}; DEFAULT_Y=${KINORA_DEFAULT_Y:-282}
if [ "$DEFAULT_Y" != 0 ]; then
  click "$DEFAULT_X" "$DEFAULT_Y"; sleep 1.5; shot default-viewer
  grep -q "image/png=io.github.morabeeh.Kinora.desktop;" "$SANDBOX/config/mimeapps.list" \
    || fail "mimeapps.list default ($(cat "$SANDBOX/config/mimeapps.list"))"
  grep -q "image/png=viewer-two.desktop" "$SANDBOX/config/mimeapps.list" && fail "old default replaced"
  [ -f "$SANDBOX/data/applications/io.github.morabeeh.Kinora.desktop" ] || fail "user .desktop written"
  grep -q "^Exec=$BIN %F" "$SANDBOX/data/applications/io.github.morabeeh.Kinora.desktop" || fail "Exec points at this program"
  pass "Set as default viewer wrote mimeapps.list and a user .desktop entry"
fi
xdotool key Escape; sleep 0.5
alive
xdotool key ctrl+q; sleep 1
kill -0 "$APP" 2>/dev/null && fail "Ctrl+Q quits"
APP=
grep -E "WARN|ERROR" "$OUT"/kinora*.log | grep -v -E "XSETTINGS|XRandR|0mm|xdg desktop settings|decode failed" || true
echo "all file-action checks passed; screenshots in $OUT"
