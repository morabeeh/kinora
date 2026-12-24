# Changelog

All notable changes to this project are documented here.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## [1.0.0] — unreleased

The first release: a fast, calm photo and video viewer for Linux (Mint 22 first) and Windows, with an unsigned macOS preview. No AI, no cloud, no accounts, no ads, no telemetry, no network access. The phase-by-phase history is below.

### Viewing
- Opens a photo or video and lists its whole folder: arrow keys, PageUp/PageDown, Home/End, mouse buttons 4/5, touchpad swipe, edge arrows and a filmstrip with thumbnails. Natural sort by name, date modified, date taken, size or type; optional wrap-around; the list follows changes made by other programs.
- Fast next/previous thanks to decoding ahead; very large photos appear screen-sized first.
- Zoom (wheel, Ctrl + wheel, +/−, slider, fit, 100 % actual pixels, double-click) and pan; HiDPI-correct; view rotation.
- Formats: JPEG, PNG/APNG, GIF, WebP, HEIC/HEIF, AVIF, JPEG XL, TIFF, BMP, ICO, TGA, PNM, QOI, DDS, HDR, OpenEXR, SVG — recognised by content; EXIF orientation, colour profiles converted to sRGB, animations with play/pause and frame stepping, HDR tone-mapped. Broken files show a calm error card instead of crashing.
- Info panel with file, image, camera (lens, exposure, ISO, flash), date taken and GPS; video codec facts.
- Full screen, slideshow (interval, random order, videos to the end), start screen with recent files, drag-and-drop, single window for new files, light/dark/system theme, keyboard shortcuts overlay (? / F1).

### Video
- Every format libmpv/FFmpeg plays (MP4, MKV, WebM, MOV, AVI, … with H.264, HEVC, AV1, VP9 …), in the same folder list as photos.
- Transport bar: seek with hover time, skip back/forward, previous/next, play/pause, volume/mute, speed, loop, audio and subtitle tracks, save the current frame, full screen; matching keys.
- Hardware decoding when available; three video outputs with automatic fallback; a non-blocking "may stutter — Open with VLC" hint for files too heavy for the PC.

### File actions
- Open with (installed apps, recent choices first, the system chooser), Show in folder, Move to Trash with Undo (never a permanent delete), Rename, Copy image, Copy file path, Set as wallpaper, Save as / Convert (JPEG, PNG, WebP; metadata kept).
- "Set Kinora as default viewer…"; installing never takes over existing defaults.

### Simple editing
- Crop with aspect presets, rotate, flip, straighten; brightness, exposure, contrast, highlights, shadows, saturation, warmth with live preview; undo/redo; compare with the original.
- Save a copy or Save over the original (asks first); atomic saves keep EXIF/XMP/ICC; lossless rotation for JPEG; HEIC/AVIF/JPEG XL/TIFF saved as a JPEG/PNG copy. Unsaved edits are never lost by accident.

### Old hardware and accessibility
- Automatic hardware tiers and Lite mode (solid colours, no animations, smaller caches, lighter video playback); GPU renderer with automatic fallback to the CPU renderer; every choice can be overridden in Settings → Performance.
- Keyboard-only use, accessible names, reduce motion; high contrast on Windows.

### Packages
- Linux `.deb`, Windows installer (bundles libmpv and libheif as separate libraries), macOS `.app`/`.dmg` (unsigned preview; full support in v1.1), AppImage, Flatpak (built and tested in CI; not on Flathub yet); Kinora's own app icon.

### Documentation
- README with screenshots, user guide (`docs/user-guide.md`), `CONTRIBUTING.md`, issue and pull-request templates.

### Phase 8 hardening
- **Fuzzing**: a cargo-fuzz crate (`fuzz/`, outside the workspace, nightly) with 10 targets — image decode, sniffing, EXIF, `.desktop` and `mimeapps.list` parsing, the edit metadata/JPEG/TIFF/PNG parsers and a lossless-rotation round trip — a synthetic seed corpus, a corrupted-file corpus (`test_data/corrupt/`) and a short fuzz smoke workflow (`.github/workflows/fuzz.yml`).
- Fixed (found by fuzzing): a tiny WebP file whose metadata chunk claims gigabytes no longer makes Kinora try to allocate them (the picture still shows); a lossless JPEG rotation always starts from the orientation the viewer showed; a photo can no longer show a different orientation at different zoom levels.
- **Windows**: Kinora starts and shows photos even where the video library can't load (libmpv is loaded on first use and checked first); the installer now ships the Khronos Vulkan loader (without it, libmpv couldn't load on PCs without a GPU driver, e.g. VMs and the Basic Display Adapter) and the Visual C++ runtime; the installed app is tested in CI on Windows Server 2022 (no Vulkan driver) and 2025.
- **AppImage** (`cargo xtask appimage`) with libmpv/libheif bundled as separate libraries, tested on a clean Ubuntu 24.04; programs started from the AppImage ("Open with", wallpaper tools) get the desktop's original environment. The **Flatpak** manifest now builds and is tested in CI (not on Flathub yet).
- **Accessibility**: the accessibility tree is now checked in the cloud (`xtask/scripts/headless-a11y.sh`, AT-SPI); keyboard focus moves into Settings and its section tabs; seek bar, volume, transport chips and the stutter-hint buttons are focusable; controls hidden behind Settings or edit mode leave the Tab order; several screen-reader names and values fixed. Audit: `docs/accessibility-audit.md`.
- **Docs**: README with our own screenshots, user guide, CONTRIBUTING, issue and pull-request templates.
- Known issues: Tab doesn't reach every top-bar/transport button in the real app (shortcuts work; investigated as a possible Slint runtime bug); a damaged AVIF file can abort Kinora inside the third-party AV1 decoder (rav1d 1.1.0; owner decision pending, see `fuzz/README.md`).

## [Unreleased]

### Owner decision (2026-12-24)
- Binary budgets raised to **35 MB (Linux)** and **42 MB (Skia builds: Windows, macOS)**, after Phases 5–7 went over 32 / 40 MB. Current sizes: Linux 34.42 MB (`.deb` build), Windows 41.34 MB, macOS 29.43 MB.

### Phase 7 — packaging & distribution (packages built and install-tested in CI on Linux and Windows, built and started on macOS; owner check pending)
- **App icon**: Kinora's own artwork (`packaging/icons/kinora.svg`: photo frame, sun, hills, play badge), rendered by `cargo xtask icons` to hicolor PNGs (16–512) + SVG, `.ico`, `.icns`, and the window icon.
- **Linux `.deb`** (`cargo xtask deb`): binary, `.desktop` entry (identical to the app's own registration, unit-tested), AppStream metainfo, icons, copyright and third-party notices; `Depends` on libmpv2, libheif1 + the libde265 plugin and the dlopen'ed X11/Wayland/GL libraries, `libc6 (>= 2.39)` read from the binary.
- **Windows installer** (NSIS): per-machine install, Start-menu entry, uninstaller, Apps & features entry, "Open with"/Default-apps registration under HKLM that never takes a default; bundles `libmpv-2.dll` (pinned build, SHA-256 checked), libheif/libde265 DLLs and their licences.
- **macOS** (v1.1, unsigned): `Info.plist` with document types (rank Alternate), `cargo xtask macos-app` → `Kinora.app`; CI makes a `.dmg`.
- **Flatpak** manifest (not built yet).
- CI: `cargo-about` notices; `.deb` installed on the runner and checked (`desktop-file-validate`, `appstreamcli validate`, listed in `mimeinfo.cache`, not the default, the installed binary passes the smoke test, clean removal); the Windows installer is installed silently, the installed app opens JPEG XL and HEIC without the build-time DLL folders on `PATH`, then uninstalled; `Kinora.app` starts on the macOS runner; packages uploaded as artifacts.
- Docs: `packaging/README.md`, `docs/manual-tests/phase7.md`, learning notes 26.

#### Known issues
- No AppImage yet; Flatpak not built; installers unsigned (SmartScreen/Gatekeeper warnings); the `.dmg` doesn't bundle libmpv/libheif (Homebrew needed).
- The Phase 7 commit message accidentally contains `cargo xtask` help text (shell backticks); the commit's content is correct.

### Phase 6 — basic editing (implemented and tested on Linux in the cloud incl. simulated Lite; owner check pending)
- **Edit mode** (E, Ctrl+E or the top-bar Edit button, photos only; UI_SPEC §3.8–3.9): edit bar (Back, Undo, Redo, Reset, Save, Save a copy; progress and Cancel while saving), preview canvas with the crop frame (dimmed outside, 8 handles, rule-of-thirds grid while dragging, "W × H px" below), side panel with **Crop** (aspect presets Free/Original/Square/4:3/3:2/16:9/9:16/4:5, rotate left/right, flip, straighten ±45°) and **Adjust** (brightness, exposure, contrast, highlights, shadows, saturation, warmth; double-click resets) tabs.
- Live preview from a screen-sized proxy on its own thread (newest state wins); the full-resolution original loads in the background for saving.
- **Saving** through `kinora_edit`: Save a copy (`photo (edited).jpg`), Save (replace the original, asks once; JPEG/PNG/WebP only — HEIC/AVIF/… are saved as a JPEG/PNG copy and the UI says so), atomic writes, EXIF/XMP/ICC kept, orientation reset, **lossless** rotation-only JPEG edits; the saved file is shown afterwards.
- Leaving with unsaved edits (Esc, Back, Ctrl+Q, the window's close button) asks Save a copy / Discard / Cancel.
- Keys (UI_SPEC §4.4): Ctrl+Z / Ctrl+Y (Ctrl+Shift+Z), C / A tabs, R / Shift+R rotate, arrows move the crop frame (Shift ×10), Enter shows the result, `\` held compares with the original, Ctrl+S saves a copy.
- The shared in-window dialog gained an optional middle button; new settings `confirm-overwrite`, and `jpeg-quality` (Phase 5) applies to edited copies.
- Tests: `xtask/scripts/headless-edit.sh` (10 checks under Xvfb; in CI), unit tests for crop hit-testing/dragging with aspect lock; `kinora_edit` examples `image_info` (dev tool).
- Docs: Phase 6 in `docs/perf.md`, `docs/manual-tests/phase6.md`, learning note 25, UI_SPEC §12 notes.

#### Known issues
- Linux release binary **33.44 MB** vs 32 MB (resolved: the owner raised the budget to 35 MB).
- No GPU preview: the CPU proxy is used everywhere (allowed by the brief); straighten at 1920×1080 renders in ~28 ms on 4 cores.
- "Save" is a separate button rather than the `Save ▾` menu of the spec; Lite uses the same dimmed crop overlay as Normal.

### Phase 5 — file actions & OS integration (implemented and tested on Linux in the cloud incl. simulated Lite; Windows shell parts tested in CI; owner check pending)
- **Open with** (top bar on wide windows, ⋯ otherwise, error card): Linux reads freedesktop `.desktop` entries and `mimeapps.list` (defaults, added/removed associations, desktop-specific lists, `OnlyShowIn`/`NotShowIn`, `TryExec`, localised names) and launches with the `Exec` field codes; "Choose another app…" is the desktop portal's chooser. Windows uses the Shell's association handlers (`SHAssocEnumHandlers`, like Explorer) and `SHOpenWithDialog`. macOS (v1.1): the default app only. The last 3 choices per type come first. The stutter hint's "Open with VLC" uses the same path.
- **Delete → Trash** (Del, toolbar): confirmation dialog with "Don't ask again", the next item is shown, a 6 s **Undo** toast and **Ctrl+Z**. Linux: our own freedesktop Trash implementation (home trash and per-drive `.Trash-$uid`, exact restore); Windows: Recycle Bin with restore (`trash` crate); macOS: Trash without Undo. Never deletes permanently.
- **Rename** (F2) inline in the top bar (name without extension selected, Enter/Esc), updating list order, caches, recent files and the info panel in place.
- **Copy** (Ctrl+C, the full-resolution image via `arboard`) and **Copy file path** (Ctrl+Shift+C); **Show in folder** (FileManager1 over D-Bus → `xdg-open` fallback; Explorer selection; Finder `-R`); **Set as wallpaper** (Cinnamon/GNOME/MATE `gsettings`, KDE, Windows `SPI_SETDESKWALLPAPER`; other formats converted to JPEG; a stable copy in Kinora's data folder).
- **Save as / Convert** (Ctrl+S): JPEG, PNG or WebP through `kinora_edit` (metadata kept, atomic write); new setting "JPEG quality when saving".
- **Live folder watching** (`notify`, debounced 250 ms): files added, removed or renamed by other programs update the list; a changed file is decoded again.
- **Registration / default viewer**: Settings → General → "Set Kinora as default viewer…" (Linux: user `.desktop` entry + `mimeapps.list` defaults for photos; Windows: per-user ProgID/Capabilities registration and the Default apps page). Application ID `io.github.morabeeh.Kinora`.
- The ⋯ menu is built in Rust for the current item and width class; menus and dialogs give keyboard focus back to the viewer when they close (fixes a Phase 4 issue where choosing a menu row with the mouse left the keyboard dead).
- Merged the parallel **`kinora_edit`** library (Phase 6 core: edit stack, geometry, adjustments, renderer, metadata-preserving encoders, lossless JPEG rotation, atomic save).
- Tests: `xtask/scripts/headless-file-actions.sh` (22 checks under Xvfb in a sandboxed XDG home; in CI), unit tests for desktop entries, `Exec` codes, `mimeapps.list` rules, trash spec format, collision names, trash + restore, folder watcher, default-app merging; Windows-only tests for the Shell handler list, the Recycle Bin round trip and registry writes.
- Dependencies: `notify` 8.2.2 (CC0-1.0, new), `trash` 5.4.2 (MIT, new, Windows/macOS only); `windows` 0.62.2, `zbus` 5.19.0, `arboard` 3.6.1 (+`image-data`), `libc` 0.2.192 and `image` in the app were already in the tree.
- Docs: `docs/manual-tests/phase5.md`, Phase 5 in `docs/perf.md`, learning notes 22–24.

#### Known issues
- Linux release binary **32.9 MB**, over the 32 MB budget (see `docs/perf.md` Phase 5 for the breakdown and the proposed fix).
- Not verified in the cloud: the real file manager selection (D-Bus), the portal app chooser and save dialog, real wallpaper change, clipboard managers, Windows Explorer/Recycle Bin UI, macOS.
- Under backend B the "Moved to Trash" toast is text in the top bar ("· Ctrl+Z to undo"), without an Undo button.

### Phase 4 — UI polish & design system (implemented and tested on Linux in the cloud, start-up tested on Windows/macOS CI; owner check pending)
- Design spec `docs/design/UI_SPEC.md` (wireframes of every screen in Normal and Lite at 1366×768, shortcut table, theme tokens, icons, motion, accessibility names); the owner asked to proceed without reviewing it first, so its recommendations were adopted as defaults (still open to the owner's review).
- Theme: light/dark/system tokens with a Lite/software-renderer variant (solid fills, borders instead of shadows, square clipped shapes, no motion), reduce-motion and Windows high contrast; Fluent UI System Icons 1.1.348 (MIT) as SVG.
- Viewer chrome: new top bar with width classes and a ⋯ More menu; edge arrows; click/idle auto-hide (backend B keeps its bars); one shared tooltip; busy line; toasts announced to screen readers.
- Filmstrip (F) with lazy thumbnails on their own worker and byte cache, paused while navigating in Lite.
- Info panel (I, Alt+Enter): file, image, camera (EXIF: lens, exposure, ISO, flash) and GPS with Copy; video facts from mpv.
- Settings page (Ctrl+,): General, Viewing, Video, Performance (tier card), About (diagnostics); string-keyed binder `kinora_core::settings_ui`; new settings: theme, animations, filmstrip, slideshow.
- Shortcuts overlay (?, F1), slideshow (F5), start screen with recent files, error card details, Esc closes the innermost thing, Ctrl+R, video keys `[` `]` Backspace S V A.
- Image and video fit the window minus panels; subtitles are lifted above the overlaid transport bar (`sub-margin-y`); the native video window hides under the Settings page and overlays.
- Translation plumbing: Slint bundled translations (`translations/<lang>/LC_MESSAGES/kinora_app.po`), language from the OS locale.
- `kinora_platform::desktop`: reduce motion (GSettings / `SPI_GETCLIENTAREAANIMATION`) and high contrast.
- Video: mpv's GL rendering gets a clean stencil/colour-mask/pixel-store state.
- CI: first green builds on Windows and macOS (fixes: Unix-only test imports, Xlib arm, libheif's libde265 decoder on Windows); start-up smoke test on Windows and macOS. `xtask/scripts/headless-ui-shots.sh` for screenshots.
- Docs: Phase 4 numbers in `docs/perf.md`, `docs/manual-tests/phase4.md` with screenshots, learning notes 19–21.

#### Known issues
- Linux release binary 31.4 MB: over the old 30 MB budget; the owner raised the Linux budget to 32 MB (2026-12-24).
- Backend A sometimes shows a black picture under Mesa llvmpipe (pre-existing; not the default there; check on a real GPU).
- Not verified in the cloud: screen reader, reduce motion / high contrast switches, real GPUs, Wayland.

### Phase 3 — video playback (implemented and tested on Linux in the cloud; owner check on Mint/Windows pending)
- `kinora_video`: our own minimal libmpv bindings (client API 2.x, dynamically linked), a safe `Player` with an event thread and observed properties, hardened start-up options (no config files, scripts, ytdl, OSC or mpv key bindings), and the three output backends of ADR 0002: A (render API → OpenGL texture in the Slint scene, 150 ms resize debounce), B (mpv in a native child window: X11 via x11rb, Win32), C (software render on its own thread, ≤ 854×480).
- `kinora_core`: backend order per platform and session, the "may stutter" heuristic, clock/speed helpers, `[video]` settings (autoplay, volume, mute, hardware decoding, arrow keys seek, skip seconds, backend).
- `kinora_app`: videos in the same folder navigation as photos (the photo stays until the first frame), lazy mpv start on the first video, automatic fallback to the next backend, transport bar (seek bar with buffered range and hover time, ±10 s, previous/next, play/pause, volume and mute, speed, loop, audio and subtitle tracks, save frame, full screen), video keys (Space/K, J/L, Shift+←/→, `,`/`.`, ↑/↓, M, double-click), non-blocking "may stutter — Open with VLC" hint, remembered volume/mute, `KINORA_VIDEO_BACKEND` override for testing.
- CI: libmpv on Linux, macOS (Homebrew) and Windows (shinchiro dev build + generated import library); headless video smoke test (backends C and B) under Xvfb.
- Test fixtures: small H.264/HEVC clips with subtitles and a truncated file (`test_data/generate.sh`).
- Docs: Phase 3 measurements in `docs/perf.md`, ADR 0002 implementation notes, manual checklist `docs/manual-tests/phase3.md`, learning notes 17–18.

#### Known issues
- The transport bar doesn't auto-hide yet (Phase 4, UI polish), so the video is fitted above it.
- Windows CI downloads the *latest* shinchiro libmpv build and only logs its SHA-256; release packaging (Phase 8) must pin one.
- Not verified in the cloud: audio output, hardware decoding (VA-API/D3D11), backend B on Windows, A on a real GPU, Wayland, full screen, screen reader.

### Phase 2 — core image viewer (implemented and tested on Linux in the cloud; owner check on Mint/Windows pending)
- `kinora_core`: folder model with natural sort and a navigation state machine; preload planning; fit/zoom/pan geometry; hardware tiers and Lite-mode budgets; settings (TOML). Unit and property tests.
- `kinora_decode`: content sniffing; JPEG (DCT-scaled decode for screen-sized and huge images), PNG/APNG, GIF, WebP, TIFF, BMP, ICO, TGA, PNM, QOI, DDS, HDR, EXR, HEIC (system libheif, dynamically linked), AVIF (rav1d), JPEG XL, SVG; EXIF orientation, ICC → sRGB, embedded thumbnails, animations; panic isolation and decompression-bomb guards; fuzz-style property test.
- `kinora_cache`: byte-budgeted LRU and a prioritized worker pool with generation-based cancellation.
- `kinora_platform`: hardware detection, folder scan, single instance (local socket), atomic writes, GL renderer probe.
- `kinora_app`: viewer window (CPU viewport, ADR 0004), keyboard/mouse/touchpad navigation, zoom, pan, rotate, fullscreen, animation playback, error card, toast, drag-and-drop, open dialog, renderer fallback (femtovg/Skia → software), automatic Lite mode on software OpenGL, logging to a rotating file, `--bench-startup`.
- CI: libheif + libde265 plugin + NASM on Linux, Homebrew libheif/NASM on macOS, NASM + vcpkg libheif on Windows; headless smoke test of the real app under Xvfb on Linux.
- Release profile: fat LTO (−2 MB).
- Dependency updates for RustSec advisories (pulldown-cmark, url, serde_json) and yanked crates.
- Docs: Phase 2 measurements in `docs/perf.md`, manual checklist `docs/manual-tests/phase2.md`, Linux setup additions, learning notes 09–16.

#### Known issues
- Release binary: 28.3 MB on Linux with fat LTO (now the release profile); ≈ 38 MB expected on Windows with Skia. Owner decision (2026-12-22): budget 40 MB for Skia builds, Skia stays on Windows.
- Not verified headless: drag-and-drop, the native open dialog, window raise on single-instance hand-over, screen reader.

### Phase 1 — technical spike (Windows; Linux pending)
- Throwaway spike workspace on branch `spike/phase1` (S1 renderers, S2–S4 video backends A/B/C, S5–S7 images/100%/CPU viewport) with runner scripts.
- Measurements in `docs/perf.md`. ADR 0002 (video engine) revised, plus new ADR 0004 (renderer fallback & Lite mode) and ADR 0005 (image decoders), **accepted** for Windows (ADR 0005 fully accepted). Release-binary budget raised from 25 MB to 30 MB.
- Findings: FemtoVG/OpenGL resize stutter on Intel/Windows; Skia-GPU and the software renderer are smooth; mpv in a child window (B) is the smoothest Windows video path; `vo=gpu` + `profile=fast` for no-GPU PCs; resize debounce for GL video; AVIF via rav1d (NASM needed); scaled JPEG via jpeg-decoder; `image` animation iterators never end on truncated files.
- Setup docs: libmpv / vcpkg libheif / NASM / FFmpeg on Windows; Mint spike checklist. Learning notes 05–08.
- `.gitignore`: ignore `target/` at any depth.

### Phase 0 — environment, repository, skeleton
- Cargo workspace with seven crates (`kinora_app`, `kinora_core`, `kinora_decode`, `kinora_cache`, `kinora_video`, `kinora_edit`, `kinora_platform`) and `xtask`.
- Strict workspace lints, release/dev profiles, pinned toolchain (Rust 1.99.0, edition 2024).
- Empty Slint window titled "Kinora", with both the FemtoVG (OpenGL) and software (CPU) renderers compiled in.
- `cargo xtask check-all` (fmt, clippy, tests, cargo-deny) and `cargo xtask licenses` (cargo-about).
- GitHub Actions CI on Ubuntu 24.04, Windows and macOS.
- ADRs 0001–0003, architecture overview, setup guides, and learning notes for C# developers.

#### Known issues
- On Windows with Intel graphics, live window resize stutters with the FemtoVG/OpenGL renderer, and the empty window uses ~345 MB RSS. To be investigated in Phase 1 (see `docs/perf.md`).
