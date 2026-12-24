# Hostile image corpus (QA, kinora_decode)

Generator and runner: `xtask/scripts/qa-corpus-images.sh` (shell) + `xtask/scripts/qa_corpus_gen.py`
(Python/Pillow/numpy) + the `qa_probe` example of `kinora_decode`. Everything is synthetic; the
output goes to a scratch directory and is **never committed** (the few regression fixtures that
matter are in `test_data/images/qa/`, < 2 KB each). Findings: [`review-decode.md`](review-decode.md).

```
xtask/scripts/qa-corpus-images.sh gen /tmp/corpus             # ~9 min, ~820 files + expect.tsv
xtask/scripts/qa-corpus-images.sh run /tmp/corpus             # decode API, 6 GB / 10 s per file
QA_TAG=-stack xtask/scripts/qa-corpus-images.sh run /tmp/corpus --stack 2097152   # app worker stack
QA_TAG=-lite QA_MEM=1500M xtask/scripts/qa-corpus-images.sh run /tmp/corpus --max-bytes 300000000 --stack 2097152
QA_TAG=-target xtask/scripts/qa-corpus-images.sh run /tmp/corpus --target 800x600 --stack 2097152
QA_APP_SKIP='^(flip|trunc)-' xtask/scripts/qa-corpus-images.sh app /tmp/corpus target/release/kinora
```

Tools used (Ubuntu 24.04): ImageMagick 6.9.12, libjpeg-turbo 2.1.5 (cjpeg/jpegtran), heif-enc
(libheif 1.17.6), avifenc (libavif 1.0.4), cjxl 0.7.0, cwebp/img2webp 1.3, exiftool, gifsicle,
Pillow 13, numpy 2.5. Missing tools only skip files (`skipped.txt`; here 6: lossless/12-bit
JPEG need libjpeg-turbo ≥ 3, img2webp refuses 0 ms, the AVIF grid fixture was too small).

## What each file is judged on
`expect.tsv` lists every file with its expectation: `ok` (must be a picture), `err` (must be an
error), `any` (either), `quad=r,g,b,w` (the four quadrant centres of the *displayed* picture:
orientation and colour), `rgb=R,G,B` (centre colour ±8, colour management), `last=…` (colour
of the last animation frame), `frames=N`, `size=WxH`, `msg~text` (the error mentions it),
`maxms=N`. Every file also fails on: a hang (> 10 s, SIGKILL), an abort/crash/OOM under
`prlimit --as`, or the unhelpful "0 × 0 pixels" message. Caught panics are noted.

Orientation fixtures store the *inverse* transform of a red|green / blue|white picture and tag
it, so every correct decode shows the same picture. Colour fixtures store sRGB (200, 100, 50)
converted into the tagged profile (Display P3, Adobe RGB, BT.2020, ProPhoto, grey γ 1.0/2.2).
SVG external-reference fixtures paint the page red and reference a green canary file/URL: any
green means a file was read.

## Results after the fixes (2026-12-24, commit b3768d5)

| Category | Files | Picture | Clear error | Fail (default / 2 MiB stack / Lite 300 MB / target 800×600) | Slowest (ms) |
|---|---|---|---|---|---|
| 0-byte files (18 extensions) | 18 | 0 | 18 | 0/0/0/0 | 14 |
| 1×1 per format | 17 | 16 | 1 | 1/1/1/2 | 38 |
| AVIF variants | 24 | 20 | 4 | 0/0/0/0 | 17 |
| Animation (GIF/APNG/WebP/AVIF/JXL) | 30 | 26 | 4 | 0/0/0/0 | 95 |
| BMP header sizes, RLE | 11 | 2 | 9 | 0/0/0/0 | 11 |
| Basic file per format | 29 | 28 | 1 | 1/1/1/1 | 33 |
| Bit flips (12 seeds × 23 base files) | 276 | 108 | 168 | 0/0/0/0 | 34 |
| DDS | 7 | 1 | 6 | 0/0/0/0 | 13 |
| Decompression bombs | 13 | 10 | 3 | 0/0/0/0 | 6052 |
| Directory, FIFO, dangling link, symlink loop | 5 | 0 | 5 | 0/0/0/0 | 10 |
| EXIF orientation 0–9, 65535 (JPEG/PNG/WebP/TIFF, + scaled JPEG) | 52 | 52 | 0 | 0/0/0/0 | 33 |
| HDR/EXR | 9 | 1 | 8 | 0/0/0/0 | 22 |
| HEIC variants | 16 | 12 | 4 | 0/0/0/0 | 366 |
| ICC profiles (P3/Adobe/BT.2020/ProPhoto/grey/broken) | 17 | 17 | 0 | 0/0/0/0 | 10 |
| ICO/CUR | 10 | 6 | 4 | 0/0/0/0 | 13 |
| JPEG XL variants | 12 | 10 | 2 | 0/0/0/0 | 1314 |
| JPEG structure (SOF sizes, EOI, MPO) | 8 | 4 | 4 | 0/0/0/0 | 27 |
| JPEG variants (CMYK/YCCK/progressive/arithmetic…), wrong extensions | 27 | 15 | 12 | 0/0/0/0 | 16 |
| Magic bytes only | 14 | 0 | 14 | 0/0/0/0 | 17 |
| Odd sizes (17×9, 1×4000…) | 8 | 8 | 0 | 0/0/0/0 | 18 |
| PNG variants, header sizes | 36 | 23 | 13 | 0/0/0/0 | 330 |
| PNM/PAM/PBM | 14 | 3 | 11 | 0/0/0/0 | 13 |
| QOI | 4 | 0 | 4 | 0/0/0/0 | 10 |
| SVG external references | 13 | 13 | 0 | 0/0/0/0 | 23 |
| SVG hostile (entities, nesting, filters, sizes) | 26 | 15 | 11 | 0/0/1/0 | 6319 |
| TGA | 11 | 5 | 6 | 0/0/0/0 | 12 |
| TIFF variants, header sizes | 21 | 10 | 11 | 1/1/1/1 | 11 |
| Truncations (10/50/90/99 %) | 92 | 15 | 77 | 0/0/0/0 | 18 |
| **Total** | **820** | 420 | 400 | 3/3/4/4 | |

The 3 remaining failures are open items: uncompressed RGBA DDS (`basic-rgba.dds`,
`one-pixel.dds`) and a 2-bit palette TIFF are not decoded by `image` (DEC-22; now a clear
"can't show this … yet" message). In the Lite run, `svg-huge-blur.svg` exceeds 1.5 GB inside
resvg's blur (DEC-17). With `--target 800x600`, `one-pixel.svg` renders at 600×600: vector art
is rendered to fit the screen by design, so that "failure" is the expectation's, not the decoder's.
Slowest files: SVG blur σ=100 000 on 4000² (6.3 s), 19000² 1-bit PNG bomb (6 s, 1.4 GB RGBA),
4096×3072 modular JXL (1.3 s).

## App results (release build, Xvfb, fresh config per file, one start per file)

- **Shared folder** (all 452 non-flip/non-truncation files in one folder, so the filmstrip and
  preloading decode hostile neighbours too; `prlimit --as=12G`, 15 GB RAM, 4 cores → 1.5 GB
  budget): **452 / 452 pass** — the app stayed alive and quit on Ctrl+Q every time.
- **Each file alone, `prlimit --as=4G`** (bombs, huge SVGs, special files, `flip-basic-08.*`),
  before DEC-21: 7 aborts on *allocation failure* ("memory allocation of 2048000000 bytes
  failed") for files whose RGBA fits the 1.5 GB budget but whose decoder peak does not, e.g.
  16-bit 16000² PNG (2 GB native + 1 GB RGBA), 16383² WebP, 15000² TIFF, 10000² GIF. The budget
  (RAM / 3 per decode) assumes that RAM is free, while several decodes (current image, preload,
  filmstrip) run at once. DEC-21 fixes the 16-bit/float part inside kinora_decode; the general
  "budget per decode × concurrent decodes" question is for the cache/app budgets (reported to
  the orchestrator). The AVIF bit-flip file logs a parked rav1d panic and the app keeps running
  (DEC-02). Re-run after DEC-21: see "Verification" in review-decode.md.

## Before the fixes (same corpus, commit 25d44e8)
37 failures in the default run, among them: **2 process aborts** (`svg-deep-nesting.svg` stack
overflow; `flip-basic-08.avif` rav1d panic across `extern "C"` — 34 of 600 random AVIF flips
abort), **1 hang** (`special-fifo.png`), local file read by SVG (`svg-ext-svg.svg`), AVIF
irot/imir ignored (5 files), P3/nclx colour wrong (6 files), grey ICC ignored (2), animated AVIF /
arithmetic JPEG / palette TIFF called "damaged" or "not an image", ICO with RGB PNG entries (4),
SVG size cap broken (2), SVGZ bomb fully inflated, 20000² JPEG refused instead of reduced, three
"0 × 0 pixels" messages.
