# Kinora QA red-team report (Phases 1–7)

Started 2026-12-24 by the QA orchestrator session on branch `claude/qa-hardening`, at the owner's request: an adversarial review of everything built in Phases 1–7 — review the code while deliberately disagreeing with earlier decisions, hunt bugs, test with hostile files in every environment that can be simulated, fix what is found.

Status: **in progress** (this file is updated as workstreams land; `docs/qa/RESUME.md` says where to pick up).

## 1. How the work was split
| Workstream | Who | Branch | Findings file |
|---|---|---|---|
| `kinora_core` + `kinora_cache` review | cloud sub-session | `claude/qa-core-cache` | `review-core-cache.md` |
| `kinora_decode` + hostile image corpus | cloud sub-session | `claude/qa-decode` | `review-decode.md`, `corpus.md` |
| `kinora_video` + video corpus | cloud sub-session (queued: account session limit) | `claude/qa-video` | `review-video.md` |
| `kinora_edit` + save chaos | local agent | `claude/qa-edit` | `review-edit.md` |
| `kinora_platform` + filename/folder chaos | local agent | `claude/qa-platform` | `review-platform.md` |
| `kinora_app` + UI/UX conformance | cloud sub-session (queued: account session limit) | `claude/qa-app-ux` | `review-app.md`, `ux-conformance.md` |
| xtask + CI + packaging | local agent | `claude/qa-build-pkg` | `review-build-pkg.md` |
| Linux environment matrix | orchestrator | `claude/qa-hardening` | `matrix.md` |
| Windows/macOS runner matrix | orchestrator | `claude/qa-hardening` | `matrix.md` §2 |

Fuzzing, soak/RSS-over-time, perf re-measure, AppImage/Flatpak, 1.0 docs and the screen-reader audit belong to the Phase 8 session and are not duplicated here.

## 2. Bugs
(filled in as branches are merged; IDs link to the per-area review files)

| ID | Severity | Area | Summary | How found | Environment | Status |
|---|---|---|---|---|---|---|
| PKG-VULKAN | **critical (probable)** | packaging (Windows) | the pinned libmpv-2.dll imports `vulkan-1.dll` at load time; Kinora links libmpv at load time, so on a PC without a Vulkan loader the app can't start at all (STATUS_DLL_NOT_FOUND) | runner matrix: windows-2022 tests failed; DLL load check named `vulkan-1.dll` (MISSING); windows-2025 has it and passes | Windows Server 2022 runner; real-PC risk: Basic Display Adapter, VMs, older Intel iGPUs (Lite tier) — not checked on a real PC | confirmed by Phase 8; fix assigned to `claude/p8-packaging` (delay-load libmpv with a LoadLibrary probe, bundled pinned Vulkan loader, windows-2022 install check); the QA matrix will verify it |
| PLAT-WATCH-LOOP | **high** | platform | endless re-decode loop on Linux: the folder watcher reported Kinora's own file *reads* (inotify open/close-nowrite) as changes, so every shown image and its neighbour were decoded again every 250 ms, forever (idle 13 s: 105 decodes, 2–3 s CPU; on 4K the 24 MP photo stayed blank) | env matrix: blank 4K screenshot → decode log → `watch.rs` | Linux (inotify) — every Linux user | fixed in 0ce7282 (after: 3 decodes, ~0 s CPU; regression test fails on the old code) |
| VID-SIGTERM | medium | video | SIGTERM lost while mpv starts audio through SDL (no audio server): app keeps running after logout/`kill`/`timeout` | env matrix: `timeout` left two players running; `/proc/<pid>/status` SigCgt showed SIGTERM caught only during audio start-up; `SDL_NO_SIGNAL_HANDLERS=1` removes it | Linux, Xvfb, no audio device, backends B and C | fixed in 232c52e (`qa-signals.sh`: 1/30 failures before) — after-fix run pending |
| CORE-07 | high | core | one bad value in `settings.toml` reset *every* setting to defaults, and the app then saved that — wiping the user's settings | review (`review-core-cache.md`) | any | fixed on `claude/qa-core-cache` (4100f81), merged |
| CACHE-02 | medium | cache | dropping stale jobs inside the pool lock could deadlock (regression test hangs on the old code) | review | any | fixed (5a1a687), merged |
| CORE-* / CACHE-* | 6 medium, 7 low, 1 info | core/cache | LRU byte accounting, preload overflow, NaN geometry, rename rules (Windows device names, UTF-16 length), ghost entries after remove, sort speed (natural sort 313 → 87 ms on 100k items) | review + property tests | any | fixed, merged — see `review-core-cache.md` |
| CACHE-03 | medium (perf) | app | A → B → A while A is still decoding starts a second decode of A (pending cleared on every generation change) | review | Lite (1 worker) worst | open, app workstream |
| CACHE-04 | medium | app | filmstrip thumbnail not refreshed after Save over the original | code reading, not run | any | open, app workstream |
| ORCH-1 | medium (perf) | app | (probably PLAT-WATCH-LOOP — re-check) the file opened at start-up is decoded 3× (12 MP PNG: 3 × ~280 ms on one core) | env matrix with `RUST_LOG=kinora_decode=debug` | Linux, `--lite`, `taskset -c 0` | open (app owner) |
| ORCH-2 / PLAT | medium | platform | hardware detection ignores CPU affinity and cgroup memory limits (reports 4 cores / 16 GB under `taskset -c 0` + 1.5 GB cap → Typical tier, 3 decode workers) | env matrix log line `hardware profile` | containers, Flatpak, systemd slices, VMs | fix on `claude/qa-platform` (b302628), not merged yet |
| VID-BACKEND-A-BLACK | medium | video | backend A (texture) black for a 4K video on the hardware renderer under llvmpipe (forced A: 2/2; medium tier: 1/2) | env matrix screenshot check | Linux, Xvfb, llvmpipe | **fixed by 0ce7282** (PLAT-WATCH-LOOP): the log shows the video restarting 14× (`played_s=0.0` each time) because mpv's reads counted as folder changes; after the fix 2/2 pass and the screenshot shows playback. The original Phase 4 report predates folder watching, so it may have had another cause: keep watching |
| ORCH-6 | low (UX) | decode | a missing or unreadable file is reported as "damaged or incomplete (… cannot find the path …)" | runner matrix log, windows-2025 | all | sent to the decode workstream |
| ORCH-3 | low | app | stderr log keeps ANSI colour codes when redirected to a file/journal | env matrix logs | Linux | open |
| ORCH-5 | info | app/platform | high contrast is only detected on Windows; Linux (GNOME/Cinnamon `high-contrast` key) never switches the high-contrast theme | code reading (`desktop.rs`) | Linux | open, proposal |
| P8-DOC-1 | ? | video | (probably the same restart loop, PLAT-WATCH-LOOP — re-check with the fix) backend A on llvmpipe shows 0:00 / 0:00 in the transport bar (reported by the Phase 8 docs session) | screenshots | Xvfb, `--renderer=hardware` | open, for the video workstream |
| P8-DOC-2 | ? | video | backend B: after Space on a video the previous photo stays visible under the transport bar (reported by the Phase 8 docs session) | `headless-ui-shots.sh` shot 17 | Xvfb, `KINORA_VIDEO_BACKEND=window` | open, for the video workstream |

## 3. Environment matrix
See `matrix.md`.

## 4. Could not be tested (and why)
- Real hardware of any kind (the Mint PC with Intel iGPU, a low-end laptop, Windows 11, a Mac): everything here is containers and GitHub runners.
- Wayland input: headless Weston has no virtual-keyboard protocol, so Wayland cases only check start-up and video playback, not key handling.
- High contrast on Linux: the app doesn't read it (ORCH-5), so there is nothing to simulate.
- Audio output: the container has no sound device; mpv runs with no audio.

## 5. Design disagreements and recommendations for the owner
