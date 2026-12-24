# kinora_edit — basic image editing (Phase 6 library)

Non-UI core of edit mode (brief §5.7). Everything here is pure Rust on the CPU, tested on its
own; the app adds the edit bar, panels and dialogs (UI_SPEC §3.8–3.9).

## The flow the UI implements

```rust
use kinora_edit::*;

// 1. Enter edit mode (worker thread: it decodes at full resolution).
let source = Source::open(path, memory_budget_bytes)?;
let preview_src = proxy(source.image(), canvas_size_px);      // screen-sized copy, once
let mut stack = EditStack::new();

// 2. Every UI action → one Op. Sliders/handles while dragging use apply_dragging + end_drag,
//    so one drag is one undo step.
stack.apply(Op::RotateRight);
stack.apply_dragging(Op::Adjust(Adjustment::Exposure, 35.0));
stack.end_drag();                                               // mouse released
stack.undo(); stack.redo(); stack.reset();                      // Ctrl+Z / Ctrl+Y / Reset

// 3. Live preview: re-render the proxy whenever stack.current() changes.
let frame = render(&preview_src, &stack.current())?;           // RgbaImage for the canvas

// 4. Save a copy / Save (worker thread, with progress and Cancel).
let cancel = CancelToken::new();                                // keep a clone for the Cancel button
let format = source.default_format();                           // JPEG/PNG/WebP
let target = if overwrite { source.path().to_path_buf() } else { source.copy_path(format) };
let method = save(&source, &stack.current(), &target, format,
                  RenderOptions::default(), &cancel, &|p| report_progress(p))?;
stack.mark_saved();                                             // has_unsaved_changes() → false
```

## API summary

| Item | What it is |
|---|---|
| `EditState` | The whole edit as one `Copy` value: `orient`, `straighten` (°), `crop` (normalized), `adjust`. `is_identity()`, `is_orientation_only()`, `with(op)`. |
| `Op` | `RotateRight/Left`, `FlipHorizontal/Vertical`, `Straighten(deg)`, `Crop(CropRect)`, `Adjust(Adjustment, value)`, `ResetAdjustments`, `ResetGeometry`, `ResetAll`. |
| `EditStack` | Snapshot undo/redo (max 500 steps): `apply`, `apply_dragging` + `end_drag`, `undo`, `redo`, `can_undo/can_redo`, `reset`, `mark_saved`, `has_unsaved_changes` (→ "Save / Discard / Cancel"). |
| `Orient` | One of the 8 rotate/mirror combinations; `then`, `inverse`, `from_exif/to_exif`, `size`, `apply`. |
| `CropRect` | Normalized 0–1 rectangle of the straightened frame: `new` (clamps), `FULL`, `nudged` (arrow keys), `with_aspect(ratio, frame_w, frame_h)`. |
| `AspectPreset` | Free, Original, Square, 4:3, 3:2, 16:9, 9:16, 4:5: `ALL`, `label()` (translate it), `ratio(original_size)`. |
| `geometry::frame_size`, `geometry::crop_pixels` | Straightened frame size and crop in pixels for the "W × H" display and for drawing handles. Straighten auto-crops (no empty corners). |
| `Adjustment`, `Adjustments` | Seven sliders, −100…100, 0 = off: `ALL`, `label()`, `get/set/with`, `is_identity`, `prepare()` → `Prepared` (lookup tables; reuse while only the image changes). Exposure ±100 = ±2 EV. |
| `render`, `render_with`, `proxy`, `output_size`, `RenderOptions` | Geometry + adjustments in one pass, split over `threads` scoped workers (Lite: pass 2). Same code for preview and export. `render_with` takes a `CancelToken` and a progress callback (called from worker threads). |
| `Source` | Opened original: `open`/`from_bytes`, `image()`, `metadata()`, `format()`, `is_animated()` (only the first frame is edited), `can_overwrite()` (JPEG/PNG/WebP, not animated), `default_format()`, `copy_path(format)`. |
| `export` / `save` | Encode (`Export { bytes, method }`) / encode + atomic write. `SaveMethod::LosslessJpeg` when a JPEG only got rotations/mirrors (tell the user "saved without quality loss"), else `Reencoded`. `save` to the original path of a HEIC/AVIF/… returns `EditError::CannotOverwrite`. |
| `OutputFormat` | `Jpeg { quality }` (`JPEG` = quality 92), `Png`, `WebP` (lossless only), `for_source`, `extension`, `name`, `matches`. |
| `copy_path` | `photo.jpg` → `photo (edited).jpg`, then `(edited 2)`, … |
| `write_atomic` | Temp file in the same folder → fsync → rename → fsync folder. Original untouched on any error. |
| `Metadata` | Raw EXIF (TIFF) / XMP / ICC blocks: `read(bytes, format)`, `orientation()`, `for_reencoded(w, h)`. |
| `EditError` | `Io`, `Decode`, `Encode`, `TooLarge`, `Cancelled`, `CannotOverwrite`. |

## What a saved file keeps

| | Lossless JPEG rotation | Re-encoded JPEG / PNG / WebP |
|---|---|---|
| Image data | copied byte for byte | rendered at full resolution |
| EXIF | kept; orientation tag set to the new value (added if missing) | kept (maker notes, GPS…); orientation → 1, thumbnail link dropped (stale), `PixelX/YDimension` updated |
| XMP | kept; `tiff:Orientation` updated | kept; `tiff:Orientation` → 1 |
| ICC | kept | kept for RGB profiles; pixels converted back from sRGB into it (wide gamut stays wide gamut). Grey/CMYK profiles are dropped (pixels are RGB). |

Sources: JPEG/PNG/WebP give all three blocks; HEIC/AVIF give EXIF (pixels are already sRGB); TIFF gives ICC + XMP.

## Known limits (state them in the UI where relevant)
- Edits happen in 8-bit sRGB: colours of a wide-gamut photo that lie outside sRGB are clipped by the decoder before editing.
- WebP is saved lossless only (the pure-Rust encoder has no lossy mode), so files are larger than the camera's.
- HEIC/AVIF/JXL/TIFF/animated originals are saved as a copy (JPEG, or PNG if transparent); animations keep only the first frame.
- EXIF larger than one JPEG segment (64 KB) is dropped when writing JPEG (logged). Extended XMP (> 64 KB) is not written to JPEG.
- Memory during export: source RGBA + output RGBA + encoded file (a 24 MP photo: about 96 + ≤ 96 MB + file size). The RGB conversion for JPEG reuses the output buffer.

## Performance (measured 2026-12-24, cloud Linux container, 4 vCPU, release build)
`cargo test -p kinora_edit --release perf -- --ignored --nocapture` (synthetic 24 MP image, all seven sliders at 30):

| Render | 1 thread | 2 threads | 4 threads |
|---|---|---|---|
| Proxy 1366×768, sliders | 20 ms | 10.5 ms | 8 ms |
| Proxy 1366×768, sliders + straighten | 38 ms | 20 ms | 14.5 ms |
| Proxy 1920×1080, sliders | 40 ms | 21 ms | 14 ms |
| Proxy 1920×1080, sliders + straighten | 76 ms | 40 ms | 28 ms |
| 24 MP export render, sliders | 0.56 s | 0.29 s | 0.26 s |
| 24 MP export render, sliders + straighten | 1.05 s | 0.59 s | 0.31 s |

Making the proxy (24 MP → 1920×1080) takes 61 ms, once, when edit mode opens. The Lite target
(proxy ≥ 15 fps on 2 cores) has a wide margin here; it is not yet measured on a real Lite CPU.
60 fps at 1920×1080 on the CPU only works without straighten. With straighten it needs the
GPU preview or a smaller proxy while dragging. JPEG encoding of the export is not included.

## Tests
`cargo test -p kinora_edit`: unit and property tests per module, plus `src/save_tests.rs`
(round trips, metadata preservation, lossless rotation for every combination of
rotate/flip, HEIC/AVIF copy-only, and interrupted/cancelled/failed saves leaving the original
untouched with no temp files left behind).
