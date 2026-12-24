//! Crop rectangle, aspect presets and straighten math (brief §5.7).
//!
//! The pipeline's geometry, in order: **orient** (exact 90° turns / mirrors) →
//! **straighten** (rotate by up to ±45° around the centre, then auto-crop to the largest
//! rectangle of the same aspect ratio that has no empty corners) → **crop**.
//!
//! The crop rectangle is stored in *normalized* coordinates (0–1) of the straightened
//! frame, so the same edit renders identically on the small preview proxy and on the
//! full-resolution export.

use kinora_core::geometry::to_px;

use crate::orient::Orient;

/// Largest straighten angle, in degrees.
pub const MAX_STRAIGHTEN: f64 = 45.0;

/// Smallest crop side, as a fraction of the frame (keeps at least a sliver of image).
pub const MIN_CROP: f64 = 0.01;

/// A crop rectangle in normalized coordinates (0–1) of the straightened frame:
/// `x`/`y` is the top-left corner, (0, 0, 1, 1) is "no crop".
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CropRect {
    /// Left edge, 0–1.
    pub x: f64,
    /// Top edge, 0–1.
    pub y: f64,
    /// Width, 0–1.
    pub width: f64,
    /// Height, 0–1.
    pub height: f64,
}

impl Default for CropRect {
    fn default() -> Self {
        Self::FULL
    }
}

impl CropRect {
    /// The whole frame.
    pub const FULL: Self = Self {
        x: 0.0,
        y: 0.0,
        width: 1.0,
        height: 1.0,
    };

    /// A rectangle (normalized coordinates), clamped into the frame.
    #[must_use]
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
        .clamped()
    }

    /// `true` when this is (practically) the whole frame.
    #[must_use]
    pub fn is_full(self) -> bool {
        const EPS: f64 = 1e-9;
        self.x.abs() < EPS
            && self.y.abs() < EPS
            && (self.width - 1.0).abs() < EPS
            && (self.height - 1.0).abs() < EPS
    }

    /// Clamps into the frame with sides of at least [`MIN_CROP`]. NaN becomes "full".
    #[must_use]
    pub fn clamped(self) -> Self {
        let finite = |v: f64, default: f64| if v.is_finite() { v } else { default };
        let width = finite(self.width, 1.0).clamp(MIN_CROP, 1.0);
        let height = finite(self.height, 1.0).clamp(MIN_CROP, 1.0);
        let x = finite(self.x, 0.0).clamp(0.0, 1.0 - width);
        let y = finite(self.y, 0.0).clamp(0.0, 1.0 - height);
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Moved by (`dx`, `dy`) normalized units, kept inside the frame (keyboard nudging).
    #[must_use]
    pub fn nudged(self, dx: f64, dy: f64) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            ..self
        }
        .clamped()
    }

    /// The same region after the frame turned 90° clockwise.
    #[must_use]
    pub fn rotated_right(self) -> Self {
        Self {
            x: 1.0 - self.y - self.height,
            y: self.x,
            width: self.height,
            height: self.width,
        }
        .clamped()
    }

    /// The same region after the frame turned 90° counter-clockwise.
    #[must_use]
    pub fn rotated_left(self) -> Self {
        Self {
            x: self.y,
            y: 1.0 - self.x - self.width,
            width: self.height,
            height: self.width,
        }
        .clamped()
    }

    /// The same region after a left↔right mirror.
    #[must_use]
    pub fn flipped_horizontal(self) -> Self {
        Self {
            x: 1.0 - self.x - self.width,
            ..self
        }
        .clamped()
    }

    /// The same region after a top↔bottom mirror.
    #[must_use]
    pub fn flipped_vertical(self) -> Self {
        Self {
            y: 1.0 - self.y - self.height,
            ..self
        }
        .clamped()
    }

    /// Shrinks the rectangle around its centre to `ratio` (width ÷ height, in *pixels*)
    /// for a frame of `frame_w × frame_h` pixels. Unchanged for a non-positive ratio.
    #[must_use]
    pub fn with_aspect(self, ratio: f64, frame_w: f64, frame_h: f64) -> Self {
        if !(ratio > 0.0 && ratio.is_finite() && frame_w > 0.0 && frame_h > 0.0) {
            return self;
        }
        let (pw, ph) = (self.width * frame_w, self.height * frame_h);
        let (new_w, new_h) = if pw / ph > ratio {
            (ph * ratio, ph)
        } else {
            (pw, pw / ratio)
        };
        let (cx, cy) = (self.x + self.width / 2.0, self.y + self.height / 2.0);
        let (w, h) = (new_w / frame_w, new_h / frame_h);
        Self::new(cx - w / 2.0, cy - h / 2.0, w, h)
    }
}

/// Crop aspect presets (brief §5.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AspectPreset {
    /// Any shape.
    #[default]
    Free,
    /// The image's own aspect ratio.
    Original,
    /// 1:1.
    Square,
    /// 4:3.
    Ratio4x3,
    /// 3:2.
    Ratio3x2,
    /// 16:9.
    Ratio16x9,
    /// 9:16.
    Ratio9x16,
    /// 4:5.
    Ratio4x5,
}

impl AspectPreset {
    /// Every preset, in menu order.
    pub const ALL: [Self; 8] = [
        Self::Free,
        Self::Original,
        Self::Square,
        Self::Ratio4x3,
        Self::Ratio3x2,
        Self::Ratio16x9,
        Self::Ratio9x16,
        Self::Ratio4x5,
    ];

    /// Menu label (an English source string for the translation system).
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Free => "Free",
            Self::Original => "Original",
            Self::Square => "Square",
            Self::Ratio4x3 => "4:3",
            Self::Ratio3x2 => "3:2",
            Self::Ratio16x9 => "16:9",
            Self::Ratio9x16 => "9:16",
            Self::Ratio4x5 => "4:5",
        }
    }

    /// Width ÷ height, given the original (oriented) image size; `None` for Free.
    #[must_use]
    pub fn ratio(self, original: (u32, u32)) -> Option<f64> {
        let r = |w: u32, h: u32| f64::from(w) / f64::from(h);
        match self {
            Self::Free => None,
            Self::Original => Some(r(original.0.max(1), original.1.max(1))),
            Self::Square => Some(1.0),
            Self::Ratio4x3 => Some(r(4, 3)),
            Self::Ratio3x2 => Some(r(3, 2)),
            Self::Ratio16x9 => Some(r(16, 9)),
            Self::Ratio9x16 => Some(r(9, 16)),
            Self::Ratio4x5 => Some(r(4, 5)),
        }
    }
}

/// Scale (≤ 1) of the auto-crop after straightening a `w × h` image by `degrees`: the
/// largest centred rectangle with the same aspect ratio that fits inside the rotated image.
#[must_use]
pub fn straighten_scale(w: f64, h: f64, degrees: f64) -> f64 {
    let theta = degrees.clamp(-MAX_STRAIGHTEN, MAX_STRAIGHTEN).to_radians();
    let (sin, cos) = (theta.sin().abs(), theta.cos().abs());
    if w <= 0.0 || h <= 0.0 {
        return 1.0;
    }
    // The inner rectangle (s·w × s·h), rotated back, must fit inside w × h.
    let by_width = w / (w * cos + h * sin);
    let by_height = h / (w * sin + h * cos);
    by_width.min(by_height).min(1.0)
}

/// A pixel rectangle (for the numeric size display and for rendering).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PixelRect {
    /// Left, in pixels of the straightened frame.
    pub x: u32,
    /// Top, in pixels of the straightened frame.
    pub y: u32,
    /// Width in pixels (≥ 1).
    pub width: u32,
    /// Height in pixels (≥ 1).
    pub height: u32,
}

/// The geometry of one render: maps output pixels back to source pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Mapping {
    /// Output size.
    pub out: (u32, u32),
    /// Source pixel position (continuous, pixel centres at +0.5) of output pixel
    /// centre (i + 0.5, j + 0.5) is `origin + i·dx + j·dy`.
    pub origin: (f64, f64),
    /// Step in source coordinates per output column.
    pub dx: (f64, f64),
    /// Step in source coordinates per output row.
    pub dy: (f64, f64),
    /// `true` when no straighten is applied: every output pixel is exactly one source
    /// pixel (copy, no resampling).
    pub exact: bool,
}

/// Size of the straightened frame (pixels, fractional) for a source of `size` pixels.
#[must_use]
pub fn frame_size(size: (u32, u32), orient: Orient, straighten: f64) -> (f64, f64) {
    let (w, h) = orient.size(size.0, size.1);
    let (w, h) = (f64::from(w.max(1)), f64::from(h.max(1)));
    let s = straighten_scale(w, h, straighten);
    (w * s, h * s)
}

/// The crop in pixels of the straightened frame (what the UI shows as "W × H").
#[must_use]
pub fn crop_pixels(size: (u32, u32), orient: Orient, straighten: f64, crop: CropRect) -> PixelRect {
    let (fw, fh) = frame_size(size, orient, straighten);
    let crop = crop.clamped();
    let max_w = to_px(fw.floor()).max(1);
    let max_h = to_px(fh.floor()).max(1);
    let right = to_px(((crop.x + crop.width) * fw).round()).clamp(1, max_w);
    let bottom = to_px(((crop.y + crop.height) * fh).round()).clamp(1, max_h);
    let x = to_px((crop.x * fw).floor()).min(right - 1);
    let y = to_px((crop.y * fh).floor()).min(bottom - 1);
    PixelRect {
        x,
        y,
        width: right - x,
        height: bottom - y,
    }
}

/// Builds the output→source mapping for a source of `size` pixels.
pub(crate) fn mapping(
    size: (u32, u32),
    orient: Orient,
    straighten: f64,
    crop: CropRect,
) -> Mapping {
    let straighten = if straighten.is_finite() {
        straighten.clamp(-MAX_STRAIGHTEN, MAX_STRAIGHTEN)
    } else {
        0.0
    };
    let exact = straighten.abs() < 1e-6;
    let rect = crop_pixels(size, orient, if exact { 0.0 } else { straighten }, crop);
    let (fw, fh) = frame_size(size, orient, if exact { 0.0 } else { straighten });
    let (sw, sh) = (f64::from(size.0.max(1)), f64::from(size.1.max(1)));
    let theta = straighten.to_radians();
    let (sin, cos) = (theta.sin(), theta.cos());
    // Output pixel centre → straightened frame (centred) → un-rotate → un-orient → source.
    let to_source = |i: f64, j: f64| {
        let fx = f64::from(rect.x) + i - fw / 2.0;
        let fy = f64::from(rect.y) + j - fh / 2.0;
        // Positive angles turn the picture clockwise; undo that (y points down).
        let (ox, oy) = if exact {
            (fx, fy)
        } else {
            (cos * fx + sin * fy, -sin * fx + cos * fy)
        };
        let (ux, uy) = orient.unmap_centered(ox, oy);
        (ux + sw / 2.0, uy + sh / 2.0)
    };
    let origin = to_source(0.5, 0.5);
    let right = to_source(1.5, 0.5);
    let down = to_source(0.5, 1.5);
    Mapping {
        out: (rect.width, rect.height),
        origin,
        dx: (right.0 - origin.0, right.1 - origin.1),
        dy: (down.0 - origin.0, down.1 - origin.1),
        exact,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn straighten_scale_is_one_at_zero_and_shrinks() {
        assert!((straighten_scale(400.0, 300.0, 0.0) - 1.0).abs() < 1e-12);
        let s10 = straighten_scale(400.0, 300.0, 10.0);
        let s30 = straighten_scale(400.0, 300.0, 30.0);
        assert!(s10 < 1.0 && s30 < s10, "{s10} {s30}");
        assert!((s10 - straighten_scale(400.0, 300.0, -10.0)).abs() < 1e-12);
    }

    proptest! {
        /// The auto-cropped rectangle never shows empty corners: its corners, rotated back
        /// into the source frame, are inside the source.
        #[test]
        fn straighten_crop_has_no_empty_corners(
            w in 1.0f64..5000.0, h in 1.0f64..5000.0, deg in -45.0f64..45.0
        ) {
            let s = straighten_scale(w, h, deg);
            let t = deg.to_radians();
            for (cx, cy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let (x, y) = (cx * s * w / 2.0, cy * s * h / 2.0);
                let (rx, ry) = (t.cos() * x + t.sin() * y, -t.sin() * x + t.cos() * y);
                prop_assert!(rx.abs() <= w / 2.0 + 1e-6 && ry.abs() <= h / 2.0 + 1e-6);
            }
        }

        #[test]
        fn clamped_stays_inside(x in -2.0f64..2.0, y in -2.0f64..2.0, w in -1.0f64..3.0, h in -1.0f64..3.0) {
            let c = CropRect::new(x, y, w, h);
            prop_assert!(c.x >= 0.0 && c.y >= 0.0);
            prop_assert!(c.x + c.width <= 1.0 + 1e-12 && c.y + c.height <= 1.0 + 1e-12);
            prop_assert!(c.width >= MIN_CROP && c.height >= MIN_CROP);
        }

        #[test]
        fn four_rotations_restore_the_crop(x in 0.0f64..0.5, y in 0.0f64..0.5, w in 0.1f64..0.5, h in 0.1f64..0.5) {
            let c = CropRect::new(x, y, w, h);
            let back = c.rotated_right().rotated_right().rotated_right().rotated_right();
            prop_assert!((back.x - c.x).abs() < 1e-9 && (back.width - c.width).abs() < 1e-9);
            let lr = c.rotated_left().rotated_right();
            prop_assert!((lr.y - c.y).abs() < 1e-9 && (lr.height - c.height).abs() < 1e-9);
        }

        #[test]
        fn crop_pixels_stay_in_frame(
            sw in 1u32..3000, sh in 1u32..3000, x in 0.0f64..1.0, y in 0.0f64..1.0,
            w in 0.0f64..1.0, h in 0.0f64..1.0, deg in -45.0f64..45.0, q in 0u8..4
        ) {
            let orient = Orient::new(q, false);
            let r = crop_pixels((sw, sh), orient, deg, CropRect::new(x, y, w, h));
            let (fw, fh) = frame_size((sw, sh), orient, deg);
            prop_assert!(r.width >= 1 && r.height >= 1);
            prop_assert!(f64::from(r.x + r.width) <= fw.floor().max(1.0));
            prop_assert!(f64::from(r.y + r.height) <= fh.floor().max(1.0));
        }
    }

    #[test]
    fn aspect_shrinks_around_centre() {
        let c = CropRect::FULL.with_aspect(1.0, 400.0, 200.0);
        assert!((c.width - 0.5).abs() < 1e-12 && (c.height - 1.0).abs() < 1e-12);
        assert!((c.x - 0.25).abs() < 1e-12);
        assert_eq!(
            CropRect::FULL.with_aspect(f64::NAN, 1.0, 1.0),
            CropRect::FULL
        );
        assert_eq!(AspectPreset::Original.ratio((300, 200)), Some(1.5));
        assert_eq!(AspectPreset::Free.ratio((300, 200)), None);
    }

    #[test]
    fn exact_mapping_without_straighten() {
        let m = mapping((10, 6), Orient::IDENTITY, 0.0, CropRect::FULL);
        assert!(m.exact);
        assert_eq!(m.out, (10, 6));
        assert_eq!(m.origin, (0.5, 0.5));
        assert_eq!((m.dx, m.dy), ((1.0, 0.0), (0.0, 1.0)));
        let r = mapping((10, 6), Orient::ROTATE_RIGHT, 0.0, CropRect::FULL);
        assert_eq!(r.out, (6, 10));
    }
}
