# Phase 7 manual checklist — packaging & distribution

🤖 = checked automatically in CI on GitHub's throw-away machines (see the run linked in `docs/perf.md` Phase 7): Ubuntu 24.04 (= Mint 22's base) installs the `.deb`; Windows Server installs and uninstalls the `.exe` silently; macOS builds and starts `Kinora.app`. ☁️ = checked in the cloud container. Everything else needs your PCs. Download the packages from the CI run's **Artifacts** (`packages-ubuntu-24.04`, `packages-windows-latest`, `packages-macos-latest`).

Brief §12 "done when": *a fresh Mint VM installs the `.deb`, Kinora appears in "Open With" in Nemo, and opens everything in `test_data/`; same on a fresh Windows VM with the installer.*

## Linux Mint 22 (fresh VM, then your PC)
- [ ] 🤖 `sudo apt install ./kinora_0.1.0_amd64.deb` pulls in libmpv2, libheif1 and the libde265 plugin and installs without errors.
- [ ] 🤖 The menu entry and AppStream data validate; Kinora is listed for photos and videos in `mimeinfo.cache`; installing does **not** make it the default.
- [ ] 🤖 The installed `/usr/bin/kinora` opens every file in `test_data/images` (headless smoke test).
- [ ] Kinora appears in the Mint menu (Graphics) with its icon, and in **Nemo → right-click a photo → Open With** (and a video).
- [ ] Opening from Nemo works for everything in `test_data/` (images, videos, the broken files show the error card).
- [ ] Settings → General → "Set Kinora as default viewer…" then double-clicking a JPEG in Nemo opens Kinora.
- [ ] The window and the panel show Kinora's icon (not a generic one).
- [ ] 🤖 `sudo apt remove kinora` removes it cleanly (menu entry gone).
- [ ] Software Manager / GNOME Software shows the description from the AppStream file (only if the package comes from a repository; a local `.deb` may not show it).

## Windows 11 (fresh VM, then your PC)
- [ ] 🤖 `kinora-0.1.0-setup.exe /S` installs to `C:\Program Files\Kinora` with `kinora.exe`, `libmpv-2.dll`, `heif.dll` and the licences; a Start-menu entry; Kinora registered for its file types.
- [ ] 🤖 The installed app opens JPEG XL and HEIC **without** the build machine's DLL folders on `PATH` (the DLLs are really bundled).
- [ ] 🤖 `uninstall.exe /S` removes the files and the registration.
- [ ] Run the installer by double-click: licence page, folder page, install; SmartScreen warns because the installer is **unsigned** (expected; see `packaging/README.md`).
- [ ] Right-click a photo in Explorer → **Open with**: Kinora is listed (with its icon); it is not the default.
- [ ] Settings → Apps → Default apps → Kinora lets you pick it for `.jpg`, `.png`, `.mp4` …; "Set Kinora as default viewer…" in Kinora's Settings opens that page.
- [ ] Videos play (libmpv from the installer) and HEIC photos open on a PC without any developer tools.
- [ ] Apps → Installed apps lists Kinora 0.1.0 and uninstalls it.

## macOS (v1.1, compile/start only)
- [ ] 🤖 `Kinora.app` is built and its binary starts and renders a photo on the CI Mac.
- [ ] Opening the unsigned `.dmg` on a Mac: right-click → Open the first time (Gatekeeper). Needs `brew install mpv libheif` for now (not bundled yet).

## Packages not built yet
- [ ] AppImage, Flatpak (manifest only), code signing, notarization — see `packaging/README.md` "Not done yet".
