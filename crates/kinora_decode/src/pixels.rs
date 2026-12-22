//! Our own minimal RGBA8 image type, plus orientation transforms.

/// A tightly packed RGBA8 image (straight alpha, sRGB), row-major.
#[derive(Clone, PartialEq, Eq)]
pub struct RgbaImage {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width × height × 4` bytes.
    pub pixels: Vec<u8>,
}

impl std::fmt::Debug for RgbaImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RgbaImage({}×{})", self.width, self.height)
    }
}

/// EXIF orientation (the 8 values of tag 0x0112).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Orientation {
    /// 1: as stored.
    #[default]
    Normal,
    /// 2: mirrored horizontally.
    FlipH,
    /// 3: rotated 180°.
    Rotate180,
    /// 4: mirrored vertically.
    FlipV,
    /// 5: mirrored along the top-left/bottom-right diagonal.
    Transpose,
    /// 6: needs 90° clockwise rotation.
    Rotate90,
    /// 7: mirrored along the other diagonal.
    Transverse,
    /// 8: needs 90° counter-clockwise rotation.
    Rotate270,
}

impl Orientation {
    /// From the EXIF value; unknown values mean "normal".
    #[must_use]
    pub fn from_exif(value: u32) -> Self {
        match value {
            2 => Self::FlipH,
            3 => Self::Rotate180,
            4 => Self::FlipV,
            5 => Self::Transpose,
            6 => Self::Rotate90,
            7 => Self::Transverse,
            8 => Self::Rotate270,
            _ => Self::Normal,
        }
    }

    fn swaps_axes(self) -> bool {
        matches!(
            self,
            Self::Transpose | Self::Rotate90 | Self::Transverse | Self::Rotate270
        )
    }
}

impl RgbaImage {
    /// Wraps a buffer; `None` if its length doesn't match `width × height × 4`.
    #[must_use]
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Option<Self> {
        let expected = u64::from(width) * u64::from(height) * 4;
        (u64::try_from(pixels.len()).ok() == Some(expected)).then_some(Self {
            width,
            height,
            pixels,
        })
    }

    /// A transparent image.
    #[must_use]
    pub fn blank(width: u32, height: u32) -> Self {
        let len = usize::try_from(u64::from(width) * u64::from(height) * 4).unwrap_or(0);
        Self {
            width,
            height,
            pixels: vec![0; len],
        }
    }

    /// Size in bytes.
    #[must_use]
    pub fn byte_size(&self) -> u64 {
        u64::try_from(self.pixels.len()).unwrap_or(u64::MAX)
    }

    /// `true` if any pixel is not fully opaque.
    #[must_use]
    pub fn has_alpha(&self) -> bool {
        self.pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|&[_, _, _, a]| a != u8::MAX)
    }

    /// Returns the image transformed by an EXIF orientation.
    #[must_use]
    pub fn oriented(self, orientation: Orientation) -> Self {
        if orientation == Orientation::Normal {
            return self;
        }
        let (w, h) = (usize_of(self.width), usize_of(self.height));
        let (out_w, out_h) = if orientation.swaps_axes() {
            (h, w)
        } else {
            (w, h)
        };
        let mut out = vec![0u8; self.pixels.len()];
        for (index, px) in self.pixels.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (index % w.max(1), index / w.max(1));
            let (nx, ny) = match orientation {
                Orientation::Normal => (x, y),
                Orientation::FlipH => (w - 1 - x, y),
                Orientation::Rotate180 => (w - 1 - x, h - 1 - y),
                Orientation::FlipV => (x, h - 1 - y),
                Orientation::Transpose => (y, x),
                Orientation::Rotate90 => (h - 1 - y, x),
                Orientation::Transverse => (h - 1 - y, w - 1 - x),
                Orientation::Rotate270 => (y, w - 1 - x),
            };
            let at = (ny * out_w + nx) * 4;
            if let Some(dst) = out.get_mut(at..at + 4) {
                dst.copy_from_slice(px);
            }
        }
        Self {
            width: u32::try_from(out_w).unwrap_or(0),
            height: u32::try_from(out_h).unwrap_or(0),
            pixels: out,
        }
    }

    /// Rotates by 90° steps clockwise (0–3), used for the "rotate view" command.
    #[must_use]
    pub fn rotated_quarters(self, quarters: u8) -> Self {
        match quarters % 4 {
            1 => self.oriented(Orientation::Rotate90),
            2 => self.oriented(Orientation::Rotate180),
            3 => self.oriented(Orientation::Rotate270),
            _ => self,
        }
    }
}

fn usize_of(value: u32) -> usize {
    usize::try_from(value).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2×1 image: red, green.
    fn two() -> RgbaImage {
        RgbaImage::new(2, 1, vec![255, 0, 0, 255, 0, 255, 0, 255]).unwrap()
    }

    #[test]
    fn orientations() {
        let r = two().oriented(Orientation::Rotate90);
        assert_eq!((r.width, r.height), (1, 2));
        assert_eq!(&r.pixels[..4], &[255, 0, 0, 255]); // red on top after CW rotation
        let r = two().oriented(Orientation::Rotate270);
        assert_eq!(&r.pixels[..4], &[0, 255, 0, 255]);
        let r = two().oriented(Orientation::FlipH);
        assert_eq!(&r.pixels[..4], &[0, 255, 0, 255]);
        assert_eq!(two().rotated_quarters(4), two());
        assert_eq!(
            two().rotated_quarters(2),
            two().oriented(Orientation::FlipH)
        );
    }

    #[test]
    fn new_checks_length_and_alpha() {
        assert!(RgbaImage::new(2, 2, vec![0; 15]).is_none());
        assert!(!two().has_alpha());
        assert!(RgbaImage::blank(1, 1).has_alpha());
    }
}
