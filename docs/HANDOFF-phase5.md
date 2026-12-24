# Handoff: Phases 5, 6 and 7 (written 2026-12-23 by the Phase 4 session)

Read this first, then `CLAUDE.md` (standing rules, binding) and `PROJECT_BRIEF.md` (§5.6 file actions, §5.7 editing, §7.6 Lite, §10 budgets, §12 Phases 5–7).

## 0. Owner instructions (2026-12-23, paraphrased from the owner's chat messages)
- Start Phase 5 in a new session; don't wait for the owner or for their approval. Then continue with **Phase 6** and **Phase 7** the same way, as far as usage limits allow. If limits stop the work, stop at the last pushed, green commit and say where to resume.
- Make everything work properly and test it properly: test on every platform you can reach. Here that means Linux in the cloud (including the simulated Lite PC) plus the GitHub Windows/macOS runners. Real hardware (Mint PC with Intel iGPU, Windows 11, a low-end PC, a Mac) stays on the owner's checklist. **Never claim a platform was tested if it wasn't.**
- Use sub-agents or sub-sessions to go faster, without breaking anything. Phases build on each other, so the **main line stays sequential on `claude/adoring-wozniak-vhu81u`**. Only independent work runs in parallel, on its **own branch**, and is merged by the main session after its checks pass (see §3).
- The standing rules in CLAUDE.md still apply: Conventional Commits, each one green; learning notes; new dependencies verified and reported (name, version, licence, why, one alternative); every `#[allow]` reported; no PR unless asked; push only to the session's branch.
- At the start of each phase, still *write down* goal, files, acceptance criteria and risks (brief §12) in the phase's handoff or summary, but don't wait for a "go".

## 1. Check before anything else
- `git log --oneline | grep -c "feat(app): Phase 4 UI"` must print 1, and `docs/HANDOFF-phase5.md` (this file) must exist. If not, the Phase 4 push didn't land: stop and tell the owner.
- Trigger CI after your first push: `gh api -X POST repos/morabeeh/kinora/actions/workflows/ci.yml/dispatches -f ref=<branch>`. It takes about an hour (Windows is slowest). macOS jobs sometimes get no runner and are cancelled after 15 min. That isn't a code failure: re-run just that job with `gh api -X POST repos/morabeeh/kinora/actions/runs/<id>/rerun-failed-jobs`.

## 2. State at handoff
| Phase | State |
|---|---|
| 0–1 | done |
| 2 image viewer, 3 video | done, tested in the cloud; owner check pending |
| 4 UI polish | done (this session; spec not yet reviewed by the owner), tested in the cloud; start-up tested on Windows/macOS CI; owner check pending (`docs/manual-tests/phase4.md`) |
| 5 file actions & OS integration | **next** |
| 6 basic editing | after 5 (the `kinora_edit` library can start in parallel, §3) |
| 7 packaging | after 6 |
| 8 hardening & 1.0 | last |

Decided 2026-12-24: **Windows default renderer is Skia** (software fallback, as already implemented) and **Linux binary budget is 32 MB** (31.4 MB at the end of Phase 4, so only 0.6 MB left: report the size every phase). Open owner decisions (ask in the end-of-phase summary, don't block on them): the Linux renderer and video backend defaults (`docs/setup-linux.md` §5–7).

Known open bug: **backend A sometimes renders black under Mesa llvmpipe** (pre-existing, `docs/perf.md` Phase 4). Not the default on software GL. Leave it unless you find the cause; it needs a real GPU to judge.

## 3. Plan: Phase 5 on the main line + Phase 6's library in parallel
**Main session (this branch): Phase 5.** Scope from brief §5.6 and §12:
- `kinora_platform`: Open with… (Linux: freedesktop `.desktop` + `mimeapps.list` with correct `Exec` field codes; Windows: shell association APIs + the system "Open with" dialog; macOS: Launch Services, compile-checked only), remember the last 3 choices per type; Show in folder (Nemo/Nautilus via the FileManager1 D-Bus interface or `xdg-open` on the folder; Explorer `/select,`; Finder `-R`); Trash (freedesktop trash spec on Linux, `IFileOperation`/`SHFileOperationW` with undo flag on Windows); set as wallpaper (Cinnamon/GNOME gsettings, Windows `SystemParametersInfoW`); file-type registration and "Set as default viewer" helper; live folder watching (check `notify` crate: licence, maintenance).
- `kinora_app`: unhide the Phase 5 buttons the UI already has a place for (UI_SPEC §2.3, §3.6, §3.12: Delete, Open with ▾, Copy, Copy path, Rename F2 inline, Show in folder, Save as/Convert, wallpaper), the delete-confirm dialog and Undo toast (Ctrl+Z), the error card's buttons. Under backend B, menus go in the side slot and dialogs hide the native video (D8, D9; the code paths exist: `MoreMenu` `as-panel`, `video-hidden`).
- Clipboard: copying the *image* needs a crate (check `arboard`: licence MIT/Apache, maintenance, Wayland support). Copying *text* already works through the hidden `TextInput` in `app_window.slint` (`copy-text`).
- Keep the binary in mind: Slint inlines every component instance. Use `ButtonRow`/models and data-driven rows (learning note 20).
- Done when (brief): "Open with → VLC" works on Mint and Windows (cloud: the menu lists apps from test `.desktop` files and launches one; Windows: compile + CI); deleting goes to Trash and Undo restores it (cloud: test with a temp folder and a temp XDG data dir); renaming updates the list in place.

**Parallel session (own branch `claude/kinora-edit-lib`, created from this branch):** the **`kinora_edit` library only**, Phase 6's non-UI core: edit stack with undo/redo; crop/rotate/straighten/flip geometry; adjustments (brightness, exposure, contrast, highlights, shadows, saturation, warmth) as pure CPU functions with a screen-sized proxy path; encoders (JPEG/PNG/WebP via the `image` crate already in the tree); atomic, metadata-preserving save (EXIF/XMP/ICC kept, orientation reset); lossless JPEG rotation (EXIF orientation update). Round-trip and property tests. **No changes outside `crates/kinora_edit`** except `Cargo.toml`/`Cargo.lock`, so the merge is clean. The main session merges it before Phase 6's UI work, after `cargo xtask check-all` is green.

**Phase 6 (main line, after 5 and the merge):** the edit mode UI from UI_SPEC §3.8–3.9 (edit bar, Crop/Adjust tabs, crop handles and grid, sliders with double-click reset, Save a copy / Save, unsaved-changes dialog), GPU preview not required (CPU proxy everywhere is fine on Lite; measure on Typical), export on a worker with progress and Cancel. Done when (brief §12): round-trip tests pass; edited copies keep EXIF; an interrupted save never damages the original; preview ≥ 15 fps in the simulated Lite setup.

**Phase 7 (after 6):** packaging (brief §12): `.deb` (Mint/Debian, depends on `libmpv2`, `libheif1`), AppImage, Flatpak manifest, `.desktop` + AppStream + MIME + icons; Windows NSIS installer with bundled libmpv/libheif DLLs and their licences, **pinned** libmpv build + SHA-256 (CI currently takes the latest), file associations; macOS `.app`/`.dmg` (unsigned). The app icon is Kinora's own (Phase 4 used a placeholder). CI can build the packages; installing the `.deb` in a clean container is a real test you can run in the cloud.

## 4. How to test here (cloud container)
- `cargo xtask check-all` (fmt + clippy `-D warnings` + tests + deny). A release build takes 3–4 min (fat LTO). **Debug builds of the software renderer are too slow for xdotool scripts; screenshot with release builds.**
- `xtask/scripts/headless-smoke.sh`, `headless-video-smoke.sh` (both in CI), and `headless-ui-shots.sh` (every Phase 4 screen; env `SLINT_SCALE_FACTOR`, `KINORA_THEME`, `KINORA_LITE_MODE`). Pass `--renderer=hardware` + `KINORA_LITE_MODE=false` for the Normal look, `--renderer=software` for Lite. Look at every screenshot yourself.
- Under Xvfb the first run records "llvmpipe" in the config, and the next start then uses the software renderer (Lite). Use a fresh `KINORA_CONFIG_DIR` per run when that matters.
- Simulated Lite: `--lite --renderer=software` + `taskset -c 0-1`.
- Accessibility: `at-spi2-core` and `python3-pyatspi` were installed in the Phase 4 container (use `python3.12`; `/usr/local/bin/python3` lacks the bindings), but Kinora didn't register on the AT-SPI bus there. Leave the screen reader to the owner unless you find why.
- Windows type-check from Linux works for every crate except `kinora_app` (rav1d's assembly needs MSVC): `CARGO_TARGET_DIR=<scratch>/tgt-win cargo clippy -p <crate> --target x86_64-pc-windows-msvc`.

## 5. Facts the next phases must respect (from Phase 4)
- Backend B: nothing Slint draws can cover the native video window. Menus use the side slot, dialogs set `video-hidden` (UI_SPEC D8/D9, §12).
- Hidden-until-ready rule: buttons for actions that don't work yet stay hidden, never greyed out (UI_SPEC §10).
- The Settings page is data-driven: add a row in `SETTING_ROWS` (`crates/kinora_app/src/chrome.rs`) and a key in `kinora_core::settings_ui` (a test checks both lists match).
- Shortcuts: one table, `chrome::SHORTCUTS`; add new keys there and in `main.rs`.
- Strings: `@tr` in `.slint`; `chrome::tr("…")` in Rust.
- Learning notes: next number **22**.

## 6. End of each phase
Run all checks, update `CHANGELOG.md`, `docs/perf.md`, `CLAUDE.md` "Current phase", `docs/manual-tests/phase<N>.md`, write the next handoff, commit, push, trigger CI, and give the owner a short summary: what is complete, what the tests showed, what still needs real hardware, and the open decisions.
