//! Turning a rendered viewport into a Slint image (plus the transparency checkerboard).

use kinora_core::settings::TransparencyBackground;
use kinora_decode::RgbaImage;
use slint::{Rgba8Pixel, SharedPixelBuffer};

/// Checkerboard square size in physical pixels.
const CHECKER: usize = 8;

/// Composites a (possibly transparent) frame onto the configured background, in place.
pub fn flatten(image: &mut RgbaImage, background: TransparencyBackground, offset: (u32, u32)) {
    let width = usize::try_from(image.width).unwrap_or(0).max(1);
    let (ox, oy) = (
        usize::try_from(offset.0).unwrap_or(0),
        usize::try_from(offset.1).unwrap_or(0),
    );
    for (index, px) in image.pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let [red, green, blue, a] = *px;
        if a == u8::MAX {
            continue;
        }
        let bg: u16 = match background {
            TransparencyBackground::Dark => 0x30,
            TransparencyBackground::Light => 0xE8,
            TransparencyBackground::Checkerboard => {
                let (col, row) = (index % width + ox, index / width + oy);
                if (col / CHECKER + row / CHECKER).is_multiple_of(2) {
                    0x99
                } else {
                    0x66
                }
            }
        };
        let alpha = u16::from(a);
        let blend = |c: u8| {
            let mixed = (u16::from(c) * alpha + bg * (255 - alpha) + 127) / 255;
            u8::try_from(mixed).unwrap_or(u8::MAX)
        };
        *px = [blend(red), blend(green), blend(blue), u8::MAX];
    }
}

/// Wraps pixels in a Slint image (one copy; Slint shares the buffer afterwards).
#[must_use]
pub fn to_slint(image: &RgbaImage) -> slint::Image {
    let buffer =
        SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&image.pixels, image.width, image.height);
    slint::Image::from_rgba8(buffer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opaque_pixels_untouched_transparent_ones_flattened() {
        let mut img = RgbaImage::new(2, 1, vec![10, 20, 30, 255, 200, 0, 0, 0]).unwrap();
        flatten(&mut img, TransparencyBackground::Dark, (0, 0));
        assert_eq!(img.pixels, [10, 20, 30, 255, 0x30, 0x30, 0x30, 255]);
        let mut img = RgbaImage::new(1, 1, vec![255, 255, 255, 128]).unwrap();
        flatten(&mut img, TransparencyBackground::Checkerboard, (0, 0));
        assert_eq!(img.pixels[3], 255);
        assert!(img.pixels[0] > 0x99 && img.pixels[0] < 255);
    }
}
