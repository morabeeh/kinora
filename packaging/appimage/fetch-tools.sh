#!/usr/bin/env bash
# Downloads the pinned AppImage build tools into target/tools/ and checks their SHA-256.
# Usage: bash packaging/appimage/fetch-tools.sh     (then: cargo xtask appimage)
# To update a tool, change its release tag and checksum together (and say so in the PR).
#   linuxdeploy                  MIT   https://github.com/linuxdeploy/linuxdeploy
#   linuxdeploy-plugin-appimage  MIT   https://github.com/linuxdeploy/linuxdeploy-plugin-appimage
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
DIR="$ROOT/target/tools"
mkdir -p "$DIR"
fetch() { # fetch <repo> <tag> <file> <sha256>
  local out="$DIR/$3"
  if [ -f "$out" ] && echo "$4  $out" | sha256sum --check --status; then return 0; fi
  curl -fsSL --retry 3 -o "$out.part" "https://github.com/$1/releases/download/$2/$3"
  echo "$4  $out.part" | sha256sum --check --quiet || { rm -f "$out.part"; echo "checksum mismatch: $3" >&2; exit 1; }
  mv "$out.part" "$out"
  chmod +x "$out"
}
fetch linuxdeploy/linuxdeploy 1-alpha-20251107-1 linuxdeploy-x86_64.AppImage \
  c20cd71e3a4e3b80c3483cef793cda3f4e990aca14014d23c544ca3ce1270b4d
fetch linuxdeploy/linuxdeploy-plugin-appimage 1-alpha-20250213-1 linuxdeploy-plugin-appimage-x86_64.AppImage \
  992d502a248e14ab185448ddf6f6e7d25558cb84d4623c354c3af350c25fccb3
echo "$DIR/linuxdeploy-x86_64.AppImage"
