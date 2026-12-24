//! Renders an [`EditState`] onto pixels: geometry (one resampling pass straight from the
//! source, no intermediate copies) then adjustments, split over worker threads.
//!
//! The same function serves the live preview (on a screen-sized proxy, see [`proxy`]) and
//! the full-quality export, so what the user sees is what gets saved.

use std::sync::atomic::{AtomicUsize, Ordering};

use kinora_core::geometry::to_px;
use kinora_decode::RgbaImage;
use kinora_decode::viewport::Scaler;

use crate::cancel::CancelToken;
use crate::error::EditError;
use crate::geometry::{Mapping, mapping};
use crate::stack::EditState;

/// Rows processed between cancel checks / progress reports.
const ROWS_PER_STEP: usize = 32;

/// Below this many output pixels a single thread is faster than spawning more.
const PARALLEL_THRESHOLD: u64 = 65_536;

/// How to render.
#[derive(Debug, Clone, Copy)]
pub struct RenderOptions {
    /// Worker threads (1 = render on the calling thread). Lite mode passes 2.
    pub threads: usize,
    /// Largest output buffer allowed, in bytes.
    pub max_bytes: u64,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            threads: std::thread::available_parallelism()
                .map_or(1, std::num::NonZero::get)
                .min(8),
            max_bytes: kinora_decode::DEFAULT_MAX_BYTES,
        }
    }
}

/// Output size of `state` applied to a `size` source.
#[must_use]
pub fn output_size(size: (u32, u32), state: &EditState) -> (u32, u32) {
    mapping(size, state.orient, state.straighten, state.crop).out
}

/// Scales `source` down to fit inside `max` (e.g. the canvas size in physical pixels) for
/// the live preview. Returns a copy when it already fits.
#[must_use]
pub fn proxy(source: &RgbaImage, max: (u32, u32)) -> RgbaImage {
    Scaler::new()
        .fit(source, (max.0.max(1), max.1.max(1)))
        .unwrap_or_else(|err| {
            tracing::warn!(%err, "proxy scaling failed; previewing at full size");
            source.clone()
        })
}

/// Renders with default options and no progress reporting (the live preview).
///
/// # Errors
/// [`EditError::TooLarge`] when the output exceeds the memory budget.
pub fn render(source: &RgbaImage, state: &EditState) -> Result<RgbaImage, EditError> {
    render_with(
        source,
        state,
        RenderOptions::default(),
        &CancelToken::new(),
        &|_| {},
    )
}

/// Renders `state` onto `source`. `progress` gets 0–1 (from any worker thread);
/// `cancel` is checked every few rows.
///
/// # Errors
/// [`EditError::Cancelled`] or [`EditError::TooLarge`].
pub fn render_with(
    source: &RgbaImage,
    state: &EditState,
    options: RenderOptions,
    cancel: &CancelToken,
    progress: &(dyn Fn(f32) + Sync),
) -> Result<RgbaImage, EditError> {
    let map = mapping(
        (source.width, source.height),
        state.orient,
        state.straighten,
        state.crop,
    );
    let (width, height) = map.out;
    kinora_decode::check_size(width, height, options.max_bytes)
        .map_err(|_| EditError::TooLarge { width, height })?;
    let row_bytes = usize::try_from(width).unwrap_or(0) * 4;
    let rows = usize::try_from(height).unwrap_or(0);
    let mut pixels = vec![0u8; row_bytes * rows];
    let adjust = state.adjust.prepare();
    let done = AtomicUsize::new(0);
    let report = |n: usize| {
        let finished = done.fetch_add(n, Ordering::Relaxed) + n;
        progress(ratio(finished, rows));
    };
    let pixel_count = u64::from(width) * u64::from(height);
    let threads = if pixel_count < PARALLEL_THRESHOLD {
        1
    } else {
        options.threads.clamp(1, 64)
    };
    let band_rows = rows.div_ceil(threads).max(1);

    let render_band = |first_row: usize, band: &mut [u8]| {
        for (step, chunk) in band.chunks_mut(row_bytes * ROWS_PER_STEP).enumerate() {
            if cancel.is_cancelled() {
                return;
            }
            let chunk_first = first_row + step * ROWS_PER_STEP;
            for (offset, row) in chunk.chunks_exact_mut(row_bytes.max(1)).enumerate() {
                sample_row(source, &map, chunk_first + offset, row);
            }
            adjust.apply(chunk);
            report(chunk.len() / row_bytes.max(1));
        }
    };

    if threads == 1 {
        render_band(0, &mut pixels);
    } else {
        std::thread::scope(|scope| {
            for (index, band) in pixels.chunks_mut(row_bytes * band_rows).enumerate() {
                let render_band = &render_band;
                scope.spawn(move || render_band(index * band_rows, band));
            }
        });
    }
    if cancel.is_cancelled() {
        return Err(EditError::Cancelled);
    }
    RgbaImage::new(width, height, pixels).ok_or(EditError::TooLarge { width, height })
}

fn ratio(part: usize, whole: usize) -> f32 {
    let p = u32::try_from(part).unwrap_or(u32::MAX);
    let w = u32::try_from(whole.max(1)).unwrap_or(u32::MAX);
    kinora_core::video::fraction(Some(f64::from(p)), Some(f64::from(w)))
}

/// Fills one output row.
fn sample_row(source: &RgbaImage, map: &Mapping, row: usize, out: &mut [u8]) {
    let j = f64::from(u32::try_from(row).unwrap_or(u32::MAX));
    let base_x = map.origin.0 + j * map.dy.0;
    let base_y = map.origin.1 + j * map.dy.1;
    let (sw, sh) = (source.width.max(1), source.height.max(1));
    for (column, px) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let i = f64::from(u32::try_from(column).unwrap_or(u32::MAX));
        let sx = base_x + i * map.dx.0;
        let sy = base_y + i * map.dx.1;
        *px = if map.exact {
            // Pixel centres map onto pixel centres: pick that pixel.
            fetch(source, index(sx.floor(), sw), index(sy.floor(), sh))
        } else {
            bilinear(source, sx - 0.5, sy - 0.5)
        };
    }
}

fn index(v: f64, size: u32) -> u32 {
    to_px(v.max(0.0)).min(size - 1)
}

fn fetch(source: &RgbaImage, x: u32, y: u32) -> [u8; 4] {
    let at = usize::try_from(u64::from(y) * u64::from(source.width) + u64::from(x))
        .unwrap_or(usize::MAX)
        .saturating_mul(4);
    source
        .pixels
        .get(at..at.saturating_add(4))
        .and_then(|s| <[u8; 4]>::try_from(s).ok())
        .unwrap_or([0; 4])
}

/// Bilinear sample at continuous (x, y) where integer coordinates are pixel centres.
/// Colours are weighted by alpha (premultiplied), so transparent pixels don't bleed
/// their (meaningless) colour into the edges.
fn bilinear(source: &RgbaImage, x: f64, y: f64) -> [u8; 4] {
    let (sw, sh) = (source.width.max(1), source.height.max(1));
    let (fx, fy) = (x.floor(), y.floor());
    let (tx, ty) = (x - fx, y - fy);
    let x0 = index(fx, sw);
    let y0 = index(fy, sh);
    let x1 = index(fx + 1.0, sw);
    let y1 = index(fy + 1.0, sh);
    let mut acc = [0.0f64; 4];
    for (px, w) in [
        (fetch(source, x0, y0), (1.0 - tx) * (1.0 - ty)),
        (fetch(source, x1, y0), tx * (1.0 - ty)),
        (fetch(source, x0, y1), (1.0 - tx) * ty),
        (fetch(source, x1, y1), tx * ty),
    ] {
        let [red, green, blue, alpha] = px.map(f64::from);
        let weight = w * alpha;
        acc[0] += red * weight;
        acc[1] += green * weight;
        acc[2] += blue * weight;
        acc[3] += weight;
    }
    let [red, green, blue, alpha] = acc;
    if alpha <= 0.0 {
        return [0; 4];
    }
    let to_u8 = |v: f64| u8::try_from(to_px(v.clamp(0.0, 255.0))).unwrap_or(u8::MAX);
    [
        to_u8(red / alpha),
        to_u8(green / alpha),
        to_u8(blue / alpha),
        to_u8(alpha),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adjust::Adjustment;
    use crate::geometry::CropRect;
    use crate::orient::Orient;
    use crate::stack::Op;
    use proptest::prelude::*;

    fn gradient(w: u32, h: u32) -> RgbaImage {
        let mut pixels = Vec::new();
        for y in 0..h {
            for x in 0..w {
                pixels.extend_from_slice(&[
                    u8::try_from(x % 256).unwrap(),
                    u8::try_from(y % 256).unwrap(),
                    u8::try_from((x * 7 + y * 3) % 256).unwrap(),
                    255,
                ]);
            }
        }
        RgbaImage::new(w, h, pixels).unwrap()
    }

    #[test]
    fn identity_renders_the_source() {
        let src = gradient(37, 23);
        let out = render(&src, &EditState::default()).unwrap();
        assert_eq!(out, src);
    }

    #[test]
    fn orientation_matches_exact_pixel_transform() {
        let src = gradient(300, 280); // ≥ 65 536 px: exercises the threaded path too
        for q in 0..4 {
            for mirrored in [false, true] {
                let orient = Orient::new(q, mirrored);
                let state = EditState {
                    orient,
                    ..EditState::default()
                };
                let out = render(&src, &state).unwrap();
                assert_eq!(out, orient.apply(src.clone()), "{orient:?}");
            }
        }
    }

    #[test]
    fn crop_copies_the_right_pixels() {
        let src = gradient(100, 50);
        let state = EditState::default().with(Op::Crop(CropRect::new(0.1, 0.2, 0.5, 0.4)));
        let out = render(&src, &state).unwrap();
        assert_eq!((out.width, out.height), (50, 20));
        assert_eq!(&out.pixels[..4], &fetch(&src, 10, 10));
        assert_eq!(output_size((100, 50), &state), (50, 20));
    }

    #[test]
    fn straighten_keeps_aspect_and_has_no_transparent_corners() {
        let src = gradient(400, 300);
        let state = EditState::default().with(Op::Straighten(12.0));
        let out = render(&src, &state).unwrap();
        assert!(out.width < 400 && out.height < 300);
        let ratio = f64::from(out.width) / f64::from(out.height);
        assert!((ratio - 4.0 / 3.0).abs() < 0.02, "{ratio}");
        assert!(!out.has_alpha());
    }

    #[test]
    fn proxy_and_full_render_agree() {
        let src = gradient(800, 600);
        let state = EditState::default()
            .with(Op::RotateRight)
            .with(Op::Crop(CropRect::new(0.25, 0.25, 0.5, 0.5)))
            .with(Op::Adjust(Adjustment::Exposure, 30.0));
        let small = proxy(&src, (200, 200));
        assert_eq!((small.width, small.height), (200, 150));
        let full = render(&src, &state).unwrap();
        let preview = render(&small, &state).unwrap();
        // Same shape at a quarter of the size.
        assert_eq!((full.width, full.height), (300, 400));
        // Rounding to whole pixels may differ by one.
        assert!(preview.width.abs_diff(75) <= 1 && preview.height.abs_diff(100) <= 1);
    }

    #[test]
    fn cancel_stops_the_render() {
        let src = gradient(64, 64);
        let token = CancelToken::new();
        token.cancel();
        let result = render_with(
            &src,
            &EditState::default(),
            RenderOptions::default(),
            &token,
            &|_| {},
        );
        assert!(matches!(result, Err(EditError::Cancelled)));
    }

    #[test]
    fn progress_reaches_one_and_too_large_is_refused() {
        let src = gradient(500, 300);
        let last = std::sync::Mutex::new(0.0f32);
        let out = render_with(
            &src,
            &EditState::default(),
            RenderOptions {
                threads: 3,
                ..RenderOptions::default()
            },
            &CancelToken::new(),
            &|p| {
                let mut l = last.lock().unwrap();
                *l = l.max(p);
            },
        );
        assert!(out.is_ok());
        assert!((*last.lock().unwrap() - 1.0).abs() < 1e-6);
        let tiny = RenderOptions {
            max_bytes: 1000,
            ..RenderOptions::default()
        };
        let refused = render_with(
            &src,
            &EditState::default(),
            tiny,
            &CancelToken::new(),
            &|_| {},
        );
        assert!(matches!(refused, Err(EditError::TooLarge { .. })));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(8))]
        /// Threads never change the result (sizes above the single-thread threshold).
        #[test]
        fn thread_count_does_not_change_pixels(
            w in 256u32..400, h in 256u32..300, deg in -45.0f64..45.0, threads in 1usize..6
        ) {
            let src = gradient(w, h);
            let state = EditState::default().with(Op::Straighten(deg));
            let one = render_with(&src, &state, RenderOptions { threads: 1, ..RenderOptions::default() }, &CancelToken::new(), &|_| {}).unwrap();
            let many = render_with(&src, &state, RenderOptions { threads, ..RenderOptions::default() }, &CancelToken::new(), &|_| {}).unwrap();
            prop_assert_eq!(one, many);
        }
    }
}

/// Timings for `docs/perf.md` (run with `--release -- --ignored --nocapture perf`).
#[cfg(test)]
mod perf {
    use super::*;
    use crate::adjust::Adjustment;
    use crate::stack::Op;
    use std::time::Instant;

    fn photo(w: u32, h: u32) -> RgbaImage {
        let mut pixels = Vec::with_capacity(usize::try_from(w * h * 4).unwrap());
        for y in 0..h {
            for x in 0..w {
                let v = u8::try_from((x ^ y) % 256).unwrap();
                pixels.extend_from_slice(&[v, v.wrapping_add(40), v.wrapping_mul(3), 255]);
            }
        }
        RgbaImage::new(w, h, pixels).unwrap()
    }

    #[test]
    #[ignore = "timing only"]
    fn perf_render() {
        let full = photo(6000, 4000); // 24 MP
        let all_sliders = Adjustment::ALL
            .iter()
            .fold(EditState::default(), |s, a| s.with(Op::Adjust(*a, 30.0)));
        let straightened = all_sliders.with(Op::Straighten(7.0));
        for threads in [1, 2, 4] {
            let options = RenderOptions {
                threads,
                ..RenderOptions::default()
            };
            for (name, state) in [
                ("sliders", all_sliders),
                ("sliders+straighten", straightened),
            ] {
                for (label, size) in [
                    ("proxy 1366x768", (1366, 768)),
                    ("proxy 1920x1080", (1920, 1080)),
                ] {
                    let small = proxy(&full, size);
                    let t = Instant::now();
                    let runs = 10;
                    for _ in 0..runs {
                        render_with(&small, &state, options, &CancelToken::new(), &|_| {}).unwrap();
                    }
                    let ms = t.elapsed().as_secs_f64() * 1000.0 / f64::from(runs);
                    println!("{threads} threads, {label}, {name}: {ms:.1} ms/frame");
                }
                let t = Instant::now();
                render_with(&full, &state, options, &CancelToken::new(), &|_| {}).unwrap();
                println!(
                    "{threads} threads, 24 MP export render, {name}: {:.0} ms",
                    t.elapsed().as_secs_f64() * 1000.0
                );
            }
        }
        let t = Instant::now();
        let _ = proxy(&full, (1920, 1080));
        println!(
            "proxy 24 MP -> 1920x1080: {:.0} ms",
            t.elapsed().as_secs_f64() * 1000.0
        );
    }
}
