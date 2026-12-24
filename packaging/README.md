# Packaging (Phases 7–8)

Everything needed to build Kinora's installable packages. Application ID: **`io.github.morabeeh.Kinora`** (the `.desktop` file name, AppStream ID, Flatpak ID and macOS bundle identifier).

| Folder | What | Built by |
|---|---|---|
| `icons/kinora.svg` | the app icon (our own artwork) | `cargo xtask icons` renders `icons/hicolor/*`, `windows/kinora.ico`, `macos/kinora.icns` and `crates/kinora_app/ui/app-icon.png` (the window icon). Commit the results. |
| `linux/` | `.desktop` entry, AppStream metainfo, Debian `control` and `copyright` | `cargo xtask deb` → `target/packages/kinora_<version>_amd64.deb` |
| `windows/` | NSIS installer script, extension list, icon, bundled-library notes | CI: `makensis` (see `.github/workflows/ci.yml`, "Package and install-test the installer") |
| `macos/` | `Info.plist`, icon | `cargo xtask macos-app` → `target/packages/Kinora.app`; CI adds `hdiutil` → `.dmg` |
| `appimage/` | AppRun hook (`apprun-hooks/kinora-env.sh`), pinned tool download (`fetch-tools.sh`) | `cargo xtask appimage` → `target/packages/Kinora-<version>-x86_64.AppImage` (linuxdeploy) |
| `flatpak/` | Flatpak manifest (libde265, libheif, libass, libplacebo, mpv as modules) | CI job "Flatpak (Linux)": `flatpak-builder` → `kinora.flatpak` bundle |

## Build locally
```bash
cargo build --release -p kinora_app
cargo xtask licenses          # THIRD_PARTY_NOTICES.md (needs cargo-about; every package must include it)
cargo xtask deb               # Linux (Debian/Ubuntu/Mint, needs dpkg-deb)
bash packaging/appimage/fetch-tools.sh   # once: pinned linuxdeploy + AppImage plugin → target/tools/
cargo xtask appimage          # Linux AppImage (Ubuntu 24.04 build machine: needs libmpv-dev, libheif-dev, libheif-plugin-libde265)
cargo xtask macos-app         # macOS
```
Install-test a `.deb` on a throw-away machine or VM: `bash xtask/scripts/test-deb.sh target/packages/kinora_*_amd64.deb test_data/images /tmp/deb-test` (uses `sudo apt-get install`).
Test the AppImage: `bash xtask/scripts/test-appimage.sh target/packages/Kinora-*-x86_64.AppImage test_data /tmp/appimage-test` (Xvfb, no sudo); on a fresh Ubuntu 24.04 container or chroot, as root: `bash xtask/scripts/test-appimage.sh --clean <AppImage> test_data`.

## AppImage
- Built from the same `target/release/kinora` as the `.deb`. linuxdeploy copies libmpv, libheif, libde265 (and the HEVC plugin `libheif-libde265.so`) with their ~200 libraries into `usr/lib/` as separate `.so` files — **dynamic linking**, `RUNPATH=$ORIGIN/../lib`, no `LD_LIBRARY_PATH`. Its exclude list leaves the C library, Mesa/OpenGL, X11/xcb, fontconfig/freetype, harfbuzz/fribidi, ALSA, PipeWire, JACK and libusb to the system (every desktop has them; they must match the system's drivers and servers).
- Licences: `usr/share/doc/kinora/` (`copyright`, `LICENSE`, `THIRD_PARTY_NOTICES.md`, `licenses/` with the LGPL/GPL texts) and every bundled library's Debian `copyright` under `usr/share/doc/<package>/`; `usr/share/doc/kinora/BUNDLED_LIBRARIES.txt` lists library → Ubuntu package → version (what a source request needs: `apt-get source <package>=<version>`).
- The AppRun hook sets `LIBHEIF_PLUGIN_PATH` to the bundled plugin and saves the original value first. Programs Kinora starts (Open with, Show in folder, wallpaper tools, `gsettings`) get the desktop's environment back: `kinora_platform::open_with::child_env` restores what the hook saved, strips bundle paths from every other variable (what other AppRun scripts prepend to `PATH`, `LD_LIBRARY_PATH`, `XDG_DATA_DIRS`, `GST_*`…), and removes `APPDIR`, `APPIMAGE`, `ARGV0`, `OWD`. Nothing changes outside an AppImage.
- Needs glibc ≥ 2.39 (built on Ubuntu 24.04 = Mint 22's base) and FUSE 2 (`libfuse2t64`, installed on Mint) — or run it with `--appimage-extract-and-run`. Hardware video decoding uses the bundled libva with the system's drivers (Ubuntu/Mint paths); elsewhere mpv falls back to software decoding.
- "Set Kinora as default viewer…" writes a `.desktop` entry that starts the `.AppImage` file (`$APPIMAGE`), not the temporary mount.
- Size: ~105 MB (zstd). Most of it is Ubuntu's FFmpeg build with all its codec libraries; the binary itself is the same ~34 MB as in the `.deb`.

## Flatpak
- `flatpak/io.github.morabeeh.Kinora.yml`, runtime `org.freedesktop.Platform//25.08` + `rust-stable` SDK extension. libde265 → libheif (HEVC built in, no plugin loading), libass → libplacebo (OpenGL) → mpv (`libmpv` only) are built from **pinned git tags + commits**; FFmpeg comes from the runtime (its codecs-extra extension adds H.264/HEVC). All are shared libraries in `/app/lib` (LGPL, dynamic).
- `flatpak/cargo-sources.json` (the vendored crates; the build runs `cargo --offline`) is **generated** from `Cargo.lock` by `flatpak-cargo-generator.py` (pinned commit + SHA-256 in CI) and git-ignored, so it can never go stale against `Cargo.lock`. A Flathub submission needs it committed in the Flathub repository.
- Build locally (needs network to Flathub): see the comment at the top of the manifest; CI's "Flatpak (Linux)" job does the same, installs the bundle and starts it under Xvfb. The bundle (`kinora.flatpak`) is ~13 MB; the Freedesktop runtime comes from Flathub. The build machine needs `librsvg2-common` (AppStream compose renders the SVG icon) and `elfutils`.

## Rules these packages follow
- **No hijacking:** installing registers Kinora for its photo and video types ("Open with" lists, Windows "Default apps" page, macOS `LSHandlerRank` Alternate) but never makes it the default. Users choose with Settings → General → "Set Kinora as default viewer…".
- **Windows starts without libmpv's dependencies:** `kinora.exe` delay-loads `libmpv-2.dll` (`/DELAYLOAD`, `crates/kinora_app/build.rs`); `kinora_video` loads it with `LoadLibraryExW` before the first mpv call and turns a failure into a normal "video unavailable" error. The installer ships the Khronos Vulkan loader (`vulkan-1.dll`, which libmpv imports and only GPU drivers install; built in CI from a pinned tag) and the Visual C++ runtime app-locally. `windows/test-installed.ps1` checks every import of the shipped files, photos and a video, on Windows Server 2025 and 2022 (no Vulkan driver), and that Kinora still starts without the loader.
- **Dynamic linking of LGPL/GPL C libraries:** libmpv, libheif and libde265 are system packages on Linux (`Depends:`), separate DLLs next to `kinora.exe` on Windows (with their licences in `licenses\`), and Homebrew libraries on macOS for now.
- **Pinned inputs:** the Windows libmpv build is pinned by release tag and SHA-256 in CI; linuxdeploy and its AppImage plugin by release tag and SHA-256 (`appimage/fetch-tools.sh`); the Flatpak modules by git tag + commit; flatpak-cargo-generator by commit + SHA-256.
- The `.desktop` file must equal what the app writes for portable runs (`kinora_platform::default_app::desktop_entry_text("kinora")`); a unit test checks it, and `KINORA_WRITE_PACKAGING=1 cargo test -p kinora_platform` regenerates it. The installer's extension list is checked against `kinora_core::media` the same way.

## Not done yet
- **Flathub submission** (an outward action for the owner: a pull request to `flathub/flathub` with the manifest and `cargo-sources.json`), and AppImage update information (zsync) — needs a release URL first.
- **Code signing** (Windows: an OV/EV certificate costs roughly 200–500 € a year; without it SmartScreen warns on first runs) and **macOS notarization** (Apple Developer Program, 99 $/year); the `.dmg` is unsigned and doesn't bundle libmpv/libheif yet (v1.1).
- An MSI (the brief lists it next to NSIS; NSIS covers v1).
