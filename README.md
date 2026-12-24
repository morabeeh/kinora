# Kinora

A fast, calm, free and open-source **photo and video viewer** for Linux, Windows and macOS.

- Opens nearly every image and video format in one smooth viewer, and lets you flick through the folder.
- A familiar layout for people coming from the Windows Photos viewer.
- Runs well on old PCs without a usable GPU, thanks to a CPU-rendering fallback and Lite mode.
- **No AI, no cloud, no accounts, no ads, no telemetry, no network access.**

![Kinora showing a photo, with the top bar](docs/screenshots/viewer.png)

> **Status: 1.0 in preparation.** All v1 features are implemented and tested automatically on Linux (Ubuntu 24.04, the base of Linux Mint 22) and in CI on Windows and macOS. Checks on real Mint and Windows PCs are still in progress ([docs/manual-tests/](docs/manual-tests/)). No release has been published yet.

| | |
|---|---|
| ![Filmstrip and info panel](docs/screenshots/info-panel.png) | ![A video with the transport bar](docs/screenshots/video.png) |
| Filmstrip and info panel (EXIF, GPS) | Videos in the same folder, with a transport bar |
| ![Edit mode: crop](docs/screenshots/edit-crop.png) | ![Settings: Performance](docs/screenshots/settings-performance.png) |
| Crop, rotate, straighten and simple adjustments | Settings, with Lite mode for older PCs |

More screenshots: [light theme](docs/screenshots/light-filmstrip.png) · [keyboard shortcuts](docs/screenshots/shortcuts.png) · [edit: adjust](docs/screenshots/edit-adjust.png).

## Features

**Viewing**
- Photos and videos of a folder in one list: ← / →, mouse buttons 4/5, horizontal touchpad swipe, or the filmstrip (F). Natural sort by name, date modified, date taken, size or type; optional wrap-around.
- Zoom with the wheel (or Ctrl + wheel when the wheel is set to navigate), +/−, the zoom slider, fit to window (Ctrl+0), 100 % actual pixels (Ctrl+1), double-click; drag or arrow keys to pan. Sharp at any display scale.
- Neighbouring files are decoded ahead, so the next photo is usually there instantly; huge photos are decoded at screen size first.
- EXIF orientation applied automatically, colour profiles (ICC) converted to sRGB, animated GIF / WebP / APNG with play/pause and frame stepping, HDR/EXR tone-mapped.
- Info panel (I): file, size, dimensions, camera, lens, exposure, ISO, flash, date taken, GPS position (copyable); codec facts for videos.
- Full screen (F11), slideshow (F5, interval, random order, videos to the end), start screen with recent files, drag-and-drop, light / dark / system theme.
- Damaged or unsupported files show a calm card with "Open with…" and "Show in folder" instead of crashing.

**Video** (libmpv)
- Transport bar: seek bar with hover time, skip back/forward (5–30 s), previous/next file, play/pause, volume and mute, speed, loop, audio and subtitle tracks, save the current frame as PNG, full screen.
- Hardware decoding when available; automatic fallback between three video output methods.
- On a PC that clearly can't keep up with a file (e.g. 4K HEVC on 2 cores), a non-blocking hint offers to **open it with VLC** (or another app).

**File actions**
- Open with… (installed apps for the file type, the last ones you used first, "Choose another app…"), Show in folder.
- Delete moves to the **Trash / Recycle Bin**, with a 6-second Undo and Ctrl+Z. Kinora never deletes permanently.
- Rename (F2), Copy the image, Copy the file path, Set as wallpaper, Save as / Convert to JPEG, PNG or WebP (metadata kept).
- The folder is watched: files added, removed or renamed by other programs show up at once.
- "Set Kinora as default viewer…" in Settings. Installing never takes over your defaults.

**Simple editing** (photos)
- Crop with aspect presets, rotate, flip, straighten (±45°); brightness, exposure, contrast, highlights, shadows, saturation and warmth with a live preview; undo/redo; hold `\` to compare with the original.
- **Save a copy** (`photo (edited).jpg`) or **Save** over the original (asks first). Saves are atomic and keep EXIF, XMP and the colour profile; a rotation-only JPEG edit is saved **losslessly**. HEIC, AVIF, JPEG XL and TIFF originals are saved as a JPEG/PNG copy.

**Old hardware**
- If the graphics driver fails, Kinora restarts with its CPU renderer; on a PC without real GPU acceleration it switches to **Lite mode** automatically (fewer effects, smaller memory budgets, lighter video settings). You can force it on or off in Settings → Performance. See the [user guide](docs/user-guide.md#lite-mode-and-the-renderer).

**Accessibility**: controls are reachable with the keyboard (Tab) and have accessible names, and the UI follows the desktop's "reduce motion" setting (and high contrast on Windows). Screen-reader checks with Orca/NVDA are still open.

## Supported formats

| | Formats |
|---|---|
| **Photos** | JPEG, PNG and APNG, GIF (animated), WebP (still and animated), **HEIC/HEIF**, **AVIF**, **JPEG XL**, TIFF, BMP, ICO, TGA, PNM (PBM/PGM/PPM/PAM), QOI, DDS, HDR, OpenEXR, SVG/SVGZ |
| **Videos** | everything libmpv/FFmpeg plays — MP4/M4V, MKV, WebM, MOV, AVI, WMV, FLV, MPEG-TS/M2TS, 3GP, OGV, MPEG, raw `.h264`/`.hevc` streams; H.264, HEVC, AV1, VP8/VP9, MPEG-2/4 and more |

Files are recognised by their content, not only by the extension. HEIC needs libheif with its HEVC plugin (installed with the packages).

## Platforms

| Platform | State |
|---|---|
| **Linux Mint 22** (and Ubuntu 24.04 or other Debian-based systems with glibc ≥ 2.39) | primary target; tested on X11 (Wayland should work, not checked yet) |
| **Windows 11** (64-bit; Windows 10 should work) | supported |
| **macOS** | builds start, but full support (bundled libraries, signing) comes with **v1.1** |

## Install

Packages will be attached to each release on the [GitHub releases page](https://github.com/morabeeh/kinora/releases).

- **Linux Mint / Ubuntu / Debian (`.deb`)**: download `kinora_<version>_amd64.deb`, then double-click it, or run
  `sudo apt install ./kinora_<version>_amd64.deb`. It pulls in libmpv and libheif from your distribution. Remove with `sudo apt remove kinora`.
- **AppImage** (any recent Linux): download the `.AppImage`, make it executable (`chmod +x Kinora-*.AppImage`, or Properties → Permissions) and run it. An AppImage doesn't register itself with your desktop; to open photos with it from the file manager, use Settings → General → "Set Kinora as default viewer…".
- **Flatpak**: the manifest in [`packaging/flatpak/`](packaging/flatpak/) builds and is tested in CI (a `.flatpak` bundle is attached to CI runs); it is not published on Flathub yet. Build it yourself with `flatpak-builder` as described in [packaging/README.md](packaging/README.md).
- **Windows**: download `kinora-<version>-setup.exe` and run it. The installer is not code-signed yet, so Windows SmartScreen may warn: choose **More info → Run anyway**. Kinora appears in "Open with" and Settings → Apps → Default apps, but never takes over your defaults. Uninstall from Settings → Apps.
- **macOS (unsigned preview)**: open the `.dmg` and drag Kinora to Applications. The first time, right-click Kinora → **Open** (Gatekeeper warns about unsigned apps). For now it needs `brew install mpv libheif`.

Details for packagers: [packaging/README.md](packaging/README.md).

## Lite mode and old PCs

Kinora is built to stay smooth on a 2-core PC with 2 GB RAM and no working GPU driver. It picks a hardware tier at start-up (shown in Settings → Performance): on the "basic graphics" tier, or when only a software OpenGL driver (such as Mesa llvmpipe) is found, **Lite mode** turns on — solid colours instead of translucency and shadows, no animations, smaller caches, fewer files decoded ahead, and lighter video playback. The CPU renderer draws exactly the same pixels as the GPU renderer, so photos look identical. Settings → Performance lets you force Lite mode, the renderer and the video output.

## Keyboard shortcuts

Press **?** or **F1** in Kinora to see this list.

| Browse | |
|---|---|
| ← / →, PageUp / PageDown | Previous / next item |
| Home / End | First / last item |
| F | Filmstrip on/off |
| I, Alt+Enter | Info panel |
| F11 | Full screen |
| F5 | Slideshow |
| Esc | Close / leave full screen |
| Ctrl+O | Open a file |
| Ctrl+, | Settings |
| ?, F1 | Keyboard shortcuts |
| Tab | Move keyboard focus |
| Ctrl+Q, Ctrl+W | Quit |

| Files | |
|---|---|
| Del | Move to Trash |
| Ctrl+Z | Undo the last move to Trash |
| F2 | Rename |
| Ctrl+C | Copy the image |
| Ctrl+Shift+C | Copy the file path |
| Ctrl+S | Save as / Convert (JPEG, PNG, WebP) |

| Photos | |
|---|---|
| + / − | Zoom in / out |
| Ctrl + wheel | Zoom at the pointer |
| Ctrl+0 | Fit to window |
| Ctrl+1 | 100 % (actual pixels) |
| Double-click | Fit ↔ 100 % |
| ↑ ↓, Ctrl+← → | Pan when zoomed in |
| R, Ctrl+R | Rotate clockwise |
| Shift+R | Rotate counter-clockwise |
| Space | Play / pause animation |
| , / . | Animation frame back / forward |

| Edit (photos) | |
|---|---|
| E, Ctrl+E | Edit the photo |
| C / A | Crop / Adjust |
| Arrows (Shift: ×10) | Move the crop frame |
| Enter | Apply the crop |
| \ (hold) | Compare with the original |
| Ctrl+Z / Ctrl+Y | Undo / redo |
| Ctrl+S | Save a copy |
| Esc | Back to the viewer |

| Videos | |
|---|---|
| Space, K | Play / pause |
| J / L | Back / forward (skip interval) |
| Shift+← / → | Back / forward (skip interval) |
| ↑ / ↓ | Volume |
| M | Mute |
| , / . | Frame back / forward (paused) |
| [ / ] | Slower / faster |
| Backspace | Normal speed |
| V | Next subtitle track |
| A | Next audio track |
| S | Save current frame as image |
| Double-click | Full screen |

## Documentation

- [User guide](docs/user-guide.md) — everything above in detail, settings, troubleshooting, FAQ
- [Contributing](CONTRIBUTING.md) · [Changelog](CHANGELOG.md)
- [Architecture](docs/ARCHITECTURE.md) · [Decisions (ADRs)](docs/adr/) · [Learning notes for C# developers](docs/learning/)

## Building from source

- Linux Mint / Ubuntu / Debian: [docs/setup-linux.md](docs/setup-linux.md) (system packages: libmpv, libheif with the libde265 plugin, NASM)
- Windows: [docs/setup-windows.md](docs/setup-windows.md)

```bash
cargo run -p kinora_app              # debug build and run
cargo build --release -p kinora_app  # target/release/kinora
cargo xtask check-all                # fmt, clippy, tests, cargo deny
cargo xtask deb                      # .deb package (after a release build), see packaging/README.md
```

## Privacy

Kinora makes no network connections: no update checks, no telemetry, no crash uploads. Settings and a local log file stay on your PC ([where](docs/user-guide.md#where-kinora-keeps-its-files)).

## Licence

Kinora is free software, licensed under the [GNU General Public License v3.0 or later](LICENSE).

Third-party components and their licences are listed in `THIRD_PARTY_NOTICES.md`, which ships with every package (generate it with `cargo xtask licenses`). Kinora uses [libmpv](https://mpv.io/) (LGPL/GPL) for video and [libheif](https://github.com/strukturag/libheif) + libde265 (LGPL) for HEIC; these are always linked dynamically. Icons: Fluent UI System Icons (MIT). The app icon is Kinora's own artwork.

**Patent note:** decoding HEVC (HEIC photos and HEVC videos) may be covered by patents in some countries. On Linux, Kinora uses your distribution's own libraries, like other media players do.
