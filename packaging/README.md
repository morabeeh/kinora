# Packaging (Phase 7)

Everything needed to build Kinora's installable packages. Application ID: **`io.github.morabeeh.Kinora`** (the `.desktop` file name, AppStream ID, Flatpak ID and macOS bundle identifier).

| Folder | What | Built by |
|---|---|---|
| `icons/kinora.svg` | the app icon (our own artwork) | `cargo xtask icons` renders `icons/hicolor/*`, `windows/kinora.ico`, `macos/kinora.icns` and `crates/kinora_app/ui/app-icon.png` (the window icon). Commit the results. |
| `linux/` | `.desktop` entry, AppStream metainfo, Debian `control` and `copyright` | `cargo xtask deb` → `target/packages/kinora_<version>_amd64.deb` |
| `windows/` | NSIS installer script, extension list, icon, bundled-library notes | CI: `makensis` (see `.github/workflows/ci.yml`, "Package and install-test the installer") |
| `macos/` | `Info.plist`, icon | `cargo xtask macos-app` → `target/packages/Kinora.app`; CI adds `hdiutil` → `.dmg` |
| `flatpak/` | Flatpak manifest | not built yet (needs `flatpak-builder`, vendored cargo sources and the libmpv/libheif shared modules) |

## Build locally
```bash
cargo build --release -p kinora_app
cargo xtask licenses          # THIRD_PARTY_NOTICES.md (needs cargo-about; every package must include it)
cargo xtask deb               # Linux (Debian/Ubuntu/Mint, needs dpkg-deb)
cargo xtask macos-app         # macOS
```
Install-test a `.deb` on a throw-away machine or VM: `bash xtask/scripts/test-deb.sh target/packages/kinora_*_amd64.deb test_data/images /tmp/deb-test` (uses `sudo apt-get install`).

## Rules these packages follow
- **No hijacking:** installing registers Kinora for its photo and video types ("Open with" lists, Windows "Default apps" page, macOS `LSHandlerRank` Alternate) but never makes it the default. Users choose with Settings → General → "Set Kinora as default viewer…".
- **Dynamic linking of LGPL/GPL C libraries:** libmpv, libheif and libde265 are system packages on Linux (`Depends:`), separate DLLs next to `kinora.exe` on Windows (with their licences in `licenses\`), and Homebrew libraries on macOS for now.
- **Pinned inputs:** the Windows libmpv build is pinned by release tag and SHA-256 in CI.
- The `.desktop` file must equal what the app writes for portable runs (`kinora_platform::default_app::desktop_entry_text("kinora")`); a unit test checks it, and `KINORA_WRITE_PACKAGING=1 cargo test -p kinora_platform` regenerates it. The installer's extension list is checked against `kinora_core::media` the same way.

## Not done yet
- **AppImage** (needs `linuxdeploy` to bundle libmpv and its ~150 libraries, and resetting AppImage's `LD_LIBRARY_PATH` for apps started through "Open with").
- **Flatpak** build and Flathub submission.
- **Code signing** (Windows: an OV/EV certificate costs roughly 200–500 € a year; without it SmartScreen warns on first runs) and **macOS notarization** (Apple Developer Program, 99 $/year); the `.dmg` is unsigned and doesn't bundle libmpv/libheif yet (v1.1).
- An MSI (the brief lists it next to NSIS; NSIS covers v1).
