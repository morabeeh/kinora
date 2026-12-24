# Handoff: Phase 6 (edit mode UI) and Phase 7 (packaging) — written 2026-12-24 by the Phase 5 session

Read this first, then `CLAUDE.md` (standing rules, binding), `docs/HANDOFF-phase5.md` §0 and §4–5 (owner instructions, how to test here, facts that still hold) and `PROJECT_BRIEF.md` §5.7, §7.6 (editing preview on Lite), §10, §12 (Phases 6–7).

## 1. Check before anything else
- `git log --oneline | grep -c "feat(app): Phase 5 file actions"` prints 1, and `git log --oneline | grep -c "Merge branch 'claude/kinora-edit-lib'"` prints 1 (the `kinora_edit` library is merged).
- CI: the last run of this branch must be green on Linux, Windows and macOS (see §5 for what the Phase 5 CI found and fixed).

## 2. State
| Phase | State |
|---|---|
| 0–4 | done; owner checks of 2–4 pending (`docs/manual-tests/phase2.md` … `phase4.md`) |
| 5 file actions & OS integration | **done** (this session), tested in the cloud incl. simulated Lite; Windows shell parts unit-tested in CI; owner check pending (`docs/manual-tests/phase5.md`) |
| 6 basic editing | library `kinora_edit` **done and merged** (see `crates/kinora_edit/README.md`); the edit-mode **UI is next** |
| 7 packaging | after 6 |

Owner decisions taken 2026-12-24 (through another session): Linux binary budget 32 MB; Windows default renderer Skia with software fallback (D17).
**Open owner decision:** Linux release binary **32.84 MB vs 32 MB** (`docs/perf.md` Phase 5: breakdown and proposal — drop FemtoVG on Linux after the Mint test, or raise to 35 MB). Phase 6 will add more Slint code; report the size at the end of Phase 6 too.

## 3. Phase 6 plan (goal, files, acceptance, risks — brief §12)
**Goal:** the edit mode of `docs/design/UI_SPEC.md` §3.8–3.9 and §4.4 on top of `kinora_edit`.

**Files:** new `crates/kinora_app/ui/edit.slint` (edit bar, canvas overlay with crop frame/handles/grid, side panel with Crop/Adjust tabs, slider rows from a model); new `crates/kinora_app/src/viewer/edit.rs` (edit session: `Source`, proxy, `EditStack`, a latest-wins preview render thread, save/export worker with progress and Cancel); small changes in `app_window.slint` (Edit button in the top bar, `editing` state, the unsaved-changes dialog = `ConfirmDialog` with a third button), `main.rs` (edit keys), `chrome.rs` (shortcuts table: edit group).

**Flow (from `crates/kinora_edit/README.md`):** Edit (E / Ctrl+E / top-bar button, photos only) → worker: `Source::open(path, budget)` + `proxy(source.image(), canvas_px)` → preview = `render(&proxy, &state)` on a render thread, newest state wins (C#: a `Channel` with capacity 1, `DropOldest`) → sliders/handles use `apply_dragging` + `end_drag` (one undo step per drag) → Save a copy / Save on a worker with `CancelToken` and progress → on success leave edit mode and show the saved file (insert it into the folder list; the watcher would add it anyway).
- Crop tab shows the straightened frame **uncropped** with the crop rectangle drawn over it (dim outside, 8 handles, thirds grid while dragging); Adjust tab shows the full result.
- Save (overwrite) only when `source.can_overwrite()`; asks once (new setting); HEIC/AVIF/… show "Saved as a JPEG copy". Rotation-only JPEG → `SaveMethod::LosslessJpeg` → toast "Saved without quality loss".
- Esc / ← Back with unsaved changes → "Save your changes…? Cancel / Discard / Save a copy" (UI_SPEC §3.12).
- Under backend B the edit mode is photos-only, so no native video window is involved.

**Acceptance (brief §12):** round-trip tests pass (library: done); edited copies keep EXIF (library: done; check through the UI on a real JPEG with GPS); an interrupted save never damages the original (library: done; UI must never offer a non-atomic path); preview ≥ 15 fps while dragging sliders in the simulated Lite setup (measure: log `edit preview ms=` per frame); exporting a 24 MP photo on Lite stays inside the memory budget (measure peak RSS with `/usr/bin/time -v`, `--lite`, `taskset -c 0-1`); 60 fps on Typical is a GPU-preview goal — CPU-only measurements go in `docs/perf.md` honestly (the library README has the numbers: 1366×768 proxy 8–20 ms, with straighten 14–38 ms).

**Risks:** binary size (keep one slider template in a `for`, one handle template, no per-instance tooltips); keyboard focus (Phase 5 found that `init => { self.focus() }` in elements created under `if` doesn't take — route keys through the window's key handler as the delete dialog does, `UI_SPEC.md` §12 item 14); straighten + crop math (use `kinora_edit::geometry`, never re-derive in Slint); memory on Lite (source RGBA + proxy + output during export).

**Test:** extend the scripted approach of `xtask/scripts/headless-file-actions.sh` (`headless-edit.sh`): enter edit mode, rotate, drag a slider by `xdotool mousedown/mousemove/mouseup`, Ctrl+Z/Ctrl+Y, Save a copy, then check the copy with `kinora_decode`/EXIF (a tiny example binary like `kinora_platform/examples/clipboard_read.rs` can print dimensions and the orientation tag).

## 4. Phase 7 (after 6)
As `docs/HANDOFF-phase5.md` §3 describes, plus what Phase 5 prepared:
- App ID **`io.github.morabeeh.Kinora`** (`kinora_platform::open_with::APP_ID`): `.desktop`, AppStream and the Flatpak manifest use it. `kinora_platform::default_app::desktop_entry_text` is the reference `.desktop` content (MIME list = `all_mime_types()`); the package's copy must match (a test could compare them).
- Windows registration: `default_app::register_under` writes the per-user ProgID `Kinora.Media`, `Capabilities` and `RegisteredApplications`; the NSIS installer should write the same keys under HKLM (or HKCU for a per-user install) and remove them on uninstall.
- AppImage: child processes inherit AppImage's `LD_LIBRARY_PATH` etc. "Open with" launches other apps, so restore the original environment for them (AppImage's `*_ORIG` variables) — `kinora_platform::open_with::spawn_detached` is the one place to do it.
- Flatpak: inside the sandbox the host's `.desktop` files aren't visible; "Open with" must use the portal there (`choose_other` already does), Trash goes through the portal / `gio`, and Show in folder works through D-Bus (`--talk-name=org.freedesktop.FileManager1`).

## 5. Facts from Phase 5
- **Focus:** `init => { self.focus(); }` doesn't take effect for elements created under `if` (dialog, error card). Closing a menu/dialog/rename field must give focus back to the viewer (`AppWindow.focus-canvas()`, and the `changed menu-open` handler). Under Xvfb (no window manager) every scripted run must `xdotool windowfocus` after starting the app.
- **Windows paths:** compare paths from the shell with `location_key` style normalisation (short 8.3 names, `\\?\`, case). CI found this; the Recycle Bin round trip is now a CI test.
- **CI on macOS** catches lints in `#[cfg(target_os = "macos")]` code that Linux/Windows clippy can't see (e.g. `unnecessary_wraps` on a stub). Keep macOS stubs out of `imp` modules or make them return `Err`.
- The ⋯ menu is built in Rust (`toggle_more_menu`); add "Edit" rows there, not in Slint.
- New `#[allow]`: one, in `crates/kinora_platform/examples/clipboard_read.rs` (`clippy::print_stdout` for a dev tool that prints its result).
- Learning notes: next number **25** (22–24 Phase 5; 30–33 came from the `kinora_edit` session).
- `docs/manual-tests/phase5.md` lists what only real hardware can check.

## 6. End of each phase
As in `docs/HANDOFF-phase5.md` §6: all checks, `CHANGELOG.md`, `docs/perf.md`, `CLAUDE.md` "Current phase", `docs/manual-tests/phase<N>.md`, the next handoff, commit, push, CI, and a short owner summary (complete, tested, needs real hardware, open decisions).
