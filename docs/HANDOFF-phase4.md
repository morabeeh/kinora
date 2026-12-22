# Handoff: start of Phase 4 (written 2026-12-23 by the Phase 2–3 session)

Read this first, then `CLAUDE.md` (standing rules, they override everything here) and `PROJECT_BRIEF.md` (§5 UI, §7.6 Lite, §10 budgets, §12 Phase 4).

## 0. Check before anything else
- You must be on branch `claude/adoring-wozniak-vhu81u` and it must contain Phase 2 and Phase 3. Check: `git log --oneline | grep -c "feat(app): video playback"` must print 1, and this file must exist. If either fails, the push from the previous session didn't happen: **stop and tell the owner.** Don't rebuild Phase 2/3.
- Never push to `main`. Push only to `claude/adoring-wozniak-vhu81u`. No pull request unless the owner asks.
- CI has **never run** on Phase 2/3 (GitHub access was broken until the push). After the first push, trigger it: `gh api -X POST repos/morabeeh/kinora/actions/workflows/ci.yml/dispatches -f ref=claude/adoring-wozniak-vhu81u`. Watch it, and fix what fails before Phase 4 work: Windows and macOS have never been built. Expect problems in: the Windows libmpv step (downloads shinchiro's latest `mpv-dev-x86_64-2*.7z`, builds `mpv.lib` with dumpbin/lib), the vcpkg libheif step, the Win32 code in `crates/kinora_app/src/video.rs` (`parent_window`) and `crates/kinora_video/src/window.rs`, and macOS (first build ever; `brew install mpv`). Record the Windows release binary size (budget **40 MB** with Skia, owner decision 2026-12-22).

## 0b. Owner decision: which Phase 2 (2026-12-23)
GitHub also has branch `phase2/image-viewer`: an older Phase 2 built on Windows (2026-10-15), with PR #1 open and a `docs/ROADMAP.md` that lists Phase 3 as "not started". The owner chose **this branch** (cloud Phase 2 + Phase 3) as the line of work. So:
- Close PR #1 without merging. Leave a short comment: "Superseded by branch claude/adoring-wozniak-vhu81u (Phase 2 + 3), owner decision 2026-12-23", ending with the footer required by your instructions. Don't delete the branch: it holds the Windows Phase 2 measurements.
- Useful from that branch, to read only and not merge: its Windows numbers in `docs/perf.md` (software renderer ≈ 128 ms / 83 MB vs Skia ≈ 350 ms / 300 MB first pixel/RSS on Windows) and its open question on the **Windows default renderer** (software vs Skia). The owner hasn't decided that yet; ask in the Phase 4 summary. The binary budget is already decided (40 MB with Skia).
- This branch's Phase 2 has **never been built or run on Windows**. The first CI run is its first Windows build.

## 1. Status
| Phase | State |
|---|---|
| 0 | done |
| 1 | done on Windows (spike branch `spike/phase1`, never merged) |
| 2 core image viewer | done, tested on Linux in the cloud. Owner check on Mint/Windows pending (`docs/manual-tests/phase2.md`) |
| 3 video playback | done, tested on Linux in the cloud. Owner check pending (`docs/manual-tests/phase3.md`) |
| 4 UI polish & design system | **next** |

Owner decisions so far: binary budget 30 MB on Linux, 40 MB for Skia builds (Windows/macOS), Skia stays on Windows. Still open: the Linux default renderer (femtovg vs software) and the Linux video backend default (A vs B), both waiting for the owner's Mint PC (`docs/setup-linux.md` §5–§7).

## 2. Phase 4, in this order (brief §12)
1. **Write `docs/design/UI_SPEC.md` first and get the owner's approval. Build no UI before the approval.** It must have ASCII wireframes of every screen/state: viewer image, viewer video, error card, edit-crop, edit-adjust, settings, info panel, empty start screen. Each one comes in its normal and its **Lite/software-renderer** variant (brief §5: shadows → borders, translucency → solid, no animation, designed rather than just switched off), at 1366×768. Add the full keyboard shortcut table, the theme tokens (light/dark), icon list, motion rules and accessibility names. Then commit, push, and send it to the owner with a short summary of the choices they must approve. **Stop there.**
2. After approval: theme tokens (light/dark/system) in `crates/kinora_app/ui/theme.slint`, Fluent UI System Icons, top bar, edge arrows, filmstrip (F), auto-hide chrome, animations (reduce-motion aware), info panel, settings page (Settings → Performance shows the detected tier), shortcuts overlay, accessibility names, translation plumbing.
3. **Done when** (brief): the UI matches the spec at 100/125/150/200 % scaling, in light and dark, in the software-renderer/Lite variant, at 1366×768; keyboard-only operation works; a screen reader announces the controls; Settings → Performance shows the right tier.

## 3. Facts the Phase 4 design must respect (learned in Phases 2–3)
- **Video backend B is a native mpv child window.** Anything Slint draws where that window sits is hidden under it. Today `Video::layout` (`crates/kinora_app/src/video.rs`) places it between `top-bar-height` and `transport-height` (out properties of `AppWindow`, `ui/app_window.slint`). A `changed transport-height` handler re-runs the layout. With B, the stutter hint and toasts move into the top bar. Auto-hide chrome, the filmstrip, the info panel and menus must all either avoid that rectangle or tell Rust to resize it. Pop-ups (`PopupWindow`) would be covered, which is why the transport menus are inline rows today.
- The transport bar doesn't auto-hide yet, so for A/C the video is fitted *above* it, otherwise it covers the subtitles. With auto-hide, decide how subtitles stay visible (refit, or mpv `sub-margin-y`).
- Lite mode exists: `Theme.lite` (solid bars, `Theme.motion` = 0 ms). It is switched on automatically when the GPU probe finds software OpenGL (llvmpipe), and then the next start uses the software renderer (ADR 0004).
- Buttons use text/emoji glyphs today (`ui/widgets.slint` `BarButton`, `ui/transport.slint`: ⏮ ↺ ⏸ ▶ ↻ ⏭ 🔇 🔊 🔁 📷 ⛶). Their look depends on system fonts, and Fluent icons replace them. Icons are a new asset: check the MIT license and add it to `THIRD_PARTY_NOTICES.md` by hand (`cargo xtask licenses` only covers crates). Brief §9: copy nothing from proprietary products; system UI font, no bundled Segoe/SF.
- `@tr(...)` is already used in `transport.slint` and the stutter hint. Slint 1.18.1 is pinned (`~1.18.1`, features in root `Cargo.toml`, incl. `unstable-winit-030`). Check Slint's docs for translations (bundled vs gettext), colour scheme and scale factor before choosing.
- Settings live in `kinora_core::settings` (TOML via `crates/kinora_app/src/settings_store.rs`; `KINORA_CONFIG_DIR` overrides the folder for tests). The hardware tier is `kinora_core::hardware` (`HardwareInfo::tier()`, `Budgets`).
- Current keys (`crates/kinora_app/src/main.rs`, `handle_key` / `handle_video_key`):
  - Images: ←/PageUp, →/PageDown previous/next · Home/End · Ctrl+←/→ and ↑/↓ pan · +/= and −/_ zoom · Ctrl+0 fit · Ctrl+1 100 % · R rotate clockwise, Shift+R counter-clockwise · F11 full screen, Esc leaves it · Ctrl+O open · Ctrl+Q/Ctrl+W quit · Space and `,`/`.` animation play and frame step.
  - Videos: Space/K play/pause · J/L and Shift+←/→ ±10 s (←/→ seek if setting `arrow-keys-seek`) · ↑/↓ volume · M mute · `,`/`.` frame step · double-click full screen.
  - Mouse: wheel = zoom (setting), horizontal swipe and mouse buttons 4/5 = previous/next, double-click = fit/100 %, drag = pan.

## 4. Environment and testing (cloud container)
- The personal environment "kinora" has a setup script that installs libmpv-dev, libheif-dev + plugins, NASM, FFmpeg, Xvfb, xdotool, ImageMagick, cargo-deny and the Windows Rust target. Without it: `sudo apt-get install` those (see `docs/setup-linux.md` §1), and **ask the owner before installing** (CLAUDE.md).
- `cargo xtask check-all` = fmt + clippy -D warnings + 106 tests + cargo deny (all green at handoff). A release build takes ~4 min (fat LTO).
- Headless app tests: `xtask/scripts/headless-smoke.sh` (images) and `xtask/scripts/headless-video-smoke.sh` (mixed photo/video, `KINORA_VIDEO_BACKEND=software|window|texture`). Both are in CI.
- Xvfb tips:
  - `export DISPLAY` for xdotool too.
  - Run `xdotool windowfocus --sync` before keys, or they go nowhere.
  - `--renderer=software` forces the CPU renderer. Without it you get femtovg on llvmpipe, and the app then switches to Lite.
  - Scaling: Slint reads `SLINT_SCALE_FACTOR` (check this in Slint 1.18).
  - Screenshots: `import -window root`, then `montage` for contact sheets. Look at every screenshot yourself.
- Measurements: `--bench-startup`, `RUST_LOG=info,kinora_bench=debug` (navigation timing, `video first frame`, `video stats`), `--lite` plus `taskset -c 0-1` to simulate Lite.
- Windows type-check from Linux: `CARGO_TARGET_DIR=<scratch>/tgt-win cargo clippy -p kinora_video -p kinora_core --target x86_64-pc-windows-msvc`. kinora_app can't be checked this way (rav1d's assembly needs MSVC).

## 5. Rules worth repeating (full list in CLAUDE.md)
- Explain in C# terms. Every new Rust concept gets a `docs/learning/` note (≤ 1 page). Next number: **19**.
- No unwrap/expect/panic/indexing/`as` in non-test code. `unsafe` only in kinora_video/kinora_platform. Every `#[allow]` gets a reason in the code and is reported to the owner. Already reported: scoped `unsafe_code` in kinora_video; `struct_excessive_bools` on `VideoSettings`; one f64→f32 `as` in `kinora_core::video::fraction`; unwrap/expect in two test files.
- New dependency: verify version/maintenance/license on crates.io, pin it in `[workspace.dependencies]`, and report name, version, license, why and one alternative.
- Conventional Commits, small, each green. Update `CHANGELOG.md`, `docs/perf.md`, `CLAUDE.md` "Current phase" and a `docs/manual-tests/phase4.md` at the end of the phase.
- Never claim something works without running it. Say what was verified in the cloud and what needs the owner's hardware (Mint PC with Intel iGPU, Windows 11, no Lite PC yet, no Mac).
- End of phase: run all checks, then write the owner a clear summary of which phases are complete, what the tests showed, and which checks still need real hardware.

## 6. Known open items carried over
- Not verified in the cloud: drag-and-drop, the native open dialog, window raise on single-instance hand-over, screen reader, audio output, hardware video decoding, backend B on Windows, backend A on a real GPU, Wayland, full screen.
- Windows CI takes the latest libmpv build and only logs its SHA-256. Phase 8 packaging must pin one.
