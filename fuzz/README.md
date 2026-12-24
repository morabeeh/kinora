# Fuzzing Kinora

Coverage-guided fuzzing with [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) (libFuzzer
+ AddressSanitizer). For a .NET developer this is SharpFuzz/AFL: the fuzzer calls one
function with mutated bytes millions of times and keeps the inputs that reach new code.
See `docs/learning/27-fuzzing.md`.

This crate is **outside the main workspace**: it has its own `[workspace]`, its own
`Cargo.lock` (seeded from the root lock, so the same dependency versions get fuzzed) and
is in the root `exclude` list. Stable builds, `cargo xtask check-all`, `cargo deny` and
the release binary never see it.

## Set-up (Linux; once)
```bash
rustup toolchain install nightly --profile minimal   # rust-toolchain.toml stays on stable
cargo install cargo-fuzz --locked
sudo apt-get install libheif-dev libheif-plugin-libde265 nasm pkg-config   # as for the app
```

## Running
From the repository root:
```bash
cargo +nightly fuzz list                     # the targets below
fuzz/run.sh 60                               # every target for 60 s (what CI does)
fuzz/run.sh 600 decode exif                  # chosen targets, 10 min each
cargo +nightly fuzz run decode -- -fork=4 -ignore_crashes=1 -max_total_time=3600   # long, keeps going after a crash
cargo +nightly fuzz run decode fuzz/artifacts/decode/crash-…   # replay one input
cargo +nightly fuzz tmin decode fuzz/artifacts/decode/crash-…  # minimise it
```
`fuzz/run.sh` sets `LSAN_OPTIONS` to `fuzz/lsan.supp` (one known upstream leak),
`-timeout=10` (a hang = 10 s on one input) and `-rss_limit_mb=2048`.

Environment switches (read by `fuzz/src/lib.rs`):
- `KINORA_FUZZ_STRICT=1`: abort on **every** panic, including panics in dependencies
  that `kinora_decode` catches. Use it to hunt bugs to report upstream.
- `KINORA_FUZZ_SKIP_AVIF=1`: the decode target skips AVIF (the known rav1d abort below).
  CI sets it.

Panic policy (default): a panic in our crates or in a target's assertion is a crash. A
panic in a dependency unwinds into our `catch_unwind` (the product's contract:
`DecodeError::Panicked`), and its location is printed once.

## Targets
| Target | What it calls |
|---|---|
| `decode` | `kinora_decode::decode` for every sniffed format, 64 MB limit, with/without screen target and animation |
| `sniff` | `kinora_decode::sniff` with several extension hints |
| `exif` | `read_exif_summary`, `read_exif_details`, `embedded_thumbnail` |
| `desktop_entry` | `.desktop` parsing, `Exec` splitting and field-code expansion (`command_for`) |
| `mimeapps` | `mimeapps.list` parsing + `associations` |
| `edit_metadata` | `kinora_edit::Metadata::read` for JPEG/PNG/WebP/TIFF/HEIF, `for_reencoded`; differential orientation check against the `image` crate |
| `edit_jpeg` | JPEG segment parse/rebuild (`kinora_edit::fuzz_api`) |
| `edit_tiff` | EXIF orientation read/write, re-encode preparation, XMP orientation rewrite |
| `edit_png` | XMP insertion into a PNG |
| `lossless_rotate` | decode → `export` with an orientation-only edit → decode again |

## Corpus
`fuzz/corpus/<target>/seed-*` are committed (synthetic, about 84 KiB). `python3 fuzz/make-seeds.py`
(needs Pillow) regenerates them and the hand-made damaged files in `test_data/corrupt/`.
Inputs that libFuzzer adds while running are git-ignored. Every finding becomes a unit test
in the owning crate, with its input in `test_data/corrupt/`.

## Findings (Phase 8, 2026-12-24)
Fixed on our side (regression tests in `crates/kinora_decode/tests/decode.rs`,
`crates/kinora_edit/src/{tiff,jpeg,save_tests}.rs`, `kinora_decode::sniff` tests):
1. **WebP metadata bomb** (`webp-exif-claims-3gb.webp`, `webp-anmf-xmp-claims-3gb.webp`):
   image-webp allocates an EXIF/ICC/XMP chunk's claimed size (3.2–3.5 GB from an
   88–258 byte file) before reading. On Windows that can abort the app. Fixed by
   `kinora_decode::webp_metadata_in_bounds`: such metadata is skipped.
2. **Lossless rotation from the wrong orientation** (`jpeg-orientation-count-256.jpg`):
   our EXIF reader accepted an orientation entry the decoders ignore, so a flip was saved
   as a transpose. Now only a single SHORT counts, and the last EXIF segment wins, as in zune-jpeg.
3. **Orientation differs between zoom levels** (`jpeg-exif-ifd-loop.jpg`): the scaled-JPEG
   path read EXIF with kamadak-exif, the full-size path with `image`. Both now use `image`.

Upstream, not fixable by us (text for the owner to report; not filed):
4. **rav1d 1.1.0 aborts the process on damaged AV1 data** (`test_data/corrupt/upstream/avif-rav1d-abort.avif`).
   > In `rav1d_submit_frame` (src/decode.rs ≈ 5330), when `rav1d_decode_frame` fails with
   > `n_fc == 1`, `on_error` is called after `rav1d_decode_frame_exit` has already cleared
   > `f.frame_hdr`; `on_error` then does `f.frame_hdr.as_ref().unwrap()` (decode.rs:4997) and
   > panics. The panic happens inside the `extern "C"` `dav1d_send_data`, so it cannot
   > unwind and the process aborts ("panic in a function that cannot unwind"). Reproduce:
   > avif-decode 3.0.0 (`max_frame_delay = 1`) on the attached file. Suggested fix:
   > `if f.frame_hdr.as_ref().is_some_and(|h| h.refresh_context != 0)`.

   Opening such a file aborts Kinora (verified in a stable release build). `catch_unwind`
   can't help. Options for the owner: a `[patch]` with the one-line fix, decoding AVIF
   out of process, or routing AVIF through libheif where it has an AV1 plugin.
5. **rav1d leak, 96 bytes per decoded AVIF**: `dav1d_picture_unref` does
   `mem::take(&mut p_rust)`, whose `Default` allocates a fresh `itut_t35` Arc that is
   converted to C and never freed. Suppressed in `fuzz/lsan.supp`.
6. **avif-parse 2.1.0 debug assertions** (lib.rs:784, :921, `left: 0`) fire on damaged
   boxes. Debug builds only; caught by our `catch_unwind` (already noted in
   `tests/decode.rs`).
