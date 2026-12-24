//! Zoom and pan math for the image canvas (brief §5.4).
//!
//! Everything is in **physical pixels** (real screen pixels, not Slint's logical pixels),
//! so "100 %" means one image pixel per screen pixel on `HiDPI` screens too.
//! The output of [`plan`] tells the CPU viewport renderer which rectangle of the decoded
//! image to scale to which on-screen size.

/// Smallest zoom factor of the zoom steps, keys and slider. Fit (and zooming out as far as
/// Fit) may go lower, so an extreme panorama still fits the window (CORE-06).
pub const MIN_ZOOM: f64 = 0.01;
/// Largest zoom factor (6400 %).
pub const MAX_ZOOM: f64 = 64.0;

/// `f64` → pixel count. Rust has no `TryFrom<f64>` for integers, so this is the one
/// audited place that uses `as` for float→int: the value is rounded and clamped into
/// `[0, u32::MAX]` first, and Rust defines float→int `as` as saturating (NaN → 0).
#[allow(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "float→int needs `as`; input is rounded and clamped, so the cast is exact"
)]
#[must_use]
pub fn to_px(value: f64) -> u32 {
    value.round().clamp(0.0, f64::from(u32::MAX)) as u32
}

/// Narrows a value for a Slint `float` property (UI positions, slider values, degrees).
/// Out-of-range values saturate; NaN becomes 0.
#[must_use]
pub fn to_ui(value: f64) -> f32 {
    // f64 → f32 has no `From`/`TryFrom`; `as` saturates, which is what the UI wants.
    #[allow(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        reason = "UI values need f32 precision only; `as` saturates out-of-range values"
    )]
    let narrow = if value.is_nan() { 0.0 } else { value as f32 };
    narrow
}

/// A size in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Size {
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
}

impl Size {
    /// Creates a size.
    #[must_use]
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    fn w(self) -> f64 {
        f64::from(self.width.max(1))
    }

    fn h(self) -> f64 {
        f64::from(self.height.max(1))
    }
}

/// How the image is shown.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum View {
    /// Fit inside the window (the default for every newly opened image).
    #[default]
    Fit,
    /// Explicit zoom, with the image point (image pixels) shown at the window centre.
    Zoom {
        /// 1.0 = 100 %.
        zoom: f64,
        /// Image point at the centre of the window.
        center: (f64, f64),
    },
}

/// Settings that affect the geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FitOptions {
    /// Enlarge small images to fill the window (default off).
    pub enlarge_small: bool,
}

/// Zoom factor used by "Fit".
#[must_use]
pub fn fit_zoom(image: Size, window: Size, options: FitOptions) -> f64 {
    let zoom = (window.w() / image.w()).min(window.h() / image.h());
    let zoom = if options.enlarge_small {
        zoom
    } else {
        zoom.min(1.0)
    };
    // Both sizes are at least 1×1, so the ratio is positive and finite; no lower clamp:
    // Fit must show the whole image even when it is more than 100× the window.
    zoom.min(MAX_ZOOM)
}

/// The smallest zoom allowed for this image: 1 %, or the fit zoom when that is smaller.
fn min_zoom(image: Size, window: Size, options: FitOptions) -> f64 {
    fit_zoom(image, window, options).min(MIN_ZOOM)
}

/// `value`, or `fallback` when `value` is NaN.
fn or_if_nan(value: f64, fallback: f64) -> f64 {
    if value.is_nan() { fallback } else { value }
}

/// A window point, with NaN/infinite coordinates replaced by the window centre.
fn sane_point(point: (f64, f64), window: Size) -> (f64, f64) {
    let axis = |v: f64, size: f64| if v.is_finite() { v } else { size / 2.0 };
    (axis(point.0, window.w()), axis(point.1, window.h()))
}

/// One frame of the viewport: which part of the image goes where on screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plan {
    /// Effective zoom (1.0 = 100 %).
    pub zoom: f64,
    /// Output size in physical pixels.
    pub out: Size,
    /// Top-left of the output inside the window (it is centred when smaller).
    pub offset: (u32, u32),
    /// Source crop rectangle in image pixels: left, top, width, height.
    pub crop: (f64, f64, f64, f64),
    /// `true` when the view is "Fit".
    pub is_fit: bool,
}

/// Computes the viewport plan. The centre is clamped so the image never leaves the window.
#[must_use]
pub fn plan(image: Size, window: Size, view: View, options: FitOptions) -> Plan {
    let (zoom, center, is_fit) = match view {
        View::Fit => (
            fit_zoom(image, window, options),
            (image.w() / 2.0, image.h() / 2.0),
            true,
        ),
        View::Zoom { zoom, center } => {
            // NaN survives `clamp` and would poison the crop and every later pan/zoom
            // (CORE-04): fall back to the fit zoom / the image centre instead.
            let zoom = if zoom.is_nan() {
                fit_zoom(image, window, options)
            } else {
                zoom.clamp(min_zoom(image, window, options), MAX_ZOOM)
            };
            let center = (
                or_if_nan(center.0, image.w() / 2.0),
                or_if_nan(center.1, image.h() / 2.0),
            );
            (zoom, center, false)
        }
    };
    let out_w = to_px((image.w() * zoom).min(window.w())).max(1);
    let out_h = to_px((image.h() * zoom).min(window.h())).max(1);
    let crop_w = (f64::from(out_w) / zoom).min(image.w());
    let crop_h = (f64::from(out_h) / zoom).min(image.h());
    let left = (center.0 - crop_w / 2.0).clamp(0.0, image.w() - crop_w);
    let top = (center.1 - crop_h / 2.0).clamp(0.0, image.h() - crop_h);
    Plan {
        zoom,
        out: Size::new(out_w, out_h),
        offset: (
            window.width.saturating_sub(out_w) / 2,
            window.height.saturating_sub(out_h) / 2,
        ),
        crop: (left, top, crop_w, crop_h),
        is_fit,
    }
}

impl Plan {
    /// The image point under a window point (physical pixels).
    #[must_use]
    pub fn image_point(&self, window_point: (f64, f64)) -> (f64, f64) {
        (
            self.crop.0 + (window_point.0 - f64::from(self.offset.0)) / self.zoom,
            self.crop.1 + (window_point.1 - f64::from(self.offset.1)) / self.zoom,
        )
    }

    /// The image point at the centre of the visible crop.
    #[must_use]
    pub fn center(&self) -> (f64, f64) {
        (
            self.crop.0 + self.crop.2 / 2.0,
            self.crop.1 + self.crop.3 / 2.0,
        )
    }
}

/// Zooms to `new_zoom` keeping the image point under `anchor` (window, physical px) still.
#[must_use]
pub fn zoom_at(
    image: Size,
    window: Size,
    view: View,
    options: FitOptions,
    new_zoom: f64,
    anchor: (f64, f64),
) -> View {
    let before = plan(image, window, view, options);
    let zoom = if new_zoom.is_nan() {
        before.zoom
    } else {
        new_zoom.clamp(min_zoom(image, window, options), MAX_ZOOM)
    };
    let anchor = sane_point(anchor, window);
    let under = before.image_point(anchor);
    let mid = (window.w() / 2.0, window.h() / 2.0);
    let center = (
        under.0 - (anchor.0 - mid.0) / zoom,
        under.1 - (anchor.1 - mid.1) / zoom,
    );
    // Re-clamp the centre the same way `plan` would, so state never drifts out of bounds.
    let clamped = plan(image, window, View::Zoom { zoom, center }, options);
    View::Zoom {
        zoom,
        center: clamped.center(),
    }
}

/// Zoom levels for `+`/`-`, the wheel and the slider.
const STEPS: &[f64] = &[
    0.01, 0.02, 0.03, 0.05, 0.0625, 0.08, 0.1, 0.125, 0.15, 0.2, 0.25, 0.33, 0.5, 0.67, 0.75, 1.0,
    1.25, 1.5, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0, 12.0, 16.0, 24.0, 32.0, 48.0, 64.0,
];

/// Next zoom step in (`steps > 0`) or out (`steps < 0`) from `zoom`.
#[must_use]
pub fn step_zoom(zoom: f64, steps: i32) -> f64 {
    let mut z = if zoom.is_nan() { 1.0 } else { zoom };
    // More steps than there are levels always ends at an end of the table, so don't loop
    // two billion times for a huge (e.g. accumulated wheel) step count (CORE-05).
    let count = steps
        .unsigned_abs()
        .min(u32::try_from(STEPS.len()).unwrap_or(u32::MAX));
    for _ in 0..count {
        z = if steps > 0 {
            STEPS
                .iter()
                .copied()
                .find(|s| *s > z * 1.001)
                .unwrap_or(MAX_ZOOM)
        } else {
            STEPS
                .iter()
                .rev()
                .copied()
                .find(|s| *s < z * 0.999)
                .unwrap_or_else(|| z.min(MIN_ZOOM))
        };
    }
    z
}

/// Pans by a window-space delta (physical px; positive = content moves right/down).
#[must_use]
pub fn pan(image: Size, window: Size, view: View, options: FitOptions, delta: (f64, f64)) -> View {
    let p = plan(image, window, view, options);
    let c = p.center();
    let finite = |d: f64| if d.is_nan() { 0.0 } else { d };
    let center = (
        c.0 - finite(delta.0) / p.zoom,
        c.1 - finite(delta.1) / p.zoom,
    );
    let clamped = plan(
        image,
        window,
        View::Zoom {
            zoom: p.zoom,
            center,
        },
        options,
    );
    View::Zoom {
        zoom: p.zoom,
        center: clamped.center(),
    }
}

/// Double-click: Fit ↔ 100 % at the clicked point.
#[must_use]
pub fn toggle_fit_actual(
    image: Size,
    window: Size,
    view: View,
    options: FitOptions,
    at: (f64, f64),
) -> View {
    let p = plan(image, window, view, options);
    if p.is_fit && (p.zoom - 1.0).abs() > 1e-9 {
        zoom_at(image, window, view, options, 1.0, at)
    } else {
        View::Fit
    }
}

/// `true` if the image is larger than the window at this view (so panning is possible).
#[must_use]
pub fn can_pan(image: Size, window: Size, view: View, options: FitOptions) -> bool {
    let p = plan(image, window, view, options);
    p.crop.2 + 1e-9 < image.w() || p.crop.3 + 1e-9 < image.h()
}

/// View rotation in 90° steps (clockwise).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QuarterTurns {
    /// 0°.
    #[default]
    None,
    /// 90° clockwise.
    Cw90,
    /// 180°.
    Half,
    /// 270° clockwise (= 90° counter-clockwise).
    Cw270,
}

impl QuarterTurns {
    /// Rotates one more step clockwise (`clockwise`) or counter-clockwise.
    #[must_use]
    pub fn turned(self, clockwise: bool) -> Self {
        use QuarterTurns::{Cw90, Cw270, Half, None};
        match (self, clockwise) {
            (None, true) | (Half, false) => Cw90,
            (Cw90, true) | (Cw270, false) => Half,
            (Half, true) | (None, false) => Cw270,
            (Cw270, true) | (Cw90, false) => None,
        }
    }

    /// Size after rotation.
    #[must_use]
    pub fn rotated(self, size: Size) -> Size {
        match self {
            Self::None | Self::Half => size,
            Self::Cw90 | Self::Cw270 => Size::new(size.height, size.width),
        }
    }
}

/// Zoom range of the toolbar slider (5 %–800 %); keys and the wheel go further.
pub const SLIDER_MIN_ZOOM: f64 = 0.05;
/// Upper end of the slider range.
pub const SLIDER_MAX_ZOOM: f64 = 8.0;

/// Slider position (0..=1) for a zoom factor, on a logarithmic scale.
#[must_use]
pub fn zoom_to_slider(zoom: f64) -> f64 {
    let (lo, hi) = (SLIDER_MIN_ZOOM.ln(), SLIDER_MAX_ZOOM.ln());
    let zoom = or_if_nan(zoom, 1.0);
    ((zoom.clamp(SLIDER_MIN_ZOOM, SLIDER_MAX_ZOOM).ln() - lo) / (hi - lo)).clamp(0.0, 1.0)
}

/// Zoom factor for a slider position (inverse of [`zoom_to_slider`]).
#[must_use]
pub fn slider_to_zoom(position: f64) -> f64 {
    let (lo, hi) = (SLIDER_MIN_ZOOM.ln(), SLIDER_MAX_ZOOM.ln());
    let position = or_if_nan(position, zoom_to_slider(1.0));
    (lo + position.clamp(0.0, 1.0) * (hi - lo)).exp()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slider_round_trip() {
        for zoom in [0.05, 0.1, 0.5, 1.0, 2.0, 8.0] {
            assert!((slider_to_zoom(zoom_to_slider(zoom)) - zoom).abs() < 1e-9);
        }
        assert!((zoom_to_slider(100.0) - 1.0).abs() < 1e-12);
        assert!(zoom_to_slider(0.001).abs() < 1e-12);
    }
    use proptest::prelude::*;

    const BIG: Size = Size::new(6000, 4000);
    const SCREEN: Size = Size::new(1920, 1080);
    const OPT: FitOptions = FitOptions {
        enlarge_small: false,
    };

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn fit_never_enlarges_small_images_unless_asked() {
        assert!(close(fit_zoom(Size::new(800, 600), SCREEN, OPT), 1.0));
        assert!(close(
            fit_zoom(
                Size::new(800, 600),
                SCREEN,
                FitOptions {
                    enlarge_small: true
                }
            ),
            1.8
        ));
        assert!(close(fit_zoom(BIG, SCREEN, OPT), 0.27));
    }

    #[test]
    fn fit_shows_the_whole_of_an_extreme_panorama() {
        let pano = Size::new(400_000, 2_000);
        let p = plan(pano, SCREEN, View::Fit, OPT);
        assert!(p.zoom < MIN_ZOOM);
        assert!(close(p.crop.0, 0.0) && close(p.crop.2, 400_000.0), "{p:?}");
        assert_eq!(p.out.width, 1920);
        // Zooming out from Fit stays at Fit's zoom; zooming in goes to the first step.
        let out = zoom_at(
            pano,
            SCREEN,
            View::Fit,
            OPT,
            step_zoom(p.zoom, -1),
            (960.0, 540.0),
        );
        assert!(matches!(out, View::Zoom { zoom, .. } if close(zoom, p.zoom)));
        assert!(close(step_zoom(p.zoom, 1), MIN_ZOOM));
    }

    #[test]
    fn fit_plan_is_centred() {
        let p = plan(BIG, SCREEN, View::Fit, OPT);
        assert_eq!(p.out, Size::new(1620, 1080));
        assert_eq!(p.offset, (150, 0));
        assert!(p.is_fit);
    }

    #[test]
    fn hundred_percent_is_pixel_exact() {
        let p = plan(
            BIG,
            SCREEN,
            View::Zoom {
                zoom: 1.0,
                center: (3000.0, 2000.0),
            },
            OPT,
        );
        assert_eq!(p.out, SCREEN);
        assert!(close(p.crop.0, 2040.0) && close(p.crop.1, 1460.0));
        assert!(close(p.crop.2, 1920.0) && close(p.crop.3, 1080.0));
    }

    #[test]
    fn pan_is_clamped() {
        let v = View::Zoom {
            zoom: 1.0,
            center: (3000.0, 2000.0),
        };
        let moved = pan(BIG, SCREEN, v, OPT, (1e9, -1e9));
        let p = plan(BIG, SCREEN, moved, OPT);
        assert!(close(p.crop.0, 0.0));
        assert!(close(p.crop.1, 4000.0 - 1080.0));
    }

    #[test]
    fn zoom_keeps_anchor_still() {
        let anchor = (400.0, 300.0);
        let before = plan(BIG, SCREEN, View::Fit, OPT);
        let target = before.image_point(anchor);
        let v = zoom_at(BIG, SCREEN, View::Fit, OPT, 0.5, anchor);
        let after = plan(BIG, SCREEN, v, OPT);
        let p = after.image_point(anchor);
        assert!(
            (p.0 - target.0).abs() < 1.0 && (p.1 - target.1).abs() < 1.0,
            "{p:?} vs {target:?}"
        );
    }

    #[test]
    fn double_click_toggles() {
        let v = toggle_fit_actual(BIG, SCREEN, View::Fit, OPT, (960.0, 540.0));
        assert!(matches!(v, View::Zoom { zoom, .. } if close(zoom, 1.0)));
        assert_eq!(
            toggle_fit_actual(BIG, SCREEN, v, OPT, (0.0, 0.0)),
            View::Fit
        );
        // Small image already at 100 % in Fit: stays Fit.
        assert_eq!(
            toggle_fit_actual(Size::new(100, 100), SCREEN, View::Fit, OPT, (0.0, 0.0)),
            View::Fit
        );
    }

    #[test]
    fn steps() {
        assert!(close(step_zoom(1.0, 1), 1.25));
        assert!(close(step_zoom(1.0, -1), 0.75));
        assert!(close(step_zoom(0.27, 1), 0.33));
        assert!(close(step_zoom(64.0, 1), 64.0));
        assert!(close(step_zoom(0.01, -3), 0.01));
        assert!(close(step_zoom(1.0, 0), 1.0));
        assert!(close(step_zoom(1.0, i32::MAX), MAX_ZOOM));
        assert!(close(step_zoom(1.0, i32::MIN), MIN_ZOOM));
        assert!(close(step_zoom(f64::NAN, 1), 1.25));
    }

    #[test]
    fn can_pan_only_when_bigger() {
        assert!(!can_pan(BIG, SCREEN, View::Fit, OPT));
        assert!(can_pan(
            BIG,
            SCREEN,
            View::Zoom {
                zoom: 1.0,
                center: (0.0, 0.0)
            },
            OPT
        ));
    }

    #[test]
    fn rotation() {
        let mut t = QuarterTurns::None;
        for _ in 0..4 {
            t = t.turned(true);
        }
        assert_eq!(t, QuarterTurns::None);
        assert_eq!(t.turned(false), QuarterTurns::Cw270);
        assert_eq!(QuarterTurns::Cw90.rotated(BIG), Size::new(4000, 6000));
    }

    #[test]
    fn to_px_saturates() {
        assert_eq!(to_px(-3.0), 0);
        assert_eq!(to_px(f64::NAN), 0);
        assert_eq!(to_px(1e20), u32::MAX);
        assert_eq!(to_px(2.5), 3);
    }

    proptest! {
        #[test]
        fn plan_crop_is_always_inside_the_image(
            iw in 1u32..30_000, ih in 1u32..30_000, ww in 1u32..8000, wh in 1u32..5000,
            zoom in 0.001f64..100.0, cx in -1e6f64..1e6, cy in -1e6f64..1e6,
        ) {
            let image = Size::new(iw, ih);
            let window = Size::new(ww, wh);
            let p = plan(image, window, View::Zoom { zoom, center: (cx, cy) }, OPT);
            prop_assert!(p.crop.0 >= 0.0 && p.crop.1 >= 0.0);
            prop_assert!(p.crop.0 + p.crop.2 <= f64::from(iw) + 1e-6);
            prop_assert!(p.crop.1 + p.crop.3 <= f64::from(ih) + 1e-6);
            prop_assert!(p.out.width >= 1 && p.out.width <= ww.max(1));
            prop_assert!(p.out.height >= 1 && p.out.height <= wh.max(1));
            prop_assert!(p.offset.0 + p.out.width <= ww.max(1));
        }

        #[test]
        fn fit_always_fits(iw in 1u32..500_000, ih in 1u32..500_000, ww in 1u32..8000, wh in 1u32..5000) {
            let p = plan(Size::new(iw, ih), Size::new(ww, wh), View::Fit, OPT);
            prop_assert!(p.out.width <= ww && p.out.height <= wh);
            // The whole image is visible (to within the 1 px rounding of the output size).
            prop_assert!(p.crop.2 >= f64::from(iw) * 0.98 || p.crop.2 + 1.0 / p.zoom >= f64::from(iw), "{p:?}");
            prop_assert!(p.crop.3 >= f64::from(ih) * 0.98 || p.crop.3 + 1.0 / p.zoom >= f64::from(ih), "{p:?}");
        }
    }

    fn any_f64() -> impl Strategy<Value = f64> {
        prop_oneof![
            Just(f64::NAN),
            Just(f64::INFINITY),
            Just(f64::NEG_INFINITY),
            Just(0.0),
            Just(-0.0),
            Just(f64::MAX),
            Just(f64::MIN_POSITIVE),
            -1e12f64..1e12,
        ]
    }

    fn any_size() -> impl Strategy<Value = Size> {
        let dim = prop_oneof![
            Just(0u32),
            Just(1),
            Just(65_535),
            Just(u32::MAX),
            0u32..100_000
        ];
        (dim.clone(), dim).prop_map(|(w, h)| Size::new(w, h))
    }

    fn finite_view(v: View) -> bool {
        match v {
            View::Fit => true,
            View::Zoom { zoom, center } => {
                zoom.is_finite() && center.0.is_finite() && center.1.is_finite()
            }
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(3000))]
        #[test]
        fn hostile_numbers_never_escape(
            image in any_size(), window in any_size(),
            zoom in any_f64(), cx in any_f64(), cy in any_f64(),
            ax in any_f64(), ay in any_f64(), enlarge in any::<bool>(),
        ) {
            let options = FitOptions { enlarge_small: enlarge };
            let view = View::Zoom { zoom, center: (cx, cy) };
            for v in [View::Fit, view] {
                let p = plan(image, window, v, options);
                prop_assert!(p.zoom.is_finite() && p.zoom > 0.0 && p.zoom <= MAX_ZOOM, "{p:?}");
                let (l, t, w, h) = p.crop;
                prop_assert!([l, t, w, h].iter().all(|x| x.is_finite()), "{p:?}");
                prop_assert!(l >= 0.0 && t >= 0.0 && w > 0.0 && h > 0.0, "{p:?}");
                prop_assert!(l + w <= image.w() * (1.0 + 1e-9) && t + h <= image.h() * (1.0 + 1e-9), "{p:?}");
                prop_assert!(p.out.width >= 1 && p.out.width <= window.width.max(1));
                prop_assert!(p.out.height >= 1 && p.out.height <= window.height.max(1));
                let z = zoom_at(image, window, v, options, zoom, (ax, ay));
                prop_assert!(finite_view(z), "zoom_at {z:?}");
                let q = pan(image, window, v, options, (ax, ay));
                prop_assert!(finite_view(q), "pan {q:?}");
                let d = toggle_fit_actual(image, window, v, options, (ax, ay));
                prop_assert!(finite_view(d), "toggle {d:?}");
                let _ = can_pan(image, window, v, options);
            }
            prop_assert!(step_zoom(zoom, 3).is_finite());
            prop_assert!(zoom_to_slider(zoom).is_finite());
            prop_assert!(slider_to_zoom(zoom).is_finite());
        }
    }
}
