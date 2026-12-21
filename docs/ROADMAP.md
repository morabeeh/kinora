# Kinora roadmap and hand-over

The single place any session (local, cloud or Claude Duet) reads to know **where Kinora is and what comes next**. Full spec: `PROJECT_BRIEF.md` §12; rules: `CLAUDE.md`. Update this file at the end of every phase.

## Rules that never change
- **Never start the next phase without the owner's explicit "go".** At the start of a phase: restate goal, files/crates, acceptance criteria and risks, and wait for "go". At the end: fmt + clippy + tests + `cargo deny`, run commands, manual checklist, what changed in the plan, new `docs/learning/` notes, commit, **stop**.
- One branch and one PR per phase (`phaseN/<name>`); ask the owner before pushing to `main` or merging.
- Cloud sessions are headless Linux: they can write code, run `cargo xtask check-all` and fix CI. Anything that must be **seen or timed** (GUI eye tests, video smoothness, Windows-only code, performance budgets) is listed as an **owner task** in `docs/manual-test-plan.md` — never claim it works without that run.

## Cloud environment setup (Ubuntu 24.04 base)
```bash
sudo apt-get install -y build-essential pkg-config git curl cmake nasm \
  libfontconfig1-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb-shape0-dev libxcb-xfixes0-dev libwayland-dev \
  libheif-dev libheif-plugin-libde265 \
  libmpv-dev ffmpeg            # Phase 3 on
cargo install --locked cargo-deny
cargo xtask check-all
```

## Status
| Phase | State | Where |
|---|---|---|
| 0 Environment, skeleton | done | `main` |
| 1 Technical spike | done (Windows); Linux runs pending | branch `spike/phase1` (never merged), ADRs 0002/0004/0005 |
| **2 Core image viewer** | **implemented; CI green on Linux/macOS/Windows; PR #1 open, not merged** | branch `phase2/image-viewer` |
| 3 Video | not started — needs "go" | — |
| 4 UI polish & design system | not started | — |
| 5 File actions & OS integration | not started | — |
| 6 Basic editing | not started | — |
| 7 Packaging | not started | — |
| 8 Hardening & 1.0 | not started | — |

## Phase 2 — what is still pending
**Can be done in a cloud session (on the Phase 2 branch, then push to PR #1):**
1. Criterion benchmarks the brief asks for and Phase 2 didn't add: natural sort of 10,000 names (`kinora_core`) and a 10,000-file folder scan (`kinora_app` scan or a small bench helper). Only `kinora_decode/benches/decode.rs` exists.
2. A headless smoke test on Linux: `xvfb-run` + `SLINT_BACKEND=winit-software` + `kinora --bench-startup test_data/images/photo.jpg` must log "first picture on screen" and exit 0 (proves the Linux binary starts and shows a picture). Add it to CI if it is reliable.
3. Keep CI green; record any Linux-only findings in `docs/perf.md` (clearly marked "cloud container, not a reference machine").

**Owner decisions (block nothing in the cloud, but must be answered before Phase 3 builds on them):**
4. Windows default renderer: software (meets budgets: ~128 ms, ~83 MB) vs Skia (~350 ms, ~300 MB). Changing it updates ADR 0004. See `docs/perf.md` Phase 2.
5. Binary budget: 34.1 MB vs 30 MB — raise to 35 MB, or drop Skia (only with decision 4 = software).

**Owner tasks (need a screen / real hardware):**
6. `docs/manual-test-plan.md` Phase 2 on Windows (mouse wheel, drag, touchpad pinch/swipe, drag-and-drop, Explorer "Open with").
7. Mint PC: Phase 1 checklist (`docs/setup-linux.md` §5) + Phase 2 checklist → decides the Linux renderer (FemtoVG is provisional) and Linux numbers for `docs/perf.md`.
8. Merge PR #1 once happy.

**Deliberately deferred to later phases (not Phase 2 gaps):** filmstrip, thumbnails + freedesktop cache, auto-hide chrome, info panel, settings UI, Fluent icons, rotate view, parented Open dialog, background "date taken" reading → Phase 4; live folder watching, "Open with…" on the error card, recent files → Phase 5.

## Next phases (summary of PROJECT_BRIEF.md §12 — read the brief for the full text)
- **Phase 3 — Video:** `kinora_video` (only place for libmpv FFI, via `libmpv2-sys` + own safe wrapper, ADR 0002) with backends A (GL texture), B (child window; Windows default), C (software buffer) behind one trait with automatic downgrade; transport bar (overlay for A/C, below video for B); poster-frame handoff between photos and videos; lazy mpv init; `hwdec=auto-safe`; Lite settings (`vo=gpu` + `profile=fast` on Windows) and the "may stutter — Open with VLC?" hint. Cloud: wrapper, events, backend C, unit tests. Owner: smoothness and backend A/B on real screens.
- **Phase 4 — UI polish:** write `docs/design/UI_SPEC.md` first and get approval; then theme tokens, Fluent icons, filmstrip, auto-hide chrome, info panel, settings page, shortcuts overlay, accessibility, translations; Lite variants of every effect.
- **Phase 5 — File actions:** Open with… (freedesktop / Windows shell), show in folder, copy, copy path, rename (F2), delete → Trash with Undo, wallpaper, save as/convert, live folder watching, file-type registration.
- **Phase 6 — Editing:** `kinora_edit` edit stack, crop/rotate/straighten/flip, adjustments with CPU proxy preview in Lite mode, atomic metadata-preserving save, lossless JPEG rotation, undo/redo.
- **Phase 7 — Packaging:** `.deb`, AppImage, Flatpak manifest, `.desktop`/metainfo/MIME; Windows NSIS/MSI with bundled DLLs and licenses; macOS later.
- **Phase 8 — Hardening & 1.0:** fuzzing (`exif`, `isobmff`, `format` sniffing are our own parsers), leak check, re-measure budgets on both tiers, llvmpipe smoke test in CI, accessibility audit, docs, v1.0.0.
