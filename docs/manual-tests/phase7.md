# Phase 7 manual checklist — packaging & distribution

🤖 = checked automatically in CI on GitHub's throw-away machines (see the run linked in `docs/perf.md` Phase 7): Ubuntu 24.04 (= Mint 22's base) installs the `.deb`; Windows Server installs and uninstalls the `.exe` silently; macOS builds and starts `Kinora.app`. ☁️ = checked in the cloud container. Everything else needs your PCs. Download the packages from the CI run's **Artifacts** (`packages-ubuntu-24.04` — `.deb` and `.AppImage` —, `packages-windows-latest`, `packages-macos-latest`, `packages-flatpak`).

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
- [ ] 🤖 Every DLL the shipped files import is in `C:\Program Files\Kinora` or part of Windows (the Visual C++ runtime and the Vulkan loader are shipped); photos and a video work after installing on Windows Server 2025 and on Windows Server 2022, which has no Vulkan driver (`packaging/windows/test-installed.ps1`).
- [ ] 🤖 With the bundled `vulkan-1.dll` removed on a PC without a Vulkan driver, Kinora still starts and shows photos; a video shows the "video isn't available" card instead of a crash.
- [ ] 🤖 `uninstall.exe /S` removes the files and the registration.
- [ ] Run the installer by double-click: licence page, folder page, install; SmartScreen warns because the installer is **unsigned** (expected; see `packaging/README.md`).
- [ ] Right-click a photo in Explorer → **Open with**: Kinora is listed (with its icon); it is not the default.
- [ ] Settings → Apps → Default apps → Kinora lets you pick it for `.jpg`, `.png`, `.mp4` …; "Set Kinora as default viewer…" in Kinora's Settings opens that page.
- [ ] Videos play (libmpv from the installer) and HEIC photos open on a PC without any developer tools.
- [ ] In a VM without GPU drivers (Microsoft Basic Display Adapter) or over Remote Desktop: Kinora starts, photos open, a video plays (CPU decoding).
- [ ] Apps → Installed apps lists Kinora 0.1.0 and uninstalls it.

## macOS (v1.1, compile/start only)
- [ ] 🤖 `Kinora.app` is built and its binary starts and renders a photo on the CI Mac.
- [ ] Opening the unsigned `.dmg` on a Mac: right-click → Open the first time (Gatekeeper). Needs `brew install mpv libheif` for now (not bundled yet).

## AppImage (Phase 8) — Mint 22 PC (or a fresh VM)
- [ ] 🤖☁️ Built from the same release binary as the `.deb`; libmpv, libheif, libde265 and the HEVC plugin are separate `.so` files in the bundle, found through `RUNPATH`; licences and `BUNDLED_LIBRARIES.txt` included (`test-appimage.sh`).
- [ ] 🤖☁️ Runs through FUSE and with `--appimage-extract-and-run`; `--bench-startup` renders JPEG XL and HEIC; the headless smoke test opens every test image.
- [ ] 🤖☁️ On a fresh Ubuntu 24.04 without libmpv, libheif, libde265 or FFmpeg installed (only an X server and desktop base libraries): JPEG XL, HEIC and AVIF open and a video plays (`test-appimage.sh --clean`; ☁️ in a chroot of ubuntu-base 24.04.5, 🤖 in a `ubuntu:24.04` container).
- [ ] 🤖☁️ Apps started through Open with, Show in folder and Set as wallpaper don't inherit `APPDIR`, `APPIMAGE`, `LIBHEIF_PLUGIN_PATH` or bundle paths; `PATH`/`XDG_DATA_DIRS` are the originals (fake apps that dump their environment).
- [ ] Download `Kinora-0.1.0-x86_64.AppImage`, right-click → Properties → Permissions → "Allow executing file as program" (or `chmod +x`), double-click: Kinora starts (no "FUSE" error: Mint 22 ships `libfuse2t64`).
- [ ] Open a JPEG, HEIC, AVIF and a video (sound plays, seeking works) from the AppImage.
- [ ] **Open with → GIMP** (or any other installed app) from the AppImage: GIMP starts normally (doesn't crash or complain about libraries). Same for **Show in folder** (Nemo opens and selects the file).
- [ ] Settings → "Set Kinora as default viewer…": double-clicking a JPEG in Nemo starts the AppImage (`~/.local/share/applications/io.github.morabeeh.Kinora.desktop` has `Exec=<path to the .AppImage> %F`). If you move the AppImage, use the button again.
- [ ] A 1080p video plays as smoothly and with about the same CPU use (System Monitor) as from the `.deb` (the bundled libva uses the system's Intel driver).
- [ ] Start-up time from the AppImage is close to the `.deb`'s (`--bench-startup`; the first start after boot unpacks nothing but mounts the image, a few tens of ms).

## Flatpak (Phase 8)
- [ ] 🤖 CI builds `kinora.flatpak` with flatpak-builder (Freedesktop 25.08 runtime, libmpv and libheif built from pinned sources, crates vendored offline), installs it and renders JPEG XL and HEIC under Xvfb.
- [ ] On Mint 22: `flatpak install --user ./kinora.flatpak` (Mint has Flathub set up; it pulls the runtime), then start Kinora from the menu.
- [ ] Open photos anywhere in your home folder and on a USB stick (`--filesystem=host`), play a video with sound, delete to Trash and Undo, rename, Save a copy.
- [ ] Open with lists your installed apps and starts them; Show in folder opens Nemo.
- [ ] Flathub submission: owner's decision (see `packaging/README.md` "Not done yet").

## Not done yet
- [ ] Flathub submission, code signing, notarization — see `packaging/README.md` "Not done yet".
