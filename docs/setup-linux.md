# Linux Mint / Ubuntu / Debian development setup

For **Linux Mint 22.x** (Ubuntu 24.04 "noble" base). The package names below were checked against packages.ubuntu.com for noble on 2026-10-14. CI installs the same UI set on `ubuntu-24.04`.

Check your Mint version with `cat /etc/linuxmint/info` (or *Menu → System Info*).

## 1. System packages
```bash
sudo apt update
# compiler, tools
sudo apt install build-essential pkg-config git curl cmake
# Slint's winit backend (X11 + Wayland, fonts, keyboard)
sudo apt install libfontconfig1-dev libxkbcommon-dev libxkbcommon-x11-dev \
                 libxcb-shape0-dev libxcb-xfixes0-dev libwayland-dev
# media libraries (needed from Phase 1: video and HEIC)
sudo apt install libmpv-dev libheif-dev nasm   # nasm: build-time assembler for the AVIF decoder (rav1d)
# HEIC needs libheif's HEVC decoder plugin at run time (without it: "a codec is missing")
sudo apt install libheif-plugin-libde265
# optional: tools to regenerate test_data/ and run the headless smoke test
sudo apt install imagemagick libheif-examples libheif-plugin-x265 libjxl-tools ffmpeg xvfb xdotool
# optional: a much faster linker for dev builds
sudo apt install mold
```
Noble ships `libmpv-dev` 0.37 and `libheif-dev` 1.17.

## 2. Rust
```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
# restart the terminal, then:
rustup component add clippy rustfmt rust-src
rustc --version && cargo --version
cargo install --locked cargo-deny
cargo install --locked cargo-about --features cli   # the CLI is behind a feature flag
```
`rust-toolchain.toml` pins the exact version, and rustup fetches it on the first `cargo` command in the repo.

### Optional: faster linking with mold (local machine only, not committed)
Add to `~/.cargo/config.toml`:
```toml
[target.x86_64-unknown-linux-gnu]
linker = "clang"
rustflags = ["-C", "link-arg=-fuse-ld=mold"]
```
(needs `sudo apt install clang`). **Never** add `target-cpu=native`, because release builds must run on old CPUs.

## 3. VS Code
Install VS Code from code.visualstudio.com (the `.deb`), then accept the extension recommendations the repo offers (rust-analyzer, Slint, CodeLLDB, Even Better TOML, Dependi).

## 4. Five-minute check on your Mint PC (Phase 0)
```bash
git clone <repo-url> kinora && cd kinora
cargo xtask check-all                               # should end with "all checks passed"
cargo run -p kinora_app                             # dark window titled "Kinora" (OpenGL)
SLINT_BACKEND=winit-software cargo run -p kinora_app   # same window, CPU renderer
LIBGL_ALWAYS_SOFTWARE=1 cargo run -p kinora_app        # OpenGL via Mesa llvmpipe (no GPU)
```
- [ ] All three windows open, are titled "Kinora", resize smoothly and close cleanly.
- [ ] If you can log into a Wayland session (Cinnamon has an experimental one), repeat `cargo run` there.

## 5. Phase 1 spike checklist on the Mint PC (≈ 30 min, when you have time)
The spike lives on branch `spike/phase1`, in its own workspace under `spike/`:
```bash
git switch spike/phase1 && cd spike
cargo build --release
# S1 renderers (drag each window edge, note which stutter)
for r in femtovg skia skia-opengl software; do SLINT_BACKEND=winit-$r ./target/release/s1-renderers & done
# same under Mesa's software OpenGL ("no GPU") and on 2 cores
LIBGL_ALWAYS_SOFTWARE=1 SLINT_BACKEND=winit-femtovg taskset -c 0,1 ./target/release/s1-renderers
# S2 video in an OpenGL texture (backend A) — needs test videos (copy them from the Windows PC)
SLINT_BACKEND=winit-femtovg ./target/release/s2-video-gl ~/Videos/h264-1080p30.mkv
SLINT_BACKEND=winit-software ./target/release/s4-video-sw ~/Videos/h264-1080p30.mkv
# Lite simulation: 2 cores + 2 GB cap
systemd-run --user --scope -p MemoryMax=2G taskset -c 0,1 ./target/release/s4-video-sw ~/Videos/h264-1080p30.mkv
```
Note your Mint version (`cat /etc/linuxmint/info`), X11 or Wayland (`echo $XDG_SESSION_TYPE`), and the GL renderer (`glxinfo -B`, package `mesa-utils`). Then tell Claude Code what felt smooth. Those numbers decide the Linux defaults in ADR 0002/0004. (`s3-video-wid` is Windows-only.)

## 6. Phase 2 check on the Mint PC (≈ 15 min)
```bash
git switch claude/adoring-wozniak-vhu81u && git pull
cargo build --release -p kinora_app
./target/release/kinora ~/Pictures/some-photo.jpg      # also try Nemo → right-click → Open With → Other → path to the binary
```
Then try the checklist in `docs/manual-tests/phase2.md` in a normal session and again with
`./target/release/kinora --lite --renderer=software` (forced Lite). Send back `~/.local/share/kinora/logs/` (or the
log path printed at start) plus how flicking through a big folder *felt*.
Numbers: `./target/release/kinora --bench-startup photo.jpg` prints `BENCH first pixel ms=…`, and
`RUST_LOG=info,kinora_bench=debug ./target/release/kinora photo.jpg` logs every navigation time.

## 7. Phase 3 check on the Mint PC (≈ 20 min)
Follow `docs/manual-tests/phase3.md` (section "Linux Mint"). The most useful result for me is a short note on backend A (`KINORA_VIDEO_BACKEND=texture`) vs B (`=window`) with one 1080p and one 4K file (smoothness, CPU in `top`), plus the lines `video backend started`, `video decoder` and `video first frame` from `~/.local/share/kinora/logs/`.

