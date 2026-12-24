#!/usr/bin/env bash
# Checks the AppImage like a fresh Mint PC would, under Xvfb (Linux; CI and cloud sessions):
#  1. contents: binary, libmpv/libheif/libde265 + the HEVC plugin bundled as separate .so
#     files and found inside the bundle (RUNPATH), licences, AppRun runs our env hook;
#  2. `--bench-startup` renders photo.jxl and photo.heic (HEIC needs the bundled plugin);
#  3. headless-smoke.sh with the AppImage as the program (every test image);
#  4. programs Kinora starts — Open with (a fake .desktop app), Show in folder (xdg-open)
#     and Set as wallpaper (gsettings) — get the desktop's environment back: no APPDIR,
#     APPIMAGE, bundle paths or LIBHEIF_PLUGIN_PATH, and the original PATH / XDG_DATA_DIRS;
#     "Set as default viewer" writes Exec=<the .AppImage file>, not the temporary mount.
# Without FUSE (containers) the AppImage runs with --appimage-extract-and-run's
# environment switch (APPIMAGE_EXTRACT_AND_RUN=1); set KINORA_APPIMAGE_FUSE=1 to require FUSE.
# Usage: test-appimage.sh <Kinora-*.AppImage> <test_data> <output dir>
#
#        test-appimage.sh --clean <Kinora-*.AppImage> <test_data>
# runs as root inside a *fresh* Ubuntu 24.04 (CI: `docker run ubuntu:24.04`; or a chroot of
# ubuntu-base): installs only an X server and the libraries every desktop has (the ones
# linuxdeploy's exclude list leaves to the system), checks that libmpv/libheif/libde265/
# FFmpeg are NOT installed, then opens JPEG XL, HEIC and AVIF and plays a video.
set -euo pipefail
if [ "${1:-}" = --clean ]; then
  APPIMAGE_FILE=$(realpath "$2"); DATA=$(realpath "$3")
  export DEBIAN_FRONTEND=noninteractive APPIMAGE_EXTRACT_AND_RUN=1 HOME=${HOME:-/root}
  apt-get update -qq
  apt-get install -y -qq --no-install-recommends xvfb libgl1 libegl1 libgl1-mesa-dri \
    libfontconfig1 fonts-dejavu-core libxkbcommon-x11-0 libxcursor1 libxi6 libxrandr2 \
    libx11-xcb1 libasound2t64 libfribidi0 libharfbuzz0b libjack-jackd2-0 \
    libpipewire-0.3-0t64 libusb-1.0-0 >/dev/null
  for pkg in libmpv2 libheif1 libde265-0 libheif-plugin-libde265 libavcodec60 libass9; do
    ! dpkg -s "$pkg" >/dev/null 2>&1 || { echo "FAIL: $pkg must not be installed here"; exit 1; }
  done
  echo "PASS: clean system (no libmpv, libheif, libde265, FFmpeg)"
  Xvfb :90 -screen 0 1366x768x24 -nolisten tcp >/dev/null 2>&1 &
  XVFB=$!; trap 'kill $XVFB 2>/dev/null || true' EXIT; sleep 2; export DISPLAY=:90
  LOG=$(mktemp)
  for file in photo.jxl photo.heic photo.avif; do
    KINORA_CONFIG_DIR=$(mktemp -d) timeout 90 "$APPIMAGE_FILE" --bench-startup --new-window \
      --renderer=software "$DATA/images/$file" > "$LOG" 2>&1 || { cat "$LOG"; echo "FAIL: $file"; exit 1; }
    grep -q "BENCH first pixel" "$LOG" && ! grep "decode failed" "$LOG" \
      || { cat "$LOG"; echo "FAIL: $file rendered on a clean system"; exit 1; }
  done
  echo "PASS: JPEG XL, HEIC and AVIF open on a clean system"
  KINORA_CONFIG_DIR=$(mktemp -d) KINORA_VIDEO_BACKEND=software "$APPIMAGE_FILE" --new-window \
    --renderer=software "$DATA/videos/clip.mp4" > "$LOG" 2>&1 &
  APP=$!; sleep 10
  kill -0 $APP 2>/dev/null || { cat "$LOG"; echo "FAIL: kinora exited while playing"; exit 1; }
  kill $APP; wait $APP 2>/dev/null || true
  grep -q 'video backend started' "$LOG" || { cat "$LOG"; echo "FAIL: libmpv started"; exit 1; }
  echo "PASS: a video plays with the bundled libmpv on a clean system"
  exit 0
fi
APPIMAGE_FILE=$(realpath "$1"); DATA=$(realpath "$2"); OUT=$(realpath -m "$3")
IMAGES="$DATA/images"
rm -rf "$OUT"; mkdir -p "$OUT"
pass() { echo "PASS: $1"; }
fail() { echo "FAIL: $1"; [ -f "$OUT/kinora.log" ] && { echo "--- log"; tail -40 "$OUT/kinora.log"; }; exit 1; }
chmod +x "$APPIMAGE_FILE"
if [ "${KINORA_APPIMAGE_FUSE:-0}" != 1 ] && ! { [ -e /dev/fuse ] && ldconfig -p | grep -q 'libfuse\.so\.2'; } ; then
  export APPIMAGE_EXTRACT_AND_RUN=1
  echo "note: no FUSE 2 here; running the AppImage with APPIMAGE_EXTRACT_AND_RUN=1"
fi
echo "AppImage: $APPIMAGE_FILE ($(du -h "$APPIMAGE_FILE" | cut -f1), $(stat -c %s "$APPIMAGE_FILE") bytes)"

# --- 1. Contents.
(cd "$OUT" && "$APPIMAGE_FILE" --appimage-extract >/dev/null)
ROOT="$OUT/squashfs-root"
for f in usr/bin/kinora AppRun apprun-hooks/kinora-env.sh io.github.morabeeh.Kinora.desktop \
         usr/share/metainfo/io.github.morabeeh.Kinora.metainfo.xml \
         usr/lib/libheif/plugins/libheif-libde265.so \
         usr/share/doc/kinora/copyright usr/share/doc/kinora/LICENSE \
         usr/share/doc/kinora/licenses/LGPL-2.1 usr/share/doc/kinora/BUNDLED_LIBRARIES.txt; do
  [ -e "$ROOT/$f" ] || fail "bundle contains $f"
done
for lib in libmpv.so.2 libheif.so.1 libde265.so.0; do
  [ -f "$ROOT/usr/lib/$lib" ] || fail "$lib bundled as its own file in usr/lib"
  grep -q "^$lib" "$ROOT/usr/share/doc/kinora/BUNDLED_LIBRARIES.txt" || fail "$lib listed with its package"
done
[ -f "$ROOT/usr/share/doc/kinora/THIRD_PARTY_NOTICES.md" ] || echo "warning: no THIRD_PARTY_NOTICES.md (test build)"
ldd "$ROOT/usr/bin/kinora" > "$OUT/ldd.txt"
grep -q "libmpv.so.2 => $ROOT/" "$OUT/ldd.txt" || fail "kinora finds the bundled libmpv ($(grep mpv "$OUT/ldd.txt"))"
grep -q "libheif.so.1 => $ROOT/" "$OUT/ldd.txt" || fail "kinora finds the bundled libheif"
! grep -q "not found" "$OUT/ldd.txt" || fail "unresolved libraries: $(grep 'not found' "$OUT/ldd.txt")"
ldd "$ROOT/usr/lib/libheif/plugins/libheif-libde265.so" | grep -q "libde265.so.0 => $ROOT/" \
  || fail "the HEVC plugin finds the bundled libde265"
grep -q "apprun-hooks" "$ROOT/AppRun" || fail "AppRun sources the hooks"
pass "bundle contents: libraries dynamically linked from usr/lib, plugin, licences, env hook"
echo "bundled libraries: $(find "$ROOT/usr/lib" -name '*.so*' | wc -l)"

DISPLAY_NUM=:${KINORA_XVFB_DISPLAY:-96}
Xvfb "$DISPLAY_NUM" -screen 0 1366x768x24 -nolisten tcp &
XVFB=$!
APP=
cleanup() { [ -n "$APP" ] && kill "$APP" 2>/dev/null; kill $XVFB 2>/dev/null || true; }
trap cleanup EXIT
sleep 1
export DISPLAY=$DISPLAY_NUM

# --- 2. Start-up benchmark (exits by itself after the first pixel).
for file in photo.jxl photo.heic; do
  KINORA_CONFIG_DIR="$OUT/bench-$file" timeout 90 "$APPIMAGE_FILE" --bench-startup --new-window \
    --renderer=software "$IMAGES/$file" > "$OUT/bench-$file.log" 2>&1 \
    || { cat "$OUT/bench-$file.log"; fail "--bench-startup $file"; }
  grep "BENCH first pixel" "$OUT/bench-$file.log" || fail "first pixel drawn for $file"
  # A missing HEVC plugin shows as "decode failed … no decoder for HEVC" (logged as INFO).
  ! grep -E "decode failed" "$OUT/bench-$file.log" || fail "$file decoded (bundled libheif + plugin)"
done
pass "the AppImage starts and renders JPEG XL and HEIC"

# --- 3. Smoke test over every test image (its own Xvfb on another display).
kill $XVFB 2>/dev/null || true; wait $XVFB 2>/dev/null || true
KINORA_XVFB_DISPLAY=${KINORA_XVFB_DISPLAY:-96} bash "$(dirname "$0")/headless-smoke.sh" \
  "$APPIMAGE_FILE" "$IMAGES" "$OUT/smoke" --renderer=software
pass "the AppImage opens every test image (headless-smoke.sh)"

# --- 4. The environment of programs Kinora starts.
Xvfb "$DISPLAY_NUM" -screen 0 1366x768x24 -nolisten tcp &
XVFB=$!
sleep 1
SANDBOX="$OUT/sandbox"
PHOTOS="$SANDBOX/photos"
mkdir -p "$PHOTOS" "$SANDBOX/data/applications" "$SANDBOX/config" "$SANDBOX/bin" "$SANDBOX/kinora" "$SANDBOX/env"
cp "$IMAGES/source.png" "$PHOTOS/a-beach.png"
# Each fake program writes its whole environment to env/<name>.env.
for prog in env-dump xdg-open gsettings; do
  cat > "$SANDBOX/bin/$prog" <<EOF
#!/bin/sh
env | sort > "$SANDBOX/env/$prog.env"
echo "$prog \$*" >> "$SANDBOX/launched.log"
EOF
  chmod +x "$SANDBOX/bin/$prog"
done
cat > "$SANDBOX/data/applications/env-dump.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Env Dump
Exec=$SANDBOX/bin/env-dump %f
MimeType=image/png;
EOF
printf '[Default Applications]\nimage/png=env-dump.desktop;\n' > "$SANDBOX/config/mimeapps.list"
: > "$SANDBOX/launched.log"
export KINORA_CONFIG_DIR="$SANDBOX/kinora"
export XDG_DATA_HOME="$SANDBOX/data" XDG_DATA_DIRS="$SANDBOX/none:/usr/share" XDG_CONFIG_HOME="$SANDBOX/config"
export XDG_CONFIG_DIRS="$SANDBOX/none" XDG_CURRENT_DESKTOP=X-Cinnamon
export PATH="$SANDBOX/bin:$PATH"
ORIG_PATH=$PATH; ORIG_XDG_DATA_DIRS=$XDG_DATA_DIRS
unset DBUS_SESSION_BUS_ADDRESS LIBHEIF_PLUGIN_PATH LD_LIBRARY_PATH
# A variable the desktop already had must come back unchanged.
export GST_PLUGIN_SYSTEM_PATH=/usr/lib/x86_64-linux-gnu/gstreamer-1.0
printf 'theme = "dark"\nlite-mode = false\nconfirm-delete = true\n' > "$KINORA_CONFIG_DIR/settings.toml"
shot() { import -window root "$OUT/env-$1.png"; }
alive() { kill -0 "$APP" 2>/dev/null || fail "kinora exited early"; }
click() { xdotool mousemove "$1" "$2" click 1; }
wait_for() { local limit=$1; shift; for _ in $(seq 1 $((limit * 10))); do if "$@" >/dev/null 2>&1; then return 0; fi; sleep 0.1; done; return 1; }

"$APPIMAGE_FILE" --new-window --renderer=software "$PHOTOS/a-beach.png" > "$OUT/kinora.log" 2>&1 &
APP=$!
sleep 5
WIN=$(xdotool search --sync --name Kinora | head -1)
xdotool windowsize "$WIN" 1366 740 || true; xdotool windowmove "$WIN" 0 0 || true; sleep 1
xdotool windowfocus --sync "$WIN" 2>/dev/null || true
xdotool mousemove 683 300; sleep 0.8; alive; shot start
# Open with → the default (first row), as in headless-file-actions.sh.
OPEN_WITH_X=${KINORA_OPEN_WITH_X:-1180}
click "$OPEN_WITH_X" 24; sleep 1.2; shot open-with; alive
click 1250 $((48 + 8 + 18)); sleep 1.5
wait_for 8 test -s "$SANDBOX/env/env-dump.env" || fail "Open with started the fake app ($(cat "$SANDBOX/launched.log"))"
# ⋯ → Show in folder (no D-Bus → xdg-open) and Set as wallpaper (Cinnamon → gsettings).
MORE_X=${KINORA_MORE_X:-1300}; ROW_SHOW_IN_FOLDER=262; ROW_WALLPAPER=334
click "$MORE_X" 24; sleep 1; click 1150 $ROW_SHOW_IN_FOLDER; sleep 1.5
wait_for 8 test -s "$SANDBOX/env/xdg-open.env" || fail "Show in folder ran xdg-open ($(cat "$SANDBOX/launched.log"))"
click "$MORE_X" 24; sleep 1; click 1150 $ROW_WALLPAPER; sleep 2
wait_for 8 test -s "$SANDBOX/env/gsettings.env" || fail "Set as wallpaper ran gsettings ($(cat "$SANDBOX/launched.log"))"
shot after
# Kinora itself runs with the AppImage's variables, so the checks below mean something.
# ($APP is the AppImage runtime; the app is its child, started as AppRun.wrapped → usr/bin/kinora.)
KPID=$(pgrep -n -f "AppRun\.wrapped|usr/bin/kinora" || true)
[ -n "$KPID" ] && tr '\0' '\n' < "/proc/$KPID/environ" > "$OUT/kinora.env" || fail "found Kinora's process"
grep -q "^APPDIR=" "$OUT/kinora.env" && grep -q "^LIBHEIF_PLUGIN_PATH=" "$OUT/kinora.env" \
  && grep -q "^KINORA_APPIMAGE_SAVED=LIBHEIF_PLUGIN_PATH" "$OUT/kinora.env" \
  || fail "Kinora itself runs with APPDIR, LIBHEIF_PLUGIN_PATH and the saved list"
for prog in env-dump xdg-open gsettings; do
  f="$SANDBOX/env/$prog.env"
  for var in APPDIR APPIMAGE ARGV0 OWD LIBHEIF_PLUGIN_PATH LD_LIBRARY_PATH KINORA_APPIMAGE_SAVED; do
    ! grep -q "^$var=" "$f" || fail "$prog got $(grep "^$var=" "$f")"
  done
  ! grep -q "^KINORA_ORIG_" "$f" || fail "$prog got the saved copies"
  ! grep -E "(/tmp/\.mount_|appimage_extracted_)" "$f" || fail "$prog got a bundle path"
  grep -qx "PATH=$ORIG_PATH" "$f" || fail "$prog: PATH is the original ($(grep '^PATH=' "$f"))"
  grep -qx "XDG_DATA_DIRS=$ORIG_XDG_DATA_DIRS" "$f" || fail "$prog: XDG_DATA_DIRS is the original"
  grep -qx "GST_PLUGIN_SYSTEM_PATH=/usr/lib/x86_64-linux-gnu/gstreamer-1.0" "$f" || fail "$prog: GST_PLUGIN_SYSTEM_PATH kept"
  grep -qx "HOME=$HOME" "$f" || fail "$prog: HOME kept"
done
pass "Open with, Show in folder and wallpaper tools get the desktop's environment, not the AppImage's"
# Set as default viewer: the user .desktop entry must start the .AppImage file.
xdotool key ctrl+comma; sleep 1; shot settings
DEFAULT_X=${KINORA_DEFAULT_X:-1230}; DEFAULT_Y=${KINORA_DEFAULT_Y:-282}
click "$DEFAULT_X" "$DEFAULT_Y"; sleep 1.5; shot default-viewer
grep -q "^Exec=$APPIMAGE_FILE %F" "$SANDBOX/data/applications/io.github.morabeeh.Kinora.desktop" \
  || fail "default-viewer entry starts the AppImage ($(grep ^Exec "$SANDBOX/data/applications/io.github.morabeeh.Kinora.desktop" 2>/dev/null))"
pass "Set as default viewer points at the .AppImage file"
xdotool key Escape; sleep 0.5; alive
xdotool key ctrl+q; sleep 2
kill -0 "$APP" 2>/dev/null && fail "Ctrl+Q quits"
APP=
echo "all AppImage checks passed; output in $OUT"
