//! CPU viewport and thumbnails (brief §7.6): crop the visible part of a decoded image and
//! scale it to the exact on-screen size with `fast_image_resize` (runtime SIMD detection,
//! no AVX2 assumption), so every UI renderer just copies pixels 1:1.

use fast_image_resize as fr;
use kinora_core::geometry::{Plan, to_px};

use crate::RgbaImage;

/// Reusable scaler (keeps internal buffers between frames).
#[derive(Default)]
pub struct Scaler {
    resizer: fr::Resizer,
}

impl std::fmt::Debug for Scaler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Scaler")
    }
}

impl Scaler {
    /// A new scaler.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Renders one viewport frame for `plan`. Downscaling uses a convolution filter (no
    /// shimmering when zoomed out); ≥ 100 % uses nearest neighbour so 100 % is pixel-exact
    /// and zoomed-in pixels stay crisp.
    ///
    /// # Errors
    /// Only on internal size mismatches (reported as text).
    pub fn render(&mut self, source: &RgbaImage, plan: &Plan) -> Result<RgbaImage, String> {
        let algorithm = if plan.zoom < 0.999 {
            fr::ResizeAlg::Convolution(fr::FilterType::Bilinear)
        } else {
            fr::ResizeAlg::Nearest
        };
        let (left, top, width, height) = plan.crop;
        self.resize(
            source,
            plan.out.width,
            plan.out.height,
            Some((left, top, width, height)),
            algorithm,
        )
    }

    /// Scales the whole image to fit inside `max` (never enlarging), with good quality.
    ///
    /// # Errors
    /// Only on internal size mismatches.
    pub fn fit(&mut self, source: &RgbaImage, max: (u32, u32)) -> Result<RgbaImage, String> {
        let scale = (f64::from(max.0) / f64::from(source.width.max(1)))
            .min(f64::from(max.1) / f64::from(source.height.max(1)))
            .min(1.0);
        let w = to_px(f64::from(source.width) * scale).max(1);
        let h = to_px(f64::from(source.height) * scale).max(1);
        if (w, h) == (source.width, source.height) {
            return Ok(source.clone());
        }
        self.resize(
            source,
            w,
            h,
            None,
            fr::ResizeAlg::Convolution(fr::FilterType::CatmullRom),
        )
    }

    fn resize(
        &mut self,
        source: &RgbaImage,
        width: u32,
        height: u32,
        crop: Option<(f64, f64, f64, f64)>,
        algorithm: fr::ResizeAlg,
    ) -> Result<RgbaImage, String> {
        let src = fr::images::ImageRef::new(
            source.width,
            source.height,
            &source.pixels,
            fr::PixelType::U8x4,
        )
        .map_err(|e| e.to_string())?;
        let mut dst = fr::images::Image::new(width.max(1), height.max(1), fr::PixelType::U8x4);
        let mut options = fr::ResizeOptions::new().resize_alg(algorithm);
        if let Some((left, top, w, h)) = crop {
            options = options.crop(left, top, w, h);
        }
        self.resizer
            .resize(&src, &mut dst, &options)
            .map_err(|e| e.to_string())?;
        RgbaImage::new(dst.width(), dst.height(), dst.into_vec())
            .ok_or_else(|| "resize size mismatch".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kinora_core::geometry::{FitOptions, Size, View, plan};

    fn gradient(w: u32, h: u32) -> RgbaImage {
        let mut px = Vec::new();
        for y in 0..h {
            for x in 0..w {
                px.extend_from_slice(&[
                    u8::try_from(x % 256).unwrap(),
                    u8::try_from(y % 256).unwrap(),
                    0,
                    255,
                ]);
            }
        }
        RgbaImage::new(w, h, px).unwrap()
    }

    #[test]
    fn hundred_percent_copies_exact_pixels() {
        let img = gradient(400, 300);
        let p = plan(
            Size::new(400, 300),
            Size::new(100, 100),
            View::Zoom {
                zoom: 1.0,
                center: (50.0, 50.0),
            },
            FitOptions::default(),
        );
        let out = Scaler::new().render(&img, &p).unwrap();
        assert_eq!((out.width, out.height), (100, 100));
        // Top-left output pixel = image pixel (0, 0); pixel (10, 20) = image (10, 20).
        assert_eq!(&out.pixels[..4], &[0, 0, 0, 255]);
        let at = (20 * 100 + 10) * 4;
        assert_eq!(&out.pixels[at..at + 4], &[10, 20, 0, 255]);
    }

    #[test]
    fn fit_shrinks_and_keeps_aspect() {
        let out = Scaler::new().fit(&gradient(400, 200), (100, 100)).unwrap();
        assert_eq!((out.width, out.height), (100, 50));
        let same = Scaler::new().fit(&gradient(40, 20), (100, 100)).unwrap();
        assert_eq!((same.width, same.height), (40, 20));
    }
}
