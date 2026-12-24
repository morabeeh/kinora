# CLAUDE.md — standing instructions for Kinora

Full spec: `PROJECT_BRIEF.md` (read it when starting a session). This file is the short version.

## Current phase
**Phase 1 (technical spike) done on Windows (2026-10-15)**: ADR 0002/0004 **accepted for Windows**, ADR 0005 **accepted** (2026-10-15); binary budget **35 MB (Linux)** / **42 MB for Skia builds** (Windows/macOS) — raised by the owner on 2026-12-24 after Phases 5–7 (was 32 / 40 MB); Linux defaults pending (`docs/setup-linux.md` §5). Spike code: branch `spike/phase1` (throwaway, never merged). Never start the next phase without the owner's explicit "go".
**Phase 2 (core image viewer) implemented on branch `claude/adoring-wozniak-vhu81u` (2026-12-22)**, tested on Linux in the cloud (`docs/perf.md` Phase 2, `docs/manual-tests/phase2.md`); owner check on Mint/Windows pending.
**Phase 3 (video playback) implemented on the same branch (2026-12-22)**, tested on Linux in the cloud (backends A/B/C under Xvfb; `docs/perf.md` Phase 3, `docs/manual-tests/phase3.md`); owner check on Mint/Windows pending. Video debugging: `KINORA_VIDEO_BACKEND=texture|window|software`.
**Owner decision (2026-12-23): this branch is the project's line of work.** The older Windows Phase 2 on branch `phase2/image-viewer` (PR #1, and its `docs/ROADMAP.md`) is superseded: close PR #1, don't merge it, don't build on it.
**Phase 4 (UI polish) implemented on the same branch (2026-12-23)**: spec `docs/design/UI_SPEC.md` (not reviewed by the owner yet: they asked to proceed without waiting, so its recommendations D1–D16 were adopted as defaults; D17 decided: Skia on Windows), tested on Linux in the cloud and start-up tested on Windows/macOS CI (`docs/perf.md` Phase 4, `docs/manual-tests/phase4.md`). Linux binary 31.4 MB, inside the 32 MB budget (owner 2026-12-24). Windows default renderer: Skia with software fallback (owner 2026-12-24, D17).
**Owner (2026-12-23): continue with Phases 5, 6 and 7 without waiting for approval**, in follow-on sessions; parallel sessions only for independent work on separate branches.
**Phase 5 (file actions & OS integration) implemented on the same branch (2026-12-24)**, tested on Linux in the cloud incl. simulated Lite (`xtask/scripts/headless-file-actions.sh`), Windows shell/Recycle Bin/registry unit-tested in CI (`docs/perf.md` Phase 5, `docs/manual-tests/phase5.md`). The parallel `kinora_edit` library (branch `claude/kinora-edit-lib`) is merged. Owner decisions (2026-12-24): Linux budget 32 MB, Windows default renderer Skia (D17). Binary budgets raised to 35 MB Linux / 42 MB Skia (owner, 2026-12-24).
**Phase 6 (edit mode UI on `kinora_edit`) implemented on the same branch (2026-12-24)**, tested on Linux in the cloud incl. simulated Lite (`xtask/scripts/headless-edit.sh`; `docs/perf.md` Phase 6, `docs/manual-tests/phase6.md`). Linux binary 33.44 MB (inside the new 35 MB budget).
**Phase 7 (packaging) implemented on the same branch (2026-12-24)**: `.deb` (`cargo xtask deb`), Windows NSIS installer (pinned libmpv + SHA-256), macOS `.app`/`.dmg` (unsigned), Flatpak manifest (unbuilt), own app icon (`cargo xtask icons`); packages built and install-tested in CI (`packaging/README.md`, `docs/manual-tests/phase7.md`). No AppImage yet. **Next: Phase 8, only after the owner's go — `docs/HANDOFF-phase8.md`** (open decisions listed there).
Key Phase 1 results: Windows UI = Skia GPU → software fallback (FemtoVG stutters on Intel); Windows video = mpv child window (backend B), `vo=gpu`+`profile=fast` without a GPU; AVIF = avif-decode/rav1d (needs NASM); see `docs/perf.md`.

## Owner & decisions (2026-10-14)
- Owner is an experienced C#/.NET dev, new to Rust → explain in C# terms; add a `docs/learning/` note (≤ 1 page, C# comparison, pointer into our code) for every Rust concept introduced.
- Develops on **Windows 11** now; **Linux Mint 22 is the #1 target** (covered by CI `ubuntu-24.04` + `docs/setup-linux.md`). Owner's Mint PC: Intel i5, integrated graphics.
- Name Kinora · GPL-3.0-or-later · macOS deferred to v1.1 · wheel default = zoom · VS Code · Flatpak later · **public** GitHub repo `morabeeh/kinora` (made public 2026-10-15 → free CI minutes) · Lite tier simulated (no old hardware yet).

## Commands
```
cargo run -p kinora_app                    # run (binary name: kinora)
$env:SLINT_BACKEND="winit-software"        # PowerShell: force the CPU renderer (bash: SLINT_BACKEND=winit-software)
cargo xtask check-all                      # fmt --check + clippy -D warnings + tests + cargo deny
cargo xtask licenses                       # regenerate THIRD_PARTY_NOTICES.md
cargo xtask icons | deb | macos-app        # packaging (Phase 7, packaging/README.md)
cargo test -p kinora_core                  # one crate
```

## Crate map (dependency direction: app → everything; core → nothing internal)
| Crate | Role |
|---|---|
| `kinora_app` | binary, wiring, Slint UI (`ui/*.slint`), `build.rs` |
| `kinora_core` | pure logic, no UI/IO; heavily unit-tested |
| `kinora_decode` | sniffing, decoding, orientation, colour, downscale |
| `kinora_cache` | byte-budgeted LRU caches, thumbnails |
| `kinora_video` | **only** place for libmpv FFI; output backends A/B/C |
| `kinora_edit` | edit pipeline, encoders, atomic metadata-preserving save |
| `kinora_platform` | OS integration, hardware detection |
| `xtask` | dev tasks (`cargo xtask`) — never shipped |

## Coding rules (PROJECT_BRIEF.md §8)
- `cargo fmt` clean; `clippy --workspace --all-targets -D warnings` clean. Lints live in `[workspace.lints]` — every crate has `[lints] workspace = true`.
- No `unwrap/expect/panic/todo/unimplemented/dbg!/println!/eprintln!`, no slice indexing (`.get()`), no `as` casts (use `try_from`) in non-test code.
- `unsafe` only in `kinora_video` / `kinora_platform`, each block with `// SAFETY:`.
- Libraries: `thiserror` typed errors. App binary: `anyhow`. Logging: `tracing` only.
- Never silence a lint / skip a test to get green. Any `#[allow]` needs a comment with the reason, and must be mentioned to the owner.
- Before adding a dependency: verify current version, maintenance and license on crates.io; pin in `[workspace.dependencies]`; report name, version, license, why, one alternative.
- Never `target-cpu=native` / AVX2 assumptions. No tokio/async.
- Conventional Commits, small, each builds and passes tests. Update `CHANGELOG.md` per phase.
- Ask before: installing software, sudo/admin, deleting files, pushing to GitHub.
- Never claim something works unless it was run. Say when something was verified.

## Never do (§3, §9)
No AI features, cloud, accounts, telemetry, ads, network calls, photo-library database, advanced editing. Never copy code/assets from proprietary products. No static linking of LGPL C libraries (libmpv, libheif, libde265). No "Windows/Photos/Microsoft/Apple" in our name, icon or store listings. Deletes go to Trash only; writes are atomic.
