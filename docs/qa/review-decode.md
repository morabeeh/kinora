# QA review — `kinora_decode` (hostile image corpus)

Branch `claude/qa-decode` (from `claude/qa-hardening`), 2026-12-24. Finding prefix **DEC-**.
Method: code review of every file in `crates/kinora_decode`, deliberately doubting earlier
decisions, plus a generated hostile corpus of ~820 files (`xtask/scripts/qa-corpus-images.sh`,
results in [`corpus.md`](corpus.md)) run through the decode API (`qa_probe` example) under
`prlimit --as` + `timeout`, on 8 MiB and 2 MiB (app worker) stacks, with the default and a
Lite-like 300 MB budget, and through the release app under Xvfb.

Severity: **critical** = a file can kill the process; **high** = privacy/security or visibly
wrong picture for common files; **medium** = wrong/unhelpful result for plausible files or
memory blow-up; **low** = rare files, wording.

## Fixed

| ID | Sev. | Where | How found | Repro | Fix |
|---|---|---|---|---|---|
| DEC-01 | critical | `formats.rs` `svg` / `xml_depth` (~l. 534–690) | corpus `svg-deep-nesting.svg` | 100 000 nested `<g>` (1.3 MB): `fatal runtime error: stack overflow, aborting`. Measured on a 2 MiB worker stack (release): ~750 levels of `<g opacity>` already overflow; usvg's own limit is 1024. | Byte pre-scan rejects nesting > 256 (`SVG_MAX_DEPTH`), usvg `max_depth` = 256, nested `data:` SVG images limited to 2 levels × 64. Test `deeply_nested_svg_is_rejected_not_a_stack_overflow` (runs on a 2 MiB thread). Fixed in 4206fea |
| DEC-02 | critical | `formats.rs` `avif` (l. 356), new `guard.rs` | corpus bit flips (`flip-basic-08.avif`), then 600 random flips of one AVIF: **34 aborted the process** | rav1d panics (`decode.rs:4997` unwrap on `None`) inside its `extern "C"` API → "panic in a function that cannot unwind" → abort; `catch_unwind` never runs. rav1d 1.1.0 is the latest release; its Rust API is crate-private. | AVIF decodes on a guarded thread; a panic hook parks a panicking rav1d thread before unwinding (learning note 42). Leak: one thread per bad file, capped at 32 per run, then AVIF is refused. 60 s timeout. Test `tests/guard_abort.rs` (own `main`, see note 42) + fixture. 4206fea |
| DEC-03 | high | `formats.rs` `svg` resolvers (l. 679) | corpus `svg-ext-svg.svg` (canary turned green) + reading usvg's default resolver | `<image href="/abs/x.svg">` (and `file://`, relative paths against the **process cwd**) read local files; usvg's default resolver `fs::read`s any existing path, so `href="/dev/zero"` reads for ever and a FIFO blocks. No network access was possible (usvg has no HTTP). | Only `data:` URLs are resolved (`resolve_string` → `None`). Test `svg_never_reads_external_files` (abs path, `file://`, relative, `/dev/zero`; data: URL still renders). 4206fea |
| DEC-04 | high | `formats.rs` `avif`, new `isobmff.rs` | corpus `avif-irot*.avif`, `avif-imir*.avif` (quadrant check) | avif-decode ignores `irot`/`imir`: rotated/mirrored AVIFs (Android, converters) showed sideways. | Minimal bounds-checked ISO-BMFF reader for the primary item's properties; transforms applied in property order; `ispe` checked against the memory limit *before* decoding. Tests `avif_rotation_and_mirror_are_applied` + `isobmff` unit tests. 4206fea |
| DEC-05 | medium | `formats.rs` `svg` (l. 691) | corpus `svg-huge.svg`, `svg-huge-viewbox.svg` | `width="1e9"` → "too large (1000000 × 1000000)"; viewBox 1e30 → "4294967295 × …": the `.max(1e-3)` scale floor defeated the 8192 px cap. | Scale = min(fit, 8192 / long side), no floor. Test `absurd_svg_sizes_are_capped_not_refused`. 4206fea |
| DEC-06 | medium | `formats.rs` `svg_text` (l. 581) | corpus `bomb-svgz-1gb.svgz` | A 1 MB SVGZ inflated to 1 GB in memory (usvg `decompress_svgz` has no limit) — 2.4 s and 1 GB RSS; OOM on small machines. | Own gzip inflate capped at 128 MB (flate2, already in the tree). Test `svgz_bomb_is_capped`. 4206fea |
| DEC-07 | medium | `formats.rs` `jpeg` / `dct_fitting` (l. 183, 291) | corpus `bomb-jpeg-20000-gray.jpg`; Lite run (300 MB) `flat-jpeg-12000x9000.jpg` | A JPEG a bit over the budget was refused ("too large") although DCT scaling to 1/2–1/8 would fit: the target asked for ~97 % size, which never triggers scaling. Hits full-resolution decodes (zoom 100 %) on Lite machines. | Pick the largest of 1/2, 1/4, 1/8 that fits; "too large" only if even 1/8 does not. Removes an `#[allow(cast…)]`. Test `jpeg_slightly_over_budget_is_reduced`. 4206fea |
| DEC-08 | medium | `color.rs` `gray_to_srgb` (l. 87) | corpus `icc-gray10.{png,jpg}` | Grey ICC profiles were skipped: a linear-gamma grey scan (sRGB 128) showed as 55. | Grey→sRGB via moxcms on grey pixels (skipped for sRGB-like curves or non-grey pixels). Unit test `linear_gray_profile_is_converted`. 4206fea |
| DEC-09 | medium | `formats.rs` `avif` | corpus `avif-animated.avif` | Animated AVIF (avis) said "the file is damaged". | New `DecodeError::UnsupportedFeature` → "Kinora can't show this AVIF file yet: it uses animation." Test `animated_avif_has_a_clear_message`. 4206fea |
| DEC-10 | low | `error.rs` `pixel_size` (l. 146) | corpus `png-claims-2^31.png`, `tiff-strip-count-huge.tiff` | "too large to open on this computer (0 × 0 pixels)" (allocator limit hit before the size was known). | Size omitted when unknown. Test `too_large_without_a_size_has_no_zero_pixels_text`. 4206fea |
| DEC-11 | low | `formats.rs` `ico_png` (l. 28) | corpus `basic.ico`, `ico-size-0-means-256.ico`, `cur-type2.cur` | `image`'s ICO decoder rejects PNG entries that are not RGBA and entries whose directory size (0 = 256) differs from the PNG: such icons were "damaged" (Pillow writes RGB ones; other viewers show them). | Fallback: decode the largest PNG entry directly. Test `ico_with_rgb_png_entry_decodes`. 4206fea |
| DEC-12 | high | `formats.rs` `avif` / `heif` / `jxl`, `color.rs` `cicp_to_srgb` | corpus `*-p3-icc.*`, `*-nclx-p3.*` (sRGB 200,100,50 stored in P3) | AVIF ICC profiles were ignored (avif-decode does not return them); AVIF and HEIF `nclx` colour (Display P3 without ICC) was ignored; lossless JXL with an embedded ICC was shown unconverted (jxl-oxide has no CMS here). All showed 187,106,63 instead of 200,100,50 (washed-out/shifted colours). | Read `colr` (ICC or nclx) from the primary item; nclx → moxcms CICP profile (BT.709/unspecified and PQ/HLG left alone, see DEC-18); JXL with ICC rendered in its own space and converted with the original profile. Corpus checks (`rgb=200,100,50`) + `isobmff` unit test. 4206fea |
| DEC-13 | medium | new `lib.rs` `read_file` (l. 167); `kinora_app` viewer.rs/film.rs (outside set, minimal) | orchestrator report (Windows) + corpus `special-fifo.png` | A missing/unreadable file was "damaged or incomplete (could not read the file: …)"; a **FIFO** with an image name blocked a decode worker for ever (`fs::read` / `File::open` block). | `kinora_decode::read_file` refuses non-regular files before opening; new `DecodeError::Unreadable(ReadProblem)` with plain messages ("no longer exists", "permission", "a folder"). App uses it; thumbnail/EXIF head readers skip non-files. Tests `read_file_refuses_non_files` (incl. a real FIFO), `read_errors_are_not_called_damaged`. 4206fea |
| DEC-14 | low | `formats.rs` `jpeg_error` (l. 273) | corpus `arithmetic.jpg`, `sof9-fake.jpg` | Arithmetic-coded JPEG: "damaged or incomplete". | `UnsupportedFeature` "arithmetic coding" (also hierarchical, 12/16-bit precision). Test `arithmetic_jpeg_has_a_clear_message`. 4206fea |
| DEC-15 | low | `error.rs` `from_image` (l. 125) | corpus `tiff-palette.tiff`, `basic-rgba.dds` | A file sniffed as TIFF/DDS whose variant `image` lacks said "Kinora can't open this type of file". | "Kinora can't show this TIFF file yet: it uses an unsupported variant of the format." Corpus check. 4206fea |
| DEC-21 | high | `formats.rs` `check_peak` (with `with_image_crate`) | release app under Xvfb, `prlimit --as=4G`, each bomb alone in a folder | `check_size` counts the RGBA8 result (4 B/px) but the `image` decoder allocates its native buffer first (8 B/px for 16-bit RGBA, 16 for float, + a 16 B/px float copy in `tone_map`). A 16-bit 16000² PNG (30 KB file) allocated 2 GB + 1 GB under the 1.5 GB budget and the **app aborted** ("memory allocation of 2048000000 bytes failed"). On Windows (no overcommit) this is a crash whenever commit runs out. | Peak (native + conversion + float copy) must stay ≤ 2 × budget, the head room `max_alloc` already gave. 8-bit images that opened still open (≤ 7 B/px). Test `sixteen_bit_peak_memory_is_counted`. 48916c8 |
| DEC-25 | medium | `exif_info.rs` `embedded_thumbnail` | review | The EXIF thumbnail was fully decoded before its "≤ 1024 px" check; the thumbnail path reads the first 256 KB of *every* file. A 1.4 KB JPEG whose thumbnail SOF claims 11000² cost **2.3 s and 363 MB** per thumbnail job. | Header read first. Test `huge_exif_thumbnail_is_not_decoded` (fails before: 2.34 s). f31b208 |
| DEC-16 | low | `formats.rs` `with_image_crate` (l. 143) | review of `animation.rs` | Frames 2..n of an ICC-tagged APNG/WebP were not colour-converted (only the still first frame was): colours jumped when playback started. | Same conversion per frame. Test `animation_frames_get_the_same_colour_conversion` (fails before the fix). b3768d5 |

## Open (not fixed, with reasons)

| ID | Sev. | Where | How found | Repro | Status |
|---|---|---|---|---|---|
| DEC-17 | medium | resvg filters (`formats.rs` `svg`) | corpus `svg-huge-blur.svg` | `feGaussianBlur stdDeviation=100000` with a 20× filter region on a 4000² canvas: 5 s and > 1.5 GB address space (OOM in the Lite run). The work happens inside resvg's filter code. | Open: needs a resvg-side limit or a cost estimate before rendering (e.g. refuse filter regions > N × canvas). Proposal below. |
| DEC-18 | medium | `avif`/`heif`/`jxl` | corpus `avif-pq-bt2020.avif`, `avif-hlg.avif`, `jxl-pq.jxl` | HDR (PQ/HLG) images are shown without tone mapping (8-bit high byte of the signal): flat/washed-out. No crash. | Open: tone mapping is a feature, not a fix (EXR/HDR already have Reinhard). Proposal for the owner. |
| DEC-19 | low | `animation.rs` | review | The first frame of an animation is decoded twice (still path + frame iterator). | Open: perf only (small animations); merging the paths touches the cache/ownership design. |
| DEC-20 | low | `with_image_crate` limits | corpus `png-iccp-bomb.png` | `max_alloc = 2 × max_bytes` lets a 200 MB `iCCP` chunk inflate (0.5 s) before we ignore it. | Open: harmless at current limits; a separate small metadata limit would need the `png` decoder API directly. |
| DEC-21b | medium | `formats.rs` `jxl` / `avif` / `heif` | review | The peak-memory check of DEC-21 covers the `image` crate path only. jxl-oxide renders into f32 planes (~12–16 B/px), avif-decode into 16-bit RGBA for 10/12-bit files (8 B/px) plus YUV planes, libheif into its own planes; all checked at 4 B/px. | Open: needs a per-decoder estimate (jxl-oxide channel count × 4 B, AV1 bit depth from the `av1C` property); proposal. |
| DEC-22 | low | `image` crate gaps | corpus `basic-rgba.dds`, `tiff-palette.tiff` | Uncompressed (and DX10/BC7) DDS and 2-bit palette TIFF are not decoded (now with a clear message, DEC-15). | Open: new decoding code; low demand. |
| DEC-23 | low | resvg build features | review | SVGs with embedded raster images (`data:image/png`) render without them: resvg's `raster-images` feature is off. | Open: enabling it adds decoders already in the tree but costs binary size (~0.5 MB left). Owner decision. |
| DEC-24 | info | `guard.rs` | design | Each AVIF that hits a rav1d panic leaks one parked thread + its buffers (cap 32/run). The parked thread holds std's panic-hook read lock: `set_hook`/`take_hook` must not be called after start-up (the app doesn't). | Accepted trade-off vs. a process abort; a real fix needs rav1d to stop panicking (report upstream) or a decode subprocess. |

## Design disagreements (proposals for the owner)

1. **Isolate fragile decoders in a helper process.** DEC-02 shows that even a "memory-safe"
   Rust decoder can kill the app when it sits behind a C ABI, and a stack overflow (DEC-01)
   is never catchable. The guard thread is a pragmatic patch. A `kinora --decode-helper`
   subprocess (same binary, stdin/stdout pipe, per-file timeout and memory limit) would make
   *every* decoder failure harmless, including libheif/libde265 C crashes. Cost: process
   start (~5–15 ms, amortised with a long-lived helper), pixel copy through a pipe/shared
   memory. No feature lost. Recommend for Phase 8+.
2. **Count real peak memory, not RGBA bytes** (DEC-21): `check_size(w, h, max, bytes_per_px)`.
3. **SVG cost limits** (DEC-17): refuse a render when (filter region area × number of filter
   primitives) exceeds e.g. 16 × canvas area, or render filters at reduced resolution.
4. **HDR tone mapping for AVIF/HEIC/JXL** (DEC-18), reusing the Reinhard curve of `tone_map`.
5. **The JPEG bomb heuristic** (> 10 000 px per byte → "damaged") is sound for baseline
   Huffman (~60 px/byte max for a flat image) and the corpus' flat progressive 108 Mpx JPEG
   passed, but it calls a merely suspicious file "damaged". Keeping it; noting that a reduced
   decode (DEC-07) would now also be safe for such files.

## Could not test

- **12-bit and lossless (SOF3) JPEG**: libjpeg-turbo here is 2.1.5 (needs ≥ 3.0 for
  `-precision 12` / `-lossless`); hand-made SOF markers are covered (`sof0-precision12.jpg`,
  `sof3-fake.jpg`: clear errors).
- **Lossy JXL with an embedded ICC**: libpng (and so cjxl) rejects the moxcms-written test
  profiles ("PCS illuminant is not D50"); lossless JXL with ICC is covered.
- **HEIC depth maps / auxiliary images** (heif-enc 1.17 cannot write them) and HEIC grids
  (heif-enc 1.17 does not tile; a 4096×3072 HEIC passed).
- **AVIF grid**: avifenc needs ≥ 64 px per cell (fixture too small), not regenerated.
- **Windows/macOS**: decode is pure Rust except libheif; corpus run on Linux only.
- **Real Lite hardware**: simulated with a 300 MB budget, 1.5 GB address-space limit and 2 MiB stacks.
- Network access by SVG: usvg has no HTTP client; `http://`/`https://` hrefs are now never
  resolved at all (verified by colour canaries, no listener needed).

## Verification (what was run, 2026-12-24)

- `cargo xtask check-all`: **green** (fmt, clippy `-D warnings`, all workspace tests, cargo deny).
- Corpus via `qa_probe` (release), 820 files, 4 configurations (8 MiB stack / 2 MiB stack /
  Lite 300 MB + 1.5 GB address space / screen target 800×600): 817 / 817 / 816 / 816 pass; the
  remaining failures are DEC-22 (DDS, palette TIFF), DEC-17 (Lite blur) and a by-design SVG
  upscale. Before the fixes: 37 failures incl. 2 process aborts and 1 hang. Table: `corpus.md`.
- Bit flips: 600 random flips of one AVIF: 34 aborts before, 0 after (all errors).
- Release app under Xvfb: 452 non-flip corpus files in one folder (12 GB limit): 452 / 452
  alive and quit. Each bomb alone with a 4 GB address-space limit: 7 aborts on allocation
  failure before DEC-21, **4 after** (bomb-png 19000² 1-bit, 15000² TIFF, 10000² GIF, 16383²
  WebP: 8-bit images whose RGBA fits the 1.5 GB budget, but the app runs several decodes and
  copies at once). That last part is a cache/app budget question outside kinora_decode → DEC-26.
- `headless-smoke.sh` ×8: 7 passed, 1 "kinora did not quit on Ctrl+Q" (the script waits 1 s;
  every screenshot of that run was correct) — looks like a timing flake under llvmpipe, not
  reproduced in 7 more runs. `headless-edit.sh` ×2 and `headless-file-actions.sh` ×1: passed.
- Timing before/after (release, best of 5, machine busy with the corpus, so ±10 %): 4096×3072
  AVIF 143→145 ms, 4096×3072 HEIC 530→515 ms, 4000×3000 JPEG 38→43 / 52→42 ms (noise),
  4096×3072 PNG 186→205 / 214→185 ms (noise), 11 MB SVG with 200 000 rects 854→859 ms.
  Fixed cost of the AVIF guard thread: ~0.3 ms (96×64 AVIF 0.6→0.95 ms).

| ID | Sev. | Where | How found | Repro | Status |
|---|---|---|---|---|---|
| DEC-26 | high | `kinora_core::hardware::Budgets` (`max_full_decode_bytes` = RAM/3 per decode) × concurrent decodes in `kinora_app` (outside this set) | app run, each bomb alone, `prlimit --as=4G` | 16383² lossless WebP (1 MB file, RGBA 1.07 GB < 1.5 GB budget) → app aborts "memory allocation of 1073610756 bytes failed"; same for 10000² GIF, 15000² TIFF, 19000² 1-bit PNG. Rust aborts on a failed allocation; Windows has no overcommit. | Open, reported to the orchestrator: a global in-flight decode byte budget (reserve before decoding, shared by screen/full/preload/filmstrip jobs) would fix it without refusing any file the machine can really hold. |

## Numbers

- Release binary (`target/release/kinora`, Linux, fat LTO): 34 411 296 → **34 483 968 bytes
  (+72.7 KB)**; budget 35 MB = 36 700 160 bytes in MiB terms, or 35 000 000 bytes: ≈ 0.52 MB left.
- New dependency: `flate2` 1.1.10 (MIT OR Apache-2.0), already in the tree via png/usvg — now
  direct, for the bounded SVGZ inflate. Alternative: `miniz_oxide` (also in the tree), with a
  hand-written gzip header parser.
- New `#[allow]`s: `clippy::print_stdout` in `examples/qa_probe.rs` (a CLI dev tool prints its
  result, as `kinora_edit/examples/image_info.rs` does) and the usual test-code allows in
  `tests/hostile.rs` and `tests/guard_abort.rs`. One `#[allow(cast_precision_loss, as_conversions)]`
  was removed with `largest_fitting`.

## Upstream bug report for rav1d (for the owner to file)

The guard thread (DEC-02) is a workaround; the real fix belongs in rav1d. Suggested issue
text for https://github.com/memorysafety/rav1d/issues:

> **Title:** Panic (`Option::unwrap()` on `None`) in `rav1d_submit_frame`'s `on_error` aborts the process on a corrupted AV1 frame
>
> **Version:** rav1d 1.1.0 (crates.io, latest release), default features minus asm as pulled in by
> `avif-decode` 3.0.0; rustc 1.99.0, x86_64 Linux, release build.
>
> **What happens:** decoding a corrupted AVIF still image panics at
> `src/decode.rs:4997:33` — `called Option::unwrap() on a None value`, i.e.
> `f.frame_hdr.as_ref().unwrap()` inside `fn on_error` in `rav1d_submit_frame`. The panic
> happens below `dav1d_send_data` (an `extern "C" fn`), so Rust reports "panic in a function
> that cannot unwind" and **aborts the whole process**. A decoder used by image viewers should
> return an error (e.g. `EINVAL`) for bad input instead.
>
> **Repro:** attached file (333 bytes, SHA-256
> `a86b285f76b060184336b53a584bc7f329b8ac8453efb4b2928ab8634f67d23d`): a valid 64×48 8-bit
> AVIF made by `avifenc` 1.0.4 with **one bit flipped**: byte offset 317 (inside the AV1 frame
> OBU in `mdat`) changed from `0x19` to `0x59`. Decode it with
> `avif_decode::Decoder::from_avif(&bytes)?.to_image()`, or feed the primary item's OBUs to
> `dav1d_send_data`. Random single/multi-bit flips of the same file hit the same location in
> 34 of 600 cases (all flips in bytes 284–328, i.e. frame header/tile data), so it is easy to
> reach with any fuzzer.
>
> **Expected:** `dav1d_send_data`/`dav1d_get_picture` return an error code; no panic. More
> generally, it would help if the C-ABI entry points caught panics (`catch_unwind`) and
> returned an error, so that safe-Rust bugs can never abort the host process.

Fixture: `test_data/images/qa/avif-bitflip-rav1d-panic.avif` (CC0, ours — fine to attach).
When a fixed rav1d is released: update via avif-decode, keep `tests/guard_abort.rs` (it then
still passes, as an error instead of a parked panic), and consider removing `guard.rs`.
