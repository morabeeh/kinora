# QA environment matrix

Linux runs: `xtask/scripts/qa-env-matrix.sh` in the cloud container (4 vCPU, 16 GB, no GPU: Mesa llvmpipe; no audio device), release build, Xvfb (X11) or headless Weston 13 (Wayland). Every case runs twice; each run is a fresh config, a start-up benchmark (24 MP JPEG to first pixel) and a scripted session: small PNG → 24 MP JPEG → HEIC → 12 MP PNG → zoom in / 100 % / pan / fit → rotate → info panel → filmstrip → animated WebP → 4K H.264 video with audio (play/pause) → HEVC → broken JXL → last → Home → Ctrl+Q. A run passes when the app never died, quit with exit code 0, logged no panic, and the key screenshots aren't blank. Peak memory is the cgroup's `memory.max_usage_in_bytes` (page cache included).

Tiers are simulated: `taskset` for cores, a cgroup v1 memory cap, `--lite`, renderer flags. **None of this is real hardware.**

## 1. Linux — before the fixes (binary at 232c52e: SIGTERM fix only)

| case | result (run 1/2) | start-up to first pixel (ms) | peak MB | notes |
|---|---|---|---|---|
| tier-low-1c-1.5G-lite | PASS/PASS | 141, 139 | 254, 259 |  |
| tier-medlow-2c-3G | PASS/PASS | 92, 80 | 311, 313 |  |
| tier-medium-4c-6G-hw | FAIL/PASS | 188, 168 | 961, 930 | blank 10-4k-video |
| tier-high-4c-nocap-hw | PASS/PASS | 158, 188 | 962, 943 |  |
| tier-low-1c-768M-lite | PASS/PASS | 116, 117 | 255, 250 |  |
| backend-texture-hw | FAIL/FAIL | 180, 166 | 690, 751 | blank 10-4k-video |
| backend-texture-sw | PASS/PASS | 63, 57 | 379, 383 |  |
| backend-texture-lite-1c | PASS/PASS | 112, 110 | 246, 276 |  |
| backend-window-hw | PASS/PASS | 176, 149 | 633, 636 |  |
| backend-window-sw | PASS/PASS | 61, 63 | 379, 370 |  |
| backend-window-lite-1c | PASS/PASS | 110, 109 | 255, 266 |  |
| backend-software-hw | PASS/PASS | 164, 167 | 656, 745 |  |
| backend-software-sw | PASS/PASS | 64, 63 | 364, 359 |  |
| backend-software-lite-1c | PASS/PASS | 133, 114 | 226, 215 |  |
| res-1024x600-scale-1 | PASS/PASS | 62, 58 | 360, 376 |  |
| res-1024x600-scale-1.25 | PASS/PASS | 64, 65 | 369, 370 |  |
| res-1024x600-scale-1.5 | PASS/PASS | 105, 65 | 370, 393 |  |
| res-1024x600-scale-2 | PASS/PASS | 73, 77 | 414, 413 |  |
| res-1366x768-scale-1 | PASS/PASS | 74, 59 | 362, 360 |  |
| res-1366x768-scale-1.25 | PASS/PASS | 67, 60 | 382, 381 |  |
| res-1366x768-scale-1.5 | PASS/PASS | 68, 59 | 409, 424 |  |
| res-1366x768-scale-2 | PASS/PASS | 81, 77 | 420, 412 |  |
| res-1920x1080-scale-1 | PASS/PASS | 66, 66 | 580, 548 |  |
| res-1920x1080-scale-1.25 | PASS/PASS | 59, 58 | 539, 585 |  |
| res-1920x1080-scale-1.5 | PASS/PASS | 58, 67 | 572, 568 |  |
| res-1920x1080-scale-2 | PASS/PASS | 76, 69 | 572, 560 |  |
| res-3840x2160-scale-1 | FAIL/FAIL | 57, 53 | 552, 548 | blank 03-heic |
| res-3840x2160-scale-1.25 | FAIL/FAIL | 64, 65 | 532, 547 | blank 02-24mp; blank 03-heic;blank 03-heic |
| res-3840x2160-scale-1.5 | FAIL/FAIL | 60, 68 | 540, 549 | blank 03-heic |
| res-3840x2160-scale-2 | FAIL/FAIL | 69, 77 | 532, 526 | blank 02-24mp; blank 03-heic;blank 03-heic |
| theme-light-hw | PASS/PASS | 188, 170 | 736, 756 |  |
| theme-light-lite | PASS/PASS | 56, 63 | 377, 363 |  |
| theme-dark-hw | PASS/PASS | 173, 176 | 720, 700 |  |
| theme-dark-lite | PASS/PASS | 67, 65 | 377, 387 |  |
| theme-system-hw | PASS/PASS | 172, 181 | 710, 759 |  |
| theme-system-lite | PASS/PASS | 59, 67 | 371, 390 |  |
| wayland-sw | PASS/PASS | 59, 59 | 266, 271 | ERROR lines: 4 |
| wayland-hw | PASS/PASS | 140, 142 | 501, 503 | ERROR lines: 6 |
| wayland-lite-1c | PASS/PASS | 145, 131 | 130, 133 | ERROR lines: 4 |
| wayland-scale-2 | PASS/PASS | 72, 74 | 300, 292 | ERROR lines: 4 |

What the failures were:
- `blank 10-4k-video` (backend A, hardware renderer): the known "backend A renders black under llvmpipe" bug (VID-BACKEND-A-BLACK). Forced A: 2/2; medium tier (A tried first): 1/2.
- `blank 03-heic` at 3840×2160: a false positive of the first blank check (a standard deviation can't see a 96×64 photo on a 4K screen); the script now counts non-background pixels.
- `blank 02-24mp` at 3840×2160: real — the photo was still not shown after 3 s, because the folder watcher kept re-decoding it (PLAT-WATCH-LOOP, fixed in 0ce7282).
- `ERROR lines` on Wayland: the XDG settings portal doesn't answer in the container (no D-Bus session); harmless.
- Not visible as a failure but found in the logs of every run: the shown image and its neighbour were decoded again every 250 ms (PLAT-WATCH-LOOP), and the hardware profile ignored `taskset`/the memory cap (PLAT, fixed on `claude/qa-platform`).

## 2. Linux — after the fixes
(pending: same matrix with the binary at 0ce7282)

## 3. Windows and macOS (GitHub runners, `.github/workflows/qa-matrix.yml`)
First run (850aacc, 2 rounds per case):

| runner | result |
|---|---|
| macos-15 (arm64) | smoke matrix **118/118 passed**; the app-bundle step failed only because the licence notices file wasn't generated in this workflow (fixed in the workflow) |
| windows-2025 | 116/118: the two failures were the Unicode/emoji/RTL path, broken by Git Bash's path conversion in the test script, not by the app (fixed in the script). The log showed a real UX issue: a missing file is reported as "damaged" (ORCH-6) |
| windows-2022 | `cargo test`: `kinora_video` player test failed with STATUS_DLL_NOT_FOUND (a DLL load check was added to find out which DLL) |
| macos-14 | cancelled after 1 s without a runner (re-run) |
| macos-15-intel, macos-13 | not finished before the second run replaced them |

Second run (a75151f):

| runner | result |
|---|---|
| windows-2025 | **all green**: clippy, tests ×2, smoke matrix, installer install → run JXL/HEIC/AVIF (Skia + software) + MP4 → uninstall, twice |
| windows-2022 | tests fail: `libmpv-2.dll` can't load because **`vulkan-1.dll` is missing** (PKG-VULKAN) |
| macos-14, macos-15 | cancelled: "not acquired by a hosted runner" (GitHub arm64 capacity) |
