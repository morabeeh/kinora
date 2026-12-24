#!/usr/bin/env bash
# Installs the .deb on this (throw-away CI) machine and checks it like a fresh Mint PC would:
# dependencies resolve, the menu entry, icons and AppStream data are valid, Kinora is listed
# for its MIME types ("Open With" in Nemo reads mimeinfo.cache) without becoming the default,
# the installed binary opens every test image, and removing the package removes it all.
# Usage: test-deb.sh <kinora_*.deb> <test_data/images> <output dir>     (needs sudo)
set -euo pipefail
DEB=$(realpath "$1"); IMAGES=$(realpath "$2"); OUT=$(realpath -m "$3")
ID=io.github.morabeeh.Kinora
pass() { echo "PASS: $1"; }
fail() { echo "FAIL: $1"; exit 1; }
sudo apt-get install -y --no-install-recommends desktop-file-utils appstream xdg-utils >/dev/null
sudo apt-get install -y "$DEB"
[ -x /usr/bin/kinora ] || fail "/usr/bin/kinora installed"
dpkg -L kinora | grep -q "/usr/share/icons/hicolor/scalable/apps/$ID.svg" || fail "icons installed"
pass "installed with its dependencies"
desktop-file-validate "/usr/share/applications/$ID.desktop" || fail "desktop-file-validate"
pass "desktop entry valid"
appstreamcli validate --no-net --explain "/usr/share/metainfo/$ID.metainfo.xml" || fail "appstreamcli validate"
pass "AppStream metadata valid"
sudo update-desktop-database /usr/share/applications
for mime in image/jpeg image/png image/heic image/avif image/jxl video/mp4 video/x-matroska; do
  grep "^$mime=" /usr/share/applications/mimeinfo.cache | grep -q "$ID.desktop" \
    || fail "listed for $mime in mimeinfo.cache (Open With)"
done
pass "listed in Open With for photos and videos"
default=$(xdg-mime query default image/jpeg || true)
[ "$default" != "$ID.desktop" ] || fail "Kinora must not become the default by installing"
pass "installing did not take over the default (image/jpeg → '${default:-none}')"
bash "$(dirname "$0")/headless-smoke.sh" /usr/bin/kinora "$IMAGES" "$OUT" --renderer=software
pass "the installed binary opens every test image"
sudo apt-get remove -y kinora >/dev/null
[ ! -e /usr/bin/kinora ] && [ ! -e "/usr/share/applications/$ID.desktop" ] || fail "removed cleanly"
pass "removed cleanly"
