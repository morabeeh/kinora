//! The eight 90°-step orientations (the "dihedral group" of a rectangle): rotate in quarter
//! turns and mirror. Used for the Rotate/Flip buttons and for the EXIF orientation tag,
//! which describes the same eight transforms.

use kinora_decode::{Orientation, RgbaImage};

/// A rotation by quarter turns plus an optional horizontal mirror.
///
/// Meaning: first mirror left↔right (if `mirrored`), then rotate `quarters × 90°`
/// clockwise. Every combination of Rotate/Flip buttons collapses to one of these eight
/// values, so the edit stack never piles up a long list of transforms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Orient {
    quarters: u8,
    mirrored: bool,
}

impl Orient {
    /// No change.
    pub const IDENTITY: Self = Self::new(0, false);

    /// A rotation of `quarters × 90°` clockwise (taken modulo 4), after an optional mirror.
    #[must_use]
    pub const fn new(quarters: u8, mirrored: bool) -> Self {
        Self {
            quarters: quarters % 4,
            mirrored,
        }
    }

    /// Clockwise quarter turns (0–3), applied after the mirror.
    #[must_use]
    pub const fn quarters(self) -> u8 {
        self.quarters
    }

    /// Whether the image is mirrored left↔right before rotating.
    #[must_use]
    pub const fn mirrored(self) -> bool {
        self.mirrored
    }

    /// `true` for the identity.
    #[must_use]
    pub const fn is_identity(self) -> bool {
        self.quarters == 0 && !self.mirrored
    }

    /// `true` when width and height swap (90° and 270°).
    #[must_use]
    pub const fn swaps_axes(self) -> bool {
        self.quarters % 2 == 1
    }

    /// "Do `self`, then `next`". (In maths notation: `next ∘ self`.)
    ///
    /// A mirror reverses the direction of a rotation done before it, which is why the
    /// quarter count is subtracted when `next` mirrors.
    #[must_use]
    pub const fn then(self, next: Self) -> Self {
        let quarters = if next.mirrored {
            (next.quarters + 4 - self.quarters) % 4
        } else {
            (next.quarters + self.quarters) % 4
        };
        Self::new(quarters, self.mirrored != next.mirrored)
    }

    /// The transform that undoes `self`.
    #[must_use]
    pub const fn inverse(self) -> Self {
        if self.mirrored {
            // A mirror-then-rotate is its own inverse (it is a reflection).
            self
        } else {
            Self::new((4 - self.quarters) % 4, false)
        }
    }

    /// 90° clockwise.
    pub const ROTATE_RIGHT: Self = Self::new(1, false);
    /// 90° counter-clockwise.
    pub const ROTATE_LEFT: Self = Self::new(3, false);
    /// Mirror left↔right.
    pub const FLIP_HORIZONTAL: Self = Self::new(0, true);
    /// Mirror top↔bottom (= mirror left↔right, then 180°).
    pub const FLIP_VERTICAL: Self = Self::new(2, true);

    /// From an EXIF orientation value (1–8). Other values mean "as stored".
    #[must_use]
    pub const fn from_exif(value: u16) -> Self {
        match value {
            2 => Self::new(0, true),
            3 => Self::new(2, false),
            4 => Self::new(2, true),
            5 => Self::new(3, true),
            6 => Self::new(1, false),
            7 => Self::new(1, true),
            8 => Self::new(3, false),
            _ => Self::IDENTITY,
        }
    }

    /// The EXIF orientation value (1–8) that asks a viewer to apply this transform.
    #[must_use]
    pub const fn to_exif(self) -> u16 {
        match (self.quarters, self.mirrored) {
            (1, false) => 6,
            (2, false) => 3,
            (3, false) => 8,
            (0, true) => 2,
            (1, true) => 7,
            (2, true) => 4,
            (3, true) => 5,
            _ => 1,
        }
    }

    /// The size after this transform.
    #[must_use]
    pub const fn size(self, width: u32, height: u32) -> (u32, u32) {
        if self.swaps_axes() {
            (height, width)
        } else {
            (width, height)
        }
    }

    /// Applies the transform to pixels (exact, no resampling).
    #[must_use]
    pub fn apply(self, image: RgbaImage) -> RgbaImage {
        image.oriented(Orientation::from_exif(u32::from(self.to_exif())))
    }

    /// Maps a point from the transformed image back into the original, in coordinates
    /// relative to the image centre (y points down). Exact for ±0.5 pixel centres.
    #[must_use]
    pub(crate) fn unmap_centered(self, x: f64, y: f64) -> (f64, f64) {
        // Undo the rotation: each clockwise quarter turn is (x, y) → (−y, x), so undoing
        // one is (x, y) → (y, −x).
        let (mut ux, mut uy) = (x, y);
        for _ in 0..self.quarters {
            (ux, uy) = (uy, -ux);
        }
        if self.mirrored { (-ux, uy) } else { (ux, uy) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn all() -> Vec<Orient> {
        (0..4)
            .flat_map(|q| [Orient::new(q, false), Orient::new(q, true)])
            .collect()
    }

    fn sample(w: u32, h: u32) -> RgbaImage {
        let pixels = (0..w * h)
            .flat_map(|i| {
                let b = u8::try_from(i % 251).unwrap();
                [b, b.wrapping_mul(3), 7, 255]
            })
            .collect();
        RgbaImage::new(w, h, pixels).unwrap()
    }

    #[test]
    fn exif_values_round_trip() {
        for value in 1..=8 {
            assert_eq!(Orient::from_exif(value).to_exif(), value);
        }
        assert_eq!(Orient::from_exif(0), Orient::IDENTITY);
        assert_eq!(Orient::from_exif(9), Orient::IDENTITY);
    }

    #[test]
    fn four_right_turns_are_identity() {
        let mut o = Orient::IDENTITY;
        for _ in 0..4 {
            o = o.then(Orient::ROTATE_RIGHT);
        }
        assert_eq!(o, Orient::IDENTITY);
        assert_eq!(
            Orient::ROTATE_RIGHT.then(Orient::ROTATE_LEFT),
            Orient::IDENTITY
        );
    }

    #[test]
    fn flips_are_involutions() {
        for flip in [Orient::FLIP_HORIZONTAL, Orient::FLIP_VERTICAL] {
            assert_eq!(flip.then(flip), Orient::IDENTITY);
        }
    }

    #[test]
    fn composition_matches_pixels_for_all_pairs() {
        let img = sample(3, 2);
        for a in all() {
            for b in all() {
                let stepwise = b.apply(a.apply(img.clone()));
                let composed = a.then(b).apply(img.clone());
                assert_eq!(stepwise, composed, "{a:?} then {b:?}");
            }
        }
    }

    #[test]
    fn inverse_undoes() {
        let img = sample(4, 3);
        for a in all() {
            assert_eq!(a.then(a.inverse()), Orient::IDENTITY);
            assert_eq!(a.inverse().apply(a.apply(img.clone())), img);
        }
    }

    #[test]
    fn unmap_matches_pixel_transform() {
        // Every pixel of the transformed image must come from the pixel `unmap` names.
        let (w, h) = (4u32, 3u32);
        let img = sample(w, h);
        for o in all() {
            let out = o.apply(img.clone());
            let (ow, oh) = o.size(w, h);
            for oy in 0..oh {
                for ox in 0..ow {
                    let cx = f64::from(ox) + 0.5 - f64::from(ow) / 2.0;
                    let cy = f64::from(oy) + 0.5 - f64::from(oh) / 2.0;
                    let (sx, sy) = o.unmap_centered(cx, cy);
                    let sx = (sx + f64::from(w) / 2.0 - 0.5).round();
                    let sy = (sy + f64::from(h) / 2.0 - 0.5).round();
                    let s = usize::try_from(kinora_core::geometry::to_px(sy * f64::from(w) + sx))
                        .unwrap()
                        * 4;
                    let d = usize::try_from(oy * ow + ox).unwrap() * 4;
                    assert_eq!(out.pixels[d..d + 4], img.pixels[s..s + 4], "{o:?}");
                }
            }
        }
    }

    proptest! {
        #[test]
        fn then_is_associative(a in 0u8..8, b in 0u8..8, c in 0u8..8) {
            let o = |v: u8| Orient::new(v % 4, v >= 4);
            let (a, b, c) = (o(a), o(b), o(c));
            prop_assert_eq!(a.then(b).then(c), a.then(b.then(c)));
        }
    }
}
