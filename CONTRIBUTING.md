# Contributing to Kinora

Thanks for helping. Kinora is a small, focused photo and video viewer; the rules below keep it fast, private and maintainable.

## What fits (and what never will)

Kinora is a **viewer** with a few basic file actions and simple edits. These are **non-goals**, and pull requests or feature requests for them will be closed:

- AI features of any kind (auto-tagging, face recognition, "enhance", generative fill…)
- cloud sync, accounts, sharing services, online search
- telemetry, analytics, crash uploads, update checks, ads — **Kinora makes no network calls**
- a photo-library database or catalogue (Kinora shows the folder you open)
- advanced editing (layers, brushes, masks, RAW development)

Bug fixes, performance work (especially for old PCs — see "Lite mode" in the [user guide](docs/user-guide.md)), accessibility, translations, packaging and format support are very welcome. For anything bigger than a small fix, please open an issue first so we can agree on the approach.

## Set up

- Linux Mint / Ubuntu / Debian: [docs/setup-linux.md](docs/setup-linux.md)
- Windows: [docs/setup-windows.md](docs/setup-windows.md)
- macOS (builds, full support from v1.1): Homebrew `mpv libheif nasm`, then the usual `cargo` commands.

The toolchain is pinned in `rust-toolchain.toml`; `rustup` installs it on the first build.

```bash
cargo run -p kinora_app                  # run (binary name: kinora)
cargo xtask check-all                    # fmt --check + clippy -D warnings + tests + cargo deny
cargo test -p kinora_core                # one crate
cargo xtask licenses                     # regenerate THIRD_PARTY_NOTICES.md (needs cargo-about)
```

**`cargo xtask check-all` must pass before you open a pull request**; CI runs the same checks on Linux, Windows and macOS.

## Crate map

Dependency direction: `kinora_app` → everything; `kinora_core` → nothing internal.

| Crate | Role |
|---|---|
| `kinora_app` | the binary: wiring, Slint UI (`ui/*.slint`), `build.rs` |
| `kinora_core` | pure logic, no UI or I/O; heavily unit-tested |
| `kinora_decode` | sniffing, decoding, orientation, colour, downscaling |
| `kinora_cache` | byte-budgeted LRU caches, thumbnails, worker pool |
| `kinora_video` | the **only** place for libmpv FFI; video output backends A/B/C |
| `kinora_edit` | edit pipeline, encoders, atomic metadata-preserving save |
| `kinora_platform` | OS integration, hardware detection |
| `xtask` | developer tasks (`cargo xtask …`), never shipped |

More in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and the decision records in [docs/adr/](docs/adr/).

## Coding rules (short form)

- `cargo fmt` clean; `cargo clippy --workspace --all-targets -- -D warnings` clean. Lints live in `[workspace.lints]`; every crate has `[lints] workspace = true`.
- In non-test code: no `unwrap`/`expect`/`panic!`/`todo!`/`unimplemented!`/`dbg!`/`println!`/`eprintln!`, no slice indexing (use `.get()`), no `as` casts (use `try_from`).
- `unsafe` only in `kinora_video` and `kinora_platform`, and every block has a `// SAFETY:` comment.
- Libraries use `thiserror` for typed errors; the app binary uses `anyhow`. Logging only through `tracing`.
- Never silence a lint or skip a test to get green. Every `#[allow]` needs a comment with the reason, and must be pointed out in the pull request.
- No `tokio`/async, no `target-cpu=native` or AVX2 assumptions (Kinora must run on old CPUs).
- Every file is hostile: check sizes before allocating, never panic on bad input. Deletes go to the Trash only; writes are atomic (temp file + rename).
- LGPL C libraries (libmpv, libheif, libde265) are linked **dynamically**, never statically.
- User-visible strings: `@tr("…")` in `.slint`, `chrome::tr("…")` in Rust. New shortcuts go into `chrome::SHORTCUTS` (one table for the overlay and the docs); new settings into `SETTING_ROWS` plus `kinora_core::settings_ui` (a test checks both lists match).

### New dependencies

Before adding a crate, check its current version, maintenance and licence on crates.io, pin it in `[workspace.dependencies]`, and say in the pull request: name, version, licence, why it is needed, and one alternative you considered. `cargo deny` (part of `check-all`) rejects licences that aren't allowed in `deny.toml`.

## Commits and pull requests

- [Conventional Commits](https://www.conventionalcommits.org/): `feat: …`, `fix: …`, `docs: …`, `perf: …`, `refactor: …`, `test: …`, `ci: …`, `build: …`, `chore: …`.
- Small commits; each one builds and passes the tests.
- User-visible changes get a line in `CHANGELOG.md`.
- Only claim what you ran: say in the pull request which OS you tested on and how.

## Scripted UI tests (Linux, Xvfb)

The `xtask/scripts/` folder drives the real app under a virtual X server with `xdotool` and screenshots each step. Use a **release build** (debug builds of the software renderer are too slow for the timings in the scripts). They need `xvfb xdotool imagemagick` (and `python3-pil` for the edit test).

```bash
cargo build --release -p kinora_app
bash xtask/scripts/headless-smoke.sh target/release/kinora test_data/images out/smoke --renderer=software
KINORA_VIDEO_BACKEND=software bash xtask/scripts/headless-video-smoke.sh target/release/kinora test_data out/video --renderer=software
cargo build --release -p kinora_platform --example clipboard_read
bash xtask/scripts/headless-file-actions.sh target/release/kinora test_data/images out/file-actions target/release/examples/clipboard_read
cargo build --release -p kinora_edit --example image_info
bash xtask/scripts/headless-edit.sh target/release/kinora test_data/images out/edit target/release/examples/image_info
bash xtask/scripts/headless-ui-shots.sh target/release/kinora <media folder> out/shots --renderer=hardware   # every screen
```

All of them except `headless-ui-shots.sh` run in CI. Look at the screenshots yourself when you change the UI. Test media must be our own (see `test_data/SOURCES.md`); never commit third-party photos or videos. `docs/screenshots/README.md` explains how the README screenshots are made.

Manual checklists for real hardware are in [docs/manual-tests/](docs/manual-tests/).

## Licence of contributions

Kinora is licensed under the [GNU General Public License v3.0 or later](LICENSE). By submitting a contribution you agree that it is licensed under the same licence (**inbound = outbound**). There is no Contributor Licence Agreement to sign.

*(Proposed policy: "no CLA, inbound = outbound" is awaiting the project owner's confirmation.)*

Only submit code, text, icons and media you wrote yourself or that come under a GPL-3.0-compatible licence, and say where third-party material comes from. Never copy code or assets from proprietary products.
