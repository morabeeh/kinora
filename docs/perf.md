# Performance log

Measurements against the budgets in PROJECT_BRIEF.md §10. Each phase adds a section, and missed budgets are reported, never hidden.

## Reference machines
| Tier | Machine | Status |
|---|---|---|
| Dev (High) | Windows 11 25H2, Core Ultra 9 275HX (24 cores), 128 GB, Intel Graphics + RTX 5090 Laptop (hybrid) | in use |
| Typical | Owner's Mint PC: Intel i5, integrated graphics, Mint 22.x | not measured yet |
| Lite | simulated (Phase 1: `taskset`/affinity, `systemd-run -p MemoryMax=2G`, forced software GL) | not set up yet |

## Phase 0 — empty window (2026-10-14, Windows dev machine)
| Metric | Value | Budget | Notes |
|---|---|---|---|
| Release binary size | **11.8 MB** | ≤ 25 MB (raised to **≤ 30 MB** on 2026-10-15, ADR 0004) | both renderers compiled in |
| RSS, empty window, FemtoVG/OpenGL, release, after resizing | **345 MB** (288 MB private) | ≤ 200 MB *with a 12 MP image* | ⚠️ way over for an empty window |
| RSS, empty window, FemtoVG/OpenGL, debug, at start | 124 MB | — | |
| RSS, empty window, software renderer, debug, at start | 41 MB | — | |
| Live resize, FemtoVG/OpenGL | **stutters** (owner's observation, debug and release) | smooth | ⚠️ |
| Live resize, software renderer | better, "not buttery smooth" | smooth | |

**Finding:** the OpenGL context was created on the **Intel iGPU** (`igxelpgicd64.dll`, Intel's Windows OpenGL driver, which runs on top of D3D12), not the NVIDIA GPU. Intel graphics is what most low-end and typical Windows PCs have, so this matters for the whole user base, not just this laptop.

**Phase 1 follow-up (input for ADR 0004, renderer fallback):**
1. Add frame-time tracing around resize/redraw so we have numbers, not impressions.
2. Repeat on the NVIDIA GPU (Windows Settings → Display → Graphics → per-app "High performance") to separate driver from toolkit.
3. Compare against a Direct3D-based renderer path on Windows (Slint's Skia renderer on D3D, or a wgpu-based option if Slint 1.18 offers a stable one), weighing binary size.
4. Measure the same build on the Mint PC (Intel iGPU, Mesa). Linux uses a different, generally stronger GL stack.
5. Check memory: how much of the 288 MB private memory comes from the GL driver versus Slint/our code.

## Phase 1 / S1 — UI renderer bake-off (2026-10-15, Windows dev machine, release builds)
Setup: throwaway app `spike/s1-renderers` (branch `spike/phase1`), showing a generated **24 MP** image fitted to the window. Renderer chosen with `SLINT_BACKEND=winit-<name>`. Runner: `spike/s1-run.ps1`.
- **Auto-resize test:** a timer resizes the window 60×/s (800×500 ↔ 1600×1000). "Slint fps" is Slint's own counter (`SLINT_DEBUG_PERFORMANCE=refresh_lazy,console`); p50/p95 come from our frame-time notifier (only some renderers support it). Peak memory = peak working set.
- **Drag test:** the owner dragged the window edges by hand. That path goes through Windows' modal resize loop, which the timer test does not exercise.

| Renderer | Slint fps (all cores / 2 cores) | p95 frame ms | Peak RSS | Owner drag test | Binary size* |
|---|---|---|---|---|---|
| `femtovg` (OpenGL, Phase 0 default) | 74 / 86 | 18.9 | **664 MB** | ❌ **stutters** | 11.8 MB |
| `femtovg-wgpu` (ran on Intel Vulkan) | 36 / 34 | 39.3 | 494 MB | not tested (too slow) | — |
| `skia` (GPU, wgpu/D3D12 path) | 85 / 85 | n/a | 297 MB | ✅ smooth | 21.3 MB |
| `skia-opengl` | 89 / 84 | 18.2 | 763 MB | ⚠️ slight lag | 21.3 MB |
| `skia-software` (CPU) | 84 / 84 | n/a | 221 MB | ✅ smooth | 21.3 MB |
| `software` (Slint CPU renderer) | **90 / 91** | n/a | **121 MB** | ✅ smooth, same image quality | **11.1 MB** |

\* Binary size of the spike built with only that renderer family plus the software renderer (`software` = software alone).
"2 cores" = CPU affinity limited to cores 0–1 (Lite CPU simulation; the GPU is still available).

**Findings**
1. The Phase 0 stutter is **FemtoVG + Intel's Windows OpenGL driver during interactive resize**. Raw throughput is fine (75–90 fps in the timer test), so the problem is frame pacing inside Windows' modal resize loop. OpenGL through Skia is better but still lags slightly, so OpenGL on Intel/Windows is the weak spot.
2. The GPU renderers' high memory use is mostly the 24 MP image held as a GPU texture (Intel iGPU memory is counted as system RAM), plus every GPU driver that wgpu loads. Phase 2 will upload screen-sized images, not full-resolution ones, which should cut this a lot. That still needs measuring.
3. On this CPU, Slint's **software renderer is smooth, the lightest (121 MB) and the smallest**, even when limited to 2 cores. It still needs measuring on a real low-end CPU (Mint PC / VM).
4. Skia costs **+10 MB** of binary size. 21.3 MB leaves about 4 MB of the 25 MB budget for decoders.

**Still pending:** NVIDIA-forced OpenGL run (optional, since the problem reproduces on Intel, which is the common case); Mesa llvmpipe "no GPU" run; all Linux runs (Mint PC: X11, Wayland, `LIBGL_ALWAYS_SOFTWARE=1`).

## Phase 1 / S2–S3 — video backends on Windows (2026-10-15, release builds)
Test files are generated with FFmpeg 9.0 (testsrc2 pattern + 440 Hz tone, kept outside the repo): 1080p30 and 1080p60 H.264; 1080p30 HEVC (8- and 10-bit); 2160p30 HEVC.
libmpv: shinchiro build `20261015` (baseline x86-64, mpv git `492bae0768`); `mpv.lib` generated from the DLL exports with MSVC `lib.exe`.
Runners: `spike/s2-run.ps1`, `spike/s3-run.ps1`. "2 cores" = CPU affinity on cores 0–1. CPU % is relative to the cores the process may use.

### S2 — backend A (mpv render API → OpenGL texture → Slint image, controls drawn on top)
| Case | Renderer | Hwdec used | Video fps | Frame p95 | mpv render call p50/p95 | Drops | Peak RSS | CPU |
|---|---|---|---|---|---|---|---|---|
| 1080p30 H.264 | femtovg | d3d11va-copy | 30.2 | 49.8 ms | 0.37 / 0.44 ms | 0 | 277 MB | <1% |
| 1080p30 H.264 | skia-opengl | d3d11va-copy | 30.2 | 50.4 ms | 0.52 / 0.77 ms | 0 | 359 MB | <1% |
| 1080p60 H.264 | femtovg / skia-opengl | d3d11va-copy | 59.9 / 60.0 | 17.8 ms | 0.37 / 0.47 ms | 0 | 289 / 366 MB | — |
| 2160p30 HEVC | femtovg / skia-opengl | d3d11va-copy | 30.1 / 30.2 | 50 ms | 0.95 / 1.28 ms | ≤1 | 440 / 679 MB | — |
| 2160p30 HEVC, CPU decode | femtovg / skia-opengl | no | 30.1 / 30.2 | 50 ms | 1.1 / 1.2 ms | ≤1 | 725 / 974 MB | — |
| 1080p30 H.264, CPU decode, 2 cores | femtovg / skia-opengl | no | 30.1 / 30.2 | 50 ms | 0.4 / 0.5 ms | ≤1 | 240 / 321 MB | 8.7 / 9.8% |
| 1080p30 HEVC, CPU decode, 2 cores | femtovg / skia-opengl | no | 30.2 / 30.2 | 50 ms | 0.4 / 0.5 ms | 0 | 247 / 328 MB | 9.4 / 9.9% |
| 1080p30 auto-resize, **no debounce** | femtovg / skia-opengl | d3d11va-copy | **21.3 / 23.4** | 225 / 62 ms | **17.4 / 3.9 ms** | **62 / 48** | 722 / 1074 MB | — |
| 1080p30 auto-resize, **150 ms debounce** | femtovg / skia-opengl | d3d11va-copy | **30.2 / 30.2** | 46 / 48 ms | 0.44 / 0.55 ms | **0** | 618 / 754 MB | — |

First frame after `loadfile`: 150–170 ms (warm) and up to ~1 s on the very first run (cold DLL/driver load). Budget: ≤ 300 ms warm, ≤ 700 ms first video.

Owner's eye test: playback **smooth** in both; controls and the translucent overlay bar work; **drag-resize stutters in both** (the same OpenGL-on-Intel/Windows weakness as S1).

Findings:
1. mpv rebuilds its scaler for every new target size (~15 ms per resize step). **Debouncing** (keep rendering at the old size and let Slint scale until the size has been stable for 150 ms) fixes the timer-driven resize test completely. Interactive drag still stutters because of the GL driver (S1).
2. On Windows, backend A can only use hardware decoding in **copy-back** mode (`d3d11va-copy`: GPU → RAM → OpenGL), which costs memory bandwidth.
3. The frame interval p95 of about 50 ms for 30 fps content means some frames are shown for 3 display refreshes instead of 2 (`video-timing-offset=0` + Slint's redraw scheduling). It isn't visible to the owner on test patterns; Phase 3 should use mpv's frame timing (`report_swap` / target time) for even pacing.
4. Memory with GPU renderers is high (277–974 MB), and it grows during resize (texture churn).

### S3 — backend B (mpv's own `vo=gpu-next`/D3D11 in a native child window, controls below)
| Case | UI renderer | Hwdec used | Video fps | VO drops | Peak RSS | CPU | First frame |
|---|---|---|---|---|---|---|---|
| 1080p30 H.264 | skia / software | **d3d11va (zero-copy)** | 30.0 | 0 | 378 / **224 MB** | 0.7 / 0.4% | 430 / 345 ms |
| 1080p30 H.264, auto-resize | skia / software | d3d11va | 30.0 | **0** | 474 / 336 MB | 1.8 / 2.0% | 347 / 367 ms |
| 2160p30 HEVC | skia / software | d3d11va | 30.0 | 0 | 561 / 422 MB | 0.6 / 0.4% | 298 / 324 ms |
| **No-GPU sim** (`d3d11-warp`), CPU decode, 2 cores, 1080p30 H.264, default `gpu-next` | software | no | 30.0 | **200 of 300** | 195 MB | **90%** | 683 ms |
| same, `gpu-next` + `profile=fast` | software | no | 30.0 | 187 | 175 MB | 94% | 193 ms |
| same, **`vo=gpu` + `profile=fast`** | software | no | 30.0 | **0** | 158 MB | **33%** | 169 ms |
| same, `vo=gpu` + `profile=fast`, 1080p30 HEVC | software | no | 30.0 | 0 | 163 MB | 36% | 140 ms |
| same, `vo=gpu` + `profile=fast`, 1080p60 H.264 | software | no | 60.0 | 0 | 160 MB | 65% | 172 ms |
| same, `vo=gpu` + `profile=fast`, 2160p30 HEVC | software | no | 30.0 | 0 | 299 MB | 46% | 195 ms |

(`vo=direct3d` measured 9% CPU, but `d3d11-warp` does not apply to Direct3D 9, so that run still used the real GPU. It is not a valid no-GPU result.)

Owner's eye test: playback **smooth**, **drag-resize smooth** with both UI renderers, controls work, nothing covers the controls.

Findings:
1. Backend B is the best Windows path measured: zero-copy hardware decoding, no drops even while resizing, lowest CPU, and the UI renderer can be the smooth one from S1.
2. Its cost is the **airspace rule**: nothing can be drawn over the video, so controls go below it. Overlay chrome (fullscreen auto-hide bar) would need a separate transparent top-level window over the video. Not tested yet.
3. Lite mode on Windows must switch mpv to **`vo=gpu` + `profile=fast`**. The default `gpu-next` is far too heavy when Direct3D falls back to the CPU.
4. Still pending: a real old CPU (this CPU's cores are roughly 3× faster than a Lite-tier Celeron), and Linux (X11 `wid`; Wayland has none, so backend C).

### S4 — backend C (mpv software render API → CPU buffer ≤ 854×480 → Slint image, on a render thread)
UI renderer: Slint `software`. CPU decoding (`hwdec=no`), `sw-fast=yes`.

| Case | Video fps | mpv SW render p50 / p95 | Peak RSS | CPU | First frame |
|---|---|---|---|---|---|
| 1080p30 H.264, all cores | 30.1 | 0.71 / 0.98 ms | 200 MB | 1.2% | 82 ms |
| 1080p30 H.264, 2 cores | 30.0 | 1.60 / 1.80 ms | **102 MB** | **14%** | 84 ms |
| 1080p30 HEVC, 2 cores | 30.0 | 1.69 / 2.02 ms | 107 MB | 15% | 75 ms |
| 1080p60 H.264, 2 cores | 59.8 | 1.65 / 2.89 ms | 104 MB | 25% | 75 ms |

Owner's eye test (2 cores, maximized window): motion **smooth**, picture softer but **acceptable for a fallback**, resize smooth, controls work (drawn on top of the video).

Findings:
1. Backend C is far cheaper than expected, and cheaper than backend B under WARP (14% vs 33% of 2 cores at 1080p30). Rendering at ≤ 854×480 and letting Slint's software renderer scale up is the cheapest path measured. It works on every platform (including Wayland) and allows overlay controls.
2. Its cost is picture quality (upscaled from 480p) and CPU-side YUV→RGB conversion, which matters more on a real Celeron.
3. Measuring on a real old CPU is still pending.

## Phase 1 / S5 — image formats, EXIF orientation, robustness (2026-10-15, release, this PC)
Fixtures come from `spike/s5-images gen` (synthetic: gradient + coloured corner squares; animations from FFmpeg `testsrc2`). Decoders: `image` 0.25.10 (zune-jpeg, png, gif, image-webp, tiff, …), `libheif-rs` 3.0.0 → libheif 1.23.5 (vcpkg, DLL) for HEIC, `avif-decode` 3.0.0 → **rav1d** (memory-safe Rust AV1) for AVIF, `jxl-oxide` 0.12.6 for JPEG XL. All decoding runs single-threaded, the median of 3 runs.

| File | Result | Time |
|---|---|---|
| 12 MP JPEG, EXIF orientations 1–8 | **all 8 correct** (red marker in the expected corner; 5–8 rotate to 3000×4000) | 32–44 ms (1–4), 77–85 ms (5–8, transpose cost) |
| 24 MP JPEG | OK | 65 ms (`image`/zune-jpeg) |
| 12 MP PNG / 16-bit PNG / BMP / TIFF / PPM / QOI | OK | 28 / 49 / 45 / 34 / 26 / 28 ms |
| 12 MP HEIC (x265, q80) | OK | 167 ms |
| 12 MP AVIF (libaom, crf 30) | OK | 77 ms |
| 12 MP JPEG XL (distance 1) | OK | **271 ms** (slowest; check jxl-oxide threading in Phase 2) |
| Lossless WebP 12 MP | OK | 54 ms |
| Animated GIF / WebP / APNG, 30 frames 640×360 | OK, frames counted | 38 / 79 / 50 ms (all frames) |
| PNG content with a `.jpg` name | **opens** (content sniffing) | 29 ms |
| TGA | ❌ "format could not be determined": TGA has no magic bytes, so it **needs an extension fallback after sniffing** | — |
| ICO (PNG-in-ICO, RGB) | ❌ `image`'s ICO decoder only accepts RGBA PNG payloads (quirk; real icons are RGBA) | — |
| Truncated JPEG / GIF | partial image shown (acceptable) | — |
| Truncated PNG / HEIC / AVIF / JXL / TIFF / WebP, empty file, random bytes, PNG "bomb" header (100 000²) | **friendly error, no panic** | — |

**Robustness finding:** our first frame counter hung forever (100% of one core) on a truncated GIF. The cause is that `image`'s animation iterators **keep yielding the same error instead of ending**. Rule for Phase 2: always stop at the first error *and* cap frame counts and work. Phase 8 fuzzing must include time limits, not just crash detection.

### Scaled JPEG decoding (fast first pixel, brief §7.6)
`zune-jpeg` (used by `image`) has **no** DCT-domain scaling; `jpeg-decoder` 0.3.2 does (`Decoder::scale`):

| 24 MP JPEG decoded for a … screen | Decoded size | Time |
|---|---|---|
| full (zune-jpeg via `image`) | 6000×4000 | 79 ms |
| full (jpeg-decoder) | 6000×4000 | 63 ms |
| 1920×1080 | 3000×2000 (1/2) | 44 ms |
| 1366×768 / 960×540 | 1500×1000 (1/4) | 26 ms |
| 480×270 (thumbnail) | 750×500 (1/8) | 19 ms |

### S6 — HiDPI-correct 100%
At **150% Windows scaling** (144 DPI), a 1-px checkerboard shown at "100%" (1 image px = 1 physical px, buffer drawn 1:1 with `phx` units and `pixelated`) looked **flat grey to the owner, with no moiré**. 100% is pixel-exact with the software renderer. Still to do: 100%/125% scaling and the GPU renderer.

### S7 — software-mode zoom/pan (CPU viewport with `fast_image_resize`, single thread)
| 24 MP source → window | fit | 50% | 100% | 200% |
|---|---|---|---|---|
| 1366×768 | 19.8 ms | 13.6 ms | 1.2 ms | 1.2 ms |
| 1920×1080 | 20.3 ms | 17.1 ms | 2.5 ms | 2.4 ms |
| 3840×2160 | 34.3 ms | 35.5 ms | 11.2 ms | 10.3 ms |
(p50 per viewport render; p95 within +12 ms.)

Owner's eye test with the **software renderer on 2 cores**: zoom (anchored at the cursor) and pan felt **smooth at all zoom levels**.
Finding: zoomed-out views of huge images are the expensive case (≈ 20–35 ms here, so ≈ 3× that on a Lite CPU). Phase 2 should keep a **pre-scaled pyramid** (½, ¼, … of the decoded image) and resample from the nearest level, plus cache the last fit frame.

## Phase 2 — core image viewer (2026-12-22, Linux cloud container, release build)
**Machine:** Ubuntu 24.04.5 container (the base of Mint 22), 4 vCPU, 15.7 GB RAM, no GPU (Mesa **llvmpipe** is the only OpenGL), Xvfb 1366×768, files on local disk (page-cached: "warm" numbers only).
This is **neither reference machine**: it stands in for *Typical* (4 cores) and, with `taskset`, for *Lite* (2 or 1 cores, CPU renderer). Nothing here replaces the owner's Mint PC run (§ Still pending).
Test set: `f500` = 510 files (400 × 12 MP JPEG 4000×3000, 60 × 1080p PNG, 40 × WebP, 10 × HEIC); `f10k` = 10,000 (empty) `.jpg` files.
Tools: `--bench-startup` (logs `BENCH first pixel` and quits), `RUST_LOG=info,kinora_bench=debug` (logs every navigation → pixel time, and whether the target was already preloaded), peak RSS = `VmHWM`, keys sent with `xdotool` (XTEST).

| Metric (§10) | Typical budget | Measured, 4 cores | Lite budget | Measured, simulated Lite | |
|---|---|---|---|---|---|
| Launch → first pixel, 12 MP JPEG (warm) | ≤ 250 ms | **63–118 ms** (software renderer); 166–237 ms (femtovg on llvmpipe; 743 ms first, shader cache cold) | ≤ 600 ms | **93–141 ms** (2 cores), **119–153 ms** (1 core) | ✅ |
| Window shown | — | 17–44 ms | — | 16–34 ms | |
| Next/previous to a preloaded image | ≤ 16 ms | mean **9–12 ms**, p95 13–16 ms, max 18.7 ms | ≤ 50 ms | mean 15 ms, p95 31.5 ms (2 cores) | ✅ (rare single frames just over 16 ms) |
| Next/previous to a non-preloaded 12 MP JPEG | ≤ 120 ms | mean **27 ms**, max 42 ms (scaled DCT decode) | ≤ 350 ms | mean 56 ms, max 74 ms (2 cores) | ✅ |
| Folder of 10,000 files: list ready | ≤ 150 ms | **47 ms** (current file shown before the scan finishes) | ≤ 500 ms (HDD) | not measured on an HDD | ✅ (SSD/page cache only) |
| RSS, one 12 MP image open | ≤ 200 MB | **130–171 MB** (software); 213–283 MB (femtovg on llvmpipe) | ≤ 150 MB | **123–150 MB** (2 cores) | ✅ software · ⚠️ llvmpipe GL |
| RSS after flicking through 40–80 images | — | 450–535 MB | cache budget | image cache fills to its budget (256 MB here), then evicts | by design |
| Folder of 500 photos, burst of key presses (20 ms apart) | no visible delay | 80 presses: only painted images are timed (intermediate ones are skipped), no stalls | | 2 cores: same | ✅ |
| Release binary (Linux: femtovg + software, no Skia) | ≤ 30 MB | **28.3 MB** with fat LTO (30.3 MB with thin LTO) | same | | ✅ Linux · Windows ≈ 38 MB vs 40 MB Skia budget (to be measured in CI) |

**Binary size.** The Linux release binary is **30.29 MB** (stripped, thin LTO): it is **at** the 30 MB budget *without* Skia. Windows/macOS add Skia (≈ +10 MB, Phase 1), so they would be ≈ 40 MB.
Where it goes (`cargo bloat`, code only, 19.4 MiB): std 2.1 MiB · zbus + zvariant + accesskit (screen-reader bridge) 1.8 MiB · Slint's text stack (harfrust, read-fonts, skrifa, zeno, parley) 2.4 MiB · rav1d (AVIF) 0.75 MiB · jxl-oxide 0.9 MiB · usvg/resvg/tiny-skia (SVG) 1.0 MiB · winit + wayland 0.9 MiB · image + webp + zune-jpeg 0.9 MiB. Read-only data adds 6 MB (codec tables, Unicode tables, Brotli dictionary).
Experiments (same code): **fat LTO → 28.25 MB** (−2.0 MB; release build 9 min instead of 7 min). Fat LTO plus `opt-level="s"` for all non-hot crates (decoders, scaler and renderers kept at 3) → 29.63 MB: **worse** than fat LTO alone, so not used. **Adopted: fat LTO** in `[profile.release]`, so Linux is at **28.3 MB**, back under 30 MB.
**Owner decision (2026-12-22): option (a)**: the budget is **40 MB for builds with Skia** (Windows/macOS) and Skia stays on Windows; Linux keeps 30 MB. The proposal was: Windows/macOS will be ≈ 38 MB with Skia. Either (a) raise the budget for Skia builds to 40 MB, or (b) keep 30 MB and revisit Skia on Windows (Phase 1 measured Slint's software renderer as smooth there too, at −10 MB). To be measured in Windows CI. Dropping the accessibility bridge (−1.8 MB) is **not** proposed: screen-reader support is a v1 requirement.

**Findings**
1. With scaled JPEG decoding (jpeg-decoder DCT scaling to ≥ the screen size) a non-preloaded 12 MP JPEG costs ~27 ms on 4 cores. That is far inside the budget, so Lite's preload of only 1 image ahead is enough.
2. The CPU renderer is faster *and* lighter than femtovg on llvmpipe in every metric. This confirms ADR 0004: a software GL stack must use Slint's software renderer. The GL probe does this automatically (first run on llvmpipe → Lite + software renderer from the next start).
3. Peak RSS while flicking is dominated by the byte-budgeted image cache (Lite clamp 64–256 MB). On a real 2 GB Lite PC the cache budget is 200 MB (10 % of RAM).
4. Bug found and fixed while measuring: single instance never worked on Linux, because `$XDG_RUNTIME_DIR/kinora/` was never created. Now verified: a second launch hands its file over in 11–17 ms, and a stale socket after a crash is replaced.

**Still pending (needs real hardware):** owner's Mint PC (Intel iGPU + Mesa: femtovg vs software, Wayland session, Nemo "Open with"); a real Lite PC (2 cores without AVX2, 2 GB RAM, HDD: cold-cache numbers and the 10,000-file scan on an HDD); Windows (Skia + software, NASM/vcpkg libheif build); macOS (first build ever).

## Phase 3 — video playback (2026-12-22, Linux cloud container, release build)
**Machine:** the same container as Phase 2 (4 vCPU, no GPU: llvmpipe only, no VA-API/VDPAU, so **all decoding is in software**; no audio device, so mpv plays silently). libmpv 0.37 (Ubuntu 24.04 = Mint 22). Xvfb 1366×768, window 1366×740.
Test files (generated with FFmpeg, `testsrc2` + sine, in the scratchpad, not committed): 1080p30 H.264 + AAC, 20 s, 5.5 Mbit/s; 2160p30 HEVC (x265 ultrafast), 20 s, 13 Mbit/s; plus the small fixtures in `test_data/videos`.
Tools: `kinora_bench` log lines `video first frame ms=…` (from the item becoming current until the first frame is visible, mpv start-up included for the first video) and `video stats` (drops, when the video is left or the app quits); CPU % = utime+stime over 8 s of playback (100 % = one core); `KINORA_VIDEO_BACKEND=texture|window|software` forces a backend; Lite simulated with `--lite` + `taskset`.

| Metric (§10) | Typical budget | Measured, 4 cores | Lite budget | Measured, simulated Lite | |
|---|---|---|---|---|---|
| 1080p H.264 → first frame, **first video** (mpv cold) | ≤ 700 ms | **C 369–396 ms**, **B 305–310 ms**; A (femtovg on llvmpipe, forced) 1.3 s | ≤ 2 s | C 376–390 ms, B 190–319 ms (2 / 1 cores) | ✅ (A on software GL: not used, see below) |
| 1080p H.264 → first frame, **mpv warm** (next video) | ≤ 300 ms | **C 143–182 ms**, **B 161 ms** | ≤ 1 s | C 46–163 ms, B 53–164 ms | ✅ |
| 1080p H.264 30 fps playback | no dropped frames | **0 decoder drops**; output drops 0 (1 in the first 2.6 s of the very first video) | no visible stutter | 0 / 0 on 2 cores **and on 1 core** | ✅ |
| CPU, 1080p30 H.264 | — | C 54 %, B 41 % (A on llvmpipe: 360 %) | — | C 45 %, B 38 % (2 cores) | |
| CPU, 2160p30 HEVC | — | C 154 %, B 142 % | — | C 138–146 %, B 130–143 % (2 cores), 0 decoder drops | |
| RSS while playing 1080p | — | C 159 MB, B 228 MB, A 337 MB | — | C 144 MB, B 225 MB | |
| RSS while playing 2160p HEVC | — | C 339 MB, B 405 MB | — | C 276 MB, B 338 MB | |
| Quit (Ctrl+Q) while a video plays | — | 100–300 ms | | | |
| Release binary (Linux) | ≤ 30 MB | **28.9 MB** (+0.6 MB for video; libmpv itself is a system library) | | | ✅ |

**Backend choice actually made here (automatic):** the UI starts on femtovg, the GPU probe finds llvmpipe → Lite mode, texture backend A dropped → **B (mpv's window)**. With the software UI renderer A is impossible, so even `KINORA_VIDEO_BACKEND=texture` falls back to B. Verified in the logs.

**Findings**
1. **Backend C** (mpv software render, ≤ 854×480 frames scaled by Slint) is cheap: 45–54 % of one core for 1080p, lighter in RAM than B. **B** is the lightest on CPU. **A on software GL** costs 360 % CPU (llvmpipe compositing a 1080p texture every frame): this is why ADR 0004/0002 skip A without a real GPU. A works (picture, subtitles, resize) but must be measured on the Mint PC's Intel GPU.
2. Under Xvfb mpv rejects llvmpipe for `vo=gpu` ("suspected software renderer") and uses its legacy `vo=x11`. On the Mint PC (real Intel GL) `vo=gpu` will be used, which is not measured here.
3. **Bug found and fixed:** with `force-window=no`, mpv destroyed and re-created its X11 output for every video, and the third re-creation killed the process ("XIO fatal IO error 88"). Backend B now keeps its output alive (`force-window=yes`).
4. **Bug found and fixed:** backend A's picture was upside down (`FLIP_Y=0` already gives top-down rows in an FBO, so the texture origin is TopLeft).
5. **Bug found and fixed:** the transport bar covered the bottom of the video, and the subtitles with it. The video is now fitted above the bar. Pop-up menus and the stutter hint would sit under B's native window, so menus open inline (the bar grows and the video window shrinks), and with B the hint/toasts use the top bar.
6. The "may stutter" hint fires for 2160p HEVC in Lite mode (software decoding). On this container it would not have been needed (0 drops), because `testsrc2` is easy to decode. Real 4K camera footage on a 2-core Celeron is much harder, so the heuristic stays as the brief describes. The hint also fires at run time if ≥ 30 decoder drops happen in the first 20 s.

**Still pending (needs real hardware):** Mint PC (Intel iGPU: backend A vs B on X11, VA-API hardware decoding, Wayland session → A or C, audio output, `vo=gpu`); Windows (B with `gpu-next`/D3D11 and the Win32 child window, never run since Phase 1's spike; A on Skia); a real Lite PC (2 cores without AVX2: 1080p H.264 and the hint on real 4K files); macOS (A/C only, first build ever).

## First CI builds on all three OSes (2026-12-23, GitHub Actions, release builds)
The first time this branch (Phase 2 + 3) was built on Windows and macOS. Release binaries, without the libmpv/libheif DLLs:

| OS | Renderers compiled in | Binary | Budget | |
|---|---|---|---|---|
| Linux (ubuntu-24.04) | femtovg + software | **28.9 MB** (28,889,568 B) | 30 MB | ✅ |
| Windows (windows-latest) | Skia + software | **34.9 MB** (34,889,216 B) | 40 MB with Skia | ✅ (Phase 2 estimate was ≈ 38 MB) |
| macOS (macos-latest, arm64) | Skia + software | **25.2 MB** (25,160,768 B) | 40 MB with Skia | ✅ |

fmt, clippy `-D warnings`, all tests and the release build pass on all three; the Linux job also passes both headless smoke tests (images; video with backends C and B). Windows CI used libmpv `mpv-dev-x86_64-20261210-git-afd386480c.7z` (SHA-256 `9F7CB0C5…875D3AF5`, full hash in the job log; Phase 8 must pin one). Fixes it took: two Unix-only test imports (`kinora_platform`), the Xlib parent-window arm compiled only off Windows (`c_ulong` is 32-bit there), and libheif's **libde265 HEVC decoder** missing from vcpkg's `libheif[core]` (the HEIC fixture failed; `docs/setup-windows.md` had the same gap). The app was **not run** on Windows or macOS in CI (no smoke test there): backend B's Win32 child window and the Skia path still need the owner's Windows check.

## Phase 4 — UI polish (2026-12-23, Linux cloud container + GitHub runners, release builds)
Same container as Phases 2–3 (4 vCPU, Mesa llvmpipe, Xvfb 1366×768). Lite simulated with `--lite --renderer=software` and `taskset -c 0-1`.

| Metric (§10) | Budget | Measured | |
|---|---|---|---|
| Launch → first pixel, 12 MP JPEG (warm), Typical (FemtoVG on llvmpipe) | ≤ 250 ms | **117–146 ms** (5 runs; Phase 2: 166–237 ms) | ✅ |
| Launch → first pixel, simulated Lite (2 cores, software renderer) | ≤ 600 ms | **45–55 ms** | ✅ |
| Launch → first pixel, Windows runner (photo.jxl) | — | Skia **427 ms**, software **63 ms** | 🪟 |
| Launch → first pixel, macOS runner (photo.jxl) | — | Skia **2011 ms** (runner GPU), software **191 ms** | 🍎 |
| Idle CPU, photo + filmstrip shown | ~0 % | **0.0 %** over 8 s (software and FemtoVG) | ✅ |
| Release binary, Linux (FemtoVG + software) | ≤ 32 MB (was 30) | **31.4 MB** (31,358,304 B; Phase 3: 28.9 MB) | ✅ (0.6 MB left) |
| Release binary, Windows (Skia + software) | ≤ 40 MB | **38.2 MB** (38,160,896 B; Phase 3: 34.9 MB) | ✅ |
| Release binary, macOS (Skia + software) | ≤ 40 MB | **27.3 MB** | ✅ |

**Binary size.** The new screens added ~2.5 MB of Slint-generated code. Slint inlines every component instance, so the first build was 33.2 MB; drawing toolbar/transport buttons from models (`ButtonRow`), one Settings row template filled from Rust, one tooltip and one timer per window brought it to 31.4 MB. `opt-level = "s"` for the app crate made it *bigger* with fat LTO (35.6 MB) and was reverted. **Proposed fix (owner decision):** (a) if the Mint PC shows the software renderer is good enough as the Linux default (the open question in `docs/setup-linux.md` §5), drop FemtoVG on Linux: an estimated −1 to −2 MB; or (b) raise the Linux budget to 32 MB. The UI wasn't cut to hide the number. **Owner decision (2026-12-24): option (b), the Linux budget is now 32 MB.** That leaves 0.6 MB: Phases 5–6 must watch the size (models instead of inlined components, learning note 20) and report it per phase.

**Backend A black picture (found, not fixed).** Under Mesa llvmpipe, backend A sometimes shows a black video: mpv itself renders black into our texture (read back with `glReadPixels`). The Phase 3 build does it too (2 of 4 runs), so it predates Phase 4; it was missed because the Phase 3 runs happened to be good. Ruled out: drop shadows, the new layout, `sub-margin-y`, window size, the texture hand-over timing, and GL state (stencil, colour mask, pixel store and unpack buffer are now saved/reset/restored anyway, `crates/kinora_video/src/gl.rs`). A is never chosen on software GL by default (Lite → B), so it needs checking on a real GPU (Mint PC).

**Verified in the cloud:** every screen of `docs/design/UI_SPEC.md` §3 in the Normal and Lite looks, dark and light, at scale 1, 1.25, 1.5 and 2 (`docs/manual-tests/phase4/`); keyboard-only operation (Tab, focus ring, Enter); bundled translation with a test `.po` (German string shown for `LANG=de_DE.UTF-8`); the Phase 2/3 smoke tests (images; video with C and B). **Not verifiable here:** screen reader (AccessKit didn't register on the container's AT-SPI bus), reduce-motion and high-contrast switches, real GPUs, Wayland.

## Phase 5 — file actions & OS integration (2026-12-24, Linux cloud container, release build)
Same container as Phases 2–4 (4 vCPU, Mesa llvmpipe, Xvfb 1366×768). Lite simulated with `--lite --renderer=software` and `taskset -c 0-1`.

| Metric | Budget | Measured | |
|---|---|---|---|
| Launch → first pixel, 12 MP JPEG (warm), Typical (FemtoVG on llvmpipe) | ≤ 250 ms | **140–171 ms** (5 runs; Phase 4: 117–146 ms with another 12 MP test file) | ✅ |
| Launch → first pixel, simulated Lite | ≤ 600 ms | **51–90 ms** | ✅ |
| "Open with" list, 400 `.desktop` files (Mint has ~200–400) | — | **7–9 ms** on a helper thread (`open_with_timing`, warm disk cache) | |
| Move to Trash / Undo, same drive | — | one `rename` + a 100-byte `.trashinfo` (< 1 ms of disk work) | |
| Folder watcher | — | one update per burst: 250 ms after the last change | |
| Release binary, Linux (FemtoVG + software) | ≤ 32 MB | **32.84 MB** (32,835,040 B; Phase 4: 31.36 MB) | ❌ **0.84 MB over** |
| Release binary, Windows / macOS (Skia) | ≤ 40 MB | CI run of this commit (see the job's "Binary size" step) | |

**Binary size — where the +1.48 MB went** (measured by building variants, and by symbol sizes in an unstripped build):
- New UI (delete dialog, Open with menu, rename field, toast button, error-card buttons, Settings helper row) and the Phase 5 platform code (`open_with`, `shell`, `trash`, `default_app`, `watch`, clipboard): **≈ 0.95 MB**. Already trimmed: one menu instance for ⋯ and Open with (−90 KB).
- D-Bus calls (file manager `ShowItems`, the portal's app chooser) through `zbus`, which AccessKit already links: **0.27 MB** (measured by stubbing them out).
- `kinora_edit` (merged library) + Save as: **≈ 0.26 MB** (WebP encoder, colour-profile conversion, metadata writers).
- `notify` ≈ 0.12 MB, `arboard`'s image path ≈ 0.05 MB (both included in the first item).

**Proposed fix (owner decision; nothing was cut to hide the number):** Phase 6 (edit mode UI) will add roughly another 0.5–1 MB of Slint code. So (a) decide the Linux renderer from the Mint test: if the software renderer is good enough on the Intel iGPU PC, **drop FemtoVG on Linux** (estimated −1 to −2 MB, the Phase 4 proposal); or (b) **raise the Linux budget to 35 MB** for v1 (Windows/macOS have 40 MB with Skia). Not proposed: dropping the D-Bus integrations (0.27 MB for a correct file-manager selection and the system app chooser) or the accessibility bridge.

**Verified in the cloud** (`xtask/scripts/headless-file-actions.sh`, 22 checks, Normal and simulated Lite; three consecutive green runs): Open with (default first, `%U`/`%f`, history), Rename (F2, Esc, re-sort), Delete with/without confirmation + Undo, "Don't ask again", live folder add/remove, Copy path, Copy image, Show in folder (fallback), wallpaper (PNG direct, AVIF → JPEG), error card → Open with, default-viewer helper. Backend B: the delete dialog hides the native video; menus use the side slot (screenshots by hand). **Not verifiable here:** the real file manager selection over D-Bus, the portal app chooser and save dialog, a real wallpaper change, clipboard managers, Windows Explorer/Recycle Bin UI (the Windows API calls themselves are unit-tested in CI), macOS.

## Phase 6 — edit mode (2026-12-24, Linux cloud container, release build)
Same container (4 vCPU, Mesa llvmpipe, Xvfb 1366×768). Numbers from `xtask/scripts/headless-edit.sh` (the `edit preview` debug lines: one per rendered frame, render time only) and a hand-run 24 MP export. Lite simulated with `--lite --renderer=software` and `taskset -c 0-1`.

| Metric (brief §12 Phase 6) | Budget | Measured, Typical (4 cores) | Measured, simulated Lite (2 cores) | |
|---|---|---|---|---|
| Preview while dragging sliders (3000×2000 photo, 930×620 proxy) | Lite ≥ 15 fps, no input lag; Typical 60 fps | median **3.0 ms**, worst 10 ms per frame | median **5.4 ms**, worst 21.6 ms (≥ 46 fps) | ✅ |
| Preview with straighten (library numbers, `crates/kinora_edit/README.md`) | — | 1366×768: 14.5 ms (4 threads) | 20 ms (2 threads) | ✅ Lite; Typical 60 fps needs ≤ 16.7 ms: at the limit at 1920×1080 (28 ms) |
| Save a copy, 3000×2000 JPEG (crop + rotate + slider) | — | **161 ms** | — | |
| Export a 24 MP JPEG (slider) | — | — | **0.69 s** | |
| Peak RSS while exporting 24 MP on Lite | within the Lite budget | — | **454 MB** (viewer with its image cache + 96 MB source + 96 MB output + encoder) | ✅ on a 2 GB PC; see note |
| Release binary, Linux | ≤ 32 MB | **33.44 MB** (Phase 5: 32.84 MB; edit mode +0.6 MB, as estimated) | | ❌ 1.44 MB over |

**Notes.** The preview renders from a screen-sized proxy on its own thread and only the newest state is rendered (`docs/learning/25-latest-wins-worker.md`), so dragging never queues work; the 60 fps goal on Typical is met for sliders on the CPU; with straighten at 1920×1080 it would need the GPU preview (not built; the brief allows the CPU proxy). The 454 MB peak is the whole process: on a real 2 GB Lite PC the viewer's image cache is capped at 200 MB (10 % of RAM), which brings the peak to about 400 MB. Cropped previews are rendered from the proxy, so a strong crop looks softer on screen than in the saved file (the export renders from the full-resolution original). **Binary size:** the open owner decision of Phase 5 (drop FemtoVG on Linux or raise the budget to 35 MB) now covers 1.44 MB.

**Verified in the cloud** (`headless-edit.sh`, 10 checks, Normal and simulated Lite): enter edit (E), crop by dragging a handle, rotate, slider drag, Ctrl+Z/Ctrl+Y, Save a copy (cropped + rotated pixels, EXIF/GPS kept, orientation reset, original byte-identical, no temp files, copy shown), Esc → Save/Discard/Cancel → Discard, rotation-only JPEG saved losslessly, Save over the original (asks first), HEIC original → JPEG copy (Save hidden, note shown), Ctrl+Q with unsaved edits asks first, Discard then quits. **Not verified here:** Cancel during a long export (the library tests cancellation), real GPUs, the owner's photos (camera EXIF, wide-gamut ICC).

## Phase 7 — packaging (2026-12-24, GitHub Actions runners + cloud container)

| Item | Budget | Measured | |
|---|---|---|---|
| Release binary, Linux, `cargo build -p kinora_app` (local) | ≤ 32 MB | **33.44 MB** | ❌ |
| Release binary, Linux, `cargo build --workspace` (CI, what the `.deb` contains) | ≤ 32 MB | **34.42 MB** (34,421,536 B) | ❌ |
| Release binary, Windows (Skia + software, CI) | ≤ 40 MB | **41.34 MB** (41,337,344 B; Phase 5 state: 39.52 MB) | ❌ 1.34 MB over |
| Release binary, macOS (Skia + software, CI) | ≤ 40 MB | **29.43 MB** | ✅ |
| `.deb` package (xz) | — | **11.0 MB** (installed 33.7 MB) | |
| Windows installer (LZMA, with libmpv/libheif DLLs) | — | **48.5 MB** | |

**Two findings.** (1) A `--workspace` release build is ~1 MB larger than building the app alone (34.41 vs 33.44 MB, reproduced locally); some workspace member unifies extra features into a shared dependency. Phase 8 should find which (or build packages with `-p kinora_app`). (2) Both Linux and Windows are now over their budgets after Phases 5–6 (file actions, edit mode). The decision is the owner's (`docs/HANDOFF-phase8.md` §2): drop FemtoVG on Linux (−1 to −2 MB), software renderer as the Windows default (−10 MB, Phase 1 found it smooth), or raise the budgets.

**Install tests (CI, throw-away machines):** Ubuntu 24.04 installs the `.deb` with `apt` (dependencies resolved), `desktop-file-validate` and `appstreamcli validate` pass (one pedantic note), Kinora is listed for photos and videos in `mimeinfo.cache` (Nemo's "Open With"), the default for `image/jpeg` stays the runner's own, the installed `/usr/bin/kinora` passes the headless smoke test, and `apt remove` leaves nothing. Windows (run of commit `301742b`): libmpv downloaded by pinned tag and its SHA-256 verified; the NSIS installer (48.5 MB) installs silently with the files, an All-Users Start-menu entry and the Open-with/`RegisteredApplications` registration; the **installed** app opens `photo.jxl` and `photo.heic` with the build machine's DLL folders removed from `PATH` (so libmpv, libheif and libde265 really come from the installer); the uninstaller removes the files and the registration. Two installer bugs were found this way and fixed (Start-menu entry only for the installing user; `0BSD` missing from `about.toml`). macOS: `Kinora.app` and the `.dmg` built, the bundled binary starts and renders a photo (run of `475ced2`).

**Owner decision (2026-12-24): budgets raised to 35 MB (Linux) and 42 MB (Skia builds).** All three platforms are now inside them: Linux 34.42 MB (`.deb` build; 0.58 MB left), Windows 41.34 MB (0.66 MB left), macOS 29.43 MB. Phase 8 and later must keep reporting the size, and should look for the ~1 MB that a `--workspace` build adds on Linux.
