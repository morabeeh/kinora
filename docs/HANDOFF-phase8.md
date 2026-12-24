# Handoff: Phase 8 (hardening & 1.0) — written 2026-12-24 by the Phase 5–7 session

Read this first, then `CLAUDE.md` (binding), `PROJECT_BRIEF.md` §11–12 (Phase 8), and the earlier handoffs for the testing tricks (`docs/HANDOFF-phase5.md` §4, `docs/HANDOFF-phase6.md` §5).
**Phase 8 needs the owner's explicit "go"** (CLAUDE.md: "Never start the next phase without the owner's explicit go"; the 2026-12-23 instruction covered Phases 5, 6 and 7 only).

## 1. State
| Phase | State |
|---|---|
| 0–4 | done; owner checks pending (`docs/manual-tests/phase2.md` … `phase4.md`) |
| 5 file actions & OS integration | done, cloud-tested incl. simulated Lite; Windows shell parts in CI (`docs/manual-tests/phase5.md`) |
| 6 basic editing | done, cloud-tested incl. simulated Lite (`docs/manual-tests/phase6.md`) |
| 7 packaging | `.deb`, Windows installer, macOS `.app`/`.dmg` built and tested in CI; AppImage and Flatpak build not done (`docs/manual-tests/phase7.md`, `packaging/README.md`) |
| 8 hardening & 1.0 | **next, after the owner's go** |

## 2. Open owner decisions (collected)
1. ~~Binary size~~ **decided (owner, 2026-12-24): budgets raised to 35 MB (Linux) and 42 MB (Skia builds).** Now: Linux 34.42 MB as packaged (33.44 MB app-only), Windows 41.34 MB, macOS 29.43 MB, so about 0.6 MB is left on both Linux and Windows. Phase 8 should still find why a `--workspace` build is ~1 MB larger than `-p kinora_app` (`docs/perf.md` Phase 7).
2. **GPL/LGPL source for bundled DLLs** (Windows installer ships libmpv, libheif, libde265): attach the exact source archives to each GitHub release (proposed), or provide a written offer. Nothing is published yet, so nothing is due yet.
3. **Code signing** (Windows OV/EV certificate, ~200–500 €/year) and **notarization** (Apple, 99 $/year): optional; without them SmartScreen/Gatekeeper warn.
4. **The pinned libmpv build** (`20261210`) can disappear from shinchiro's releases: mirror it as an asset of our own release (needs the owner, it is an outward action).
5. Still open from Phase 4: review of `docs/design/UI_SPEC.md` (D1–D16 adopted as defaults).

## 3. Phase 8 scope (brief §12) and what earlier phases prepared
- Fuzzing (`cargo-fuzz` on `kinora_decode::decode`, the `.desktop`/`mimeapps.list` parsers, `kinora_edit` metadata parsers); corrupted-file corpus (truncated fixtures already in `test_data/`).
- Memory-leak check: long slideshow over 5,000 files (generate them; watch RSS over time), and repeated edit sessions (the preview thread must end with each session).
- Performance re-measure on both tiers (ideally a real low-end laptop with Mint).
- CI job with the test suite and a headless smoke test under Mesa llvmpipe with the software renderer: **already there** (Linux job: smoke, video, file actions, edit, `.deb` install test).
- Accessibility audit (Orca, NVDA): AccessKit didn't register on the container's AT-SPI bus (Phase 4).
- Manual test plan on all platforms: `docs/manual-tests/phase2.md` … `phase7.md`.
- README with screenshots (our own: `xtask/scripts/headless-ui-shots.sh`, `headless-edit.sh` make them), user guide, CONTRIBUTING, issue templates, v1.0.0 tag and release.
- Also from Phase 7's "not done yet": AppImage (linuxdeploy), Flatpak build, MSI (optional).

## 4. Facts worth knowing
- Every scripted UI test is in `xtask/scripts/` and runs in CI on Linux; they need `xdotool windowfocus` after start (no window manager under Xvfb), and should retry actions that depend on decoding finishing (see `enter_edit` in `headless-edit.sh`).
- CI cancels a running workflow when a newer one starts for the same branch (`concurrency` in `ci.yml`): dispatch once, after the last push.
- `THIRD_PARTY_NOTICES.md` is generated (git-ignored) by `cargo xtask licenses`; CI does it before packaging. It needs `cargo-about` (not installed in the cloud container).
- Commit messages: write them to a file and use `git commit -F` (backticks in a double-quoted `-m` are run by the shell).
- Learning notes: next number **27**.
- New `#[allow]`s in Phases 5–7 (all with reasons): `clippy::print_stdout` in the two dev-tool examples (`kinora_platform/examples/clipboard_read.rs`, `kinora_edit/examples/image_info.rs`); `clippy::as_conversions` in `kinora_core::geometry::to_ui` (f64 → f32 for Slint); `clippy::struct_excessive_bools` on `viewer::crop_drag::Grip` (four edges).
