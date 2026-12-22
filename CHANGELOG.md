# Changelog

All notable changes to this project are documented here.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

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
