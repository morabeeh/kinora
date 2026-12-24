//! Encoders: JPEG, PNG and WebP (lossless) through the pure-Rust `image` / `image-webp`
//! crates, with the metadata blocks written into each format's standard place.

use image::ImageEncoder;
use kinora_decode::{Format, RgbaImage};
use moxcms::{ColorProfile, DataColorSpace, Layout, TransformOptions};

use crate::error::EditError;
use crate::jpeg::Jpeg;
use crate::metadata::Metadata;
use crate::png_chunks;
use crate::tiff::MAX_JPEG_EXIF;

/// Default JPEG quality for re-encoded photos (visually lossless for photos).
pub const DEFAULT_JPEG_QUALITY: u8 = 92;

/// A format we can save.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OutputFormat {
    /// JPEG with the given quality (1–100). Transparency is flattened onto white.
    Jpeg {
        /// 1–100.
        quality: u8,
    },
    /// PNG (lossless, keeps transparency).
    Png,
    /// WebP, lossless (the pure-Rust encoder has no lossy mode).
    WebP,
}

impl OutputFormat {
    /// JPEG at the default quality.
    pub const JPEG: Self = Self::Jpeg {
        quality: DEFAULT_JPEG_QUALITY,
    };

    /// File extension (lower case, no dot).
    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            Self::Jpeg { .. } => "jpg",
            Self::Png => "png",
            Self::WebP => "webp",
        }
    }

    /// Display name ("JPEG"…).
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Jpeg { .. } => "JPEG",
            Self::Png => "PNG",
            Self::WebP => "WebP",
        }
    }

    /// `true` when files of `format` are written by this encoder (so "Save" in place is
    /// possible).
    #[must_use]
    pub fn matches(self, format: Format) -> bool {
        matches!(
            (self, format),
            (Self::Jpeg { .. }, Format::Jpeg)
                | (Self::Png, Format::Png)
                | (Self::WebP, Format::WebP)
        )
    }

    /// The format to save an edited `format` file in: the same one when we can write it;
    /// otherwise (HEIC, AVIF, TIFF, …) JPEG for opaque images and PNG for transparent ones.
    #[must_use]
    pub fn for_source(format: Format, has_alpha: bool) -> Self {
        match format {
            Format::Jpeg => Self::JPEG,
            Format::Png => Self::Png,
            Format::WebP => Self::WebP,
            _ if has_alpha => Self::Png,
            _ => Self::JPEG,
        }
    }
}

/// Encodes `image` (sRGB, straight alpha) with `metadata` (already prepared with
/// [`Metadata::for_reencoded`]). Consumes the image so the RGB conversion can reuse its
/// buffer (one 24 MP copy less in memory).
///
/// # Errors
/// [`EditError::Encode`] when the encoder fails.
pub fn encode(
    image: RgbaImage,
    format: OutputFormat,
    metadata: &Metadata,
) -> Result<Vec<u8>, EditError> {
    let RgbaImage {
        width,
        height,
        mut pixels,
    } = image;
    let icc = output_profile(metadata.icc.as_deref(), &mut pixels);
    let opaque = pixels.as_chunks::<4>().0.iter().all(|px| px[3] == u8::MAX);
    let fail = |e: &dyn std::fmt::Display| EditError::Encode(e.to_string());
    let mut out = Vec::new();
    match format {
        OutputFormat::Jpeg { quality } => {
            flatten_onto_white(&mut pixels);
            let rgb = rgba_to_rgb(pixels);
            let mut encoder =
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality.clamp(1, 100));
            if let Some(icc) = icc {
                encoder.set_icc_profile(icc).map_err(|e| fail(&e))?;
            }
            encoder
                .write_image(&rgb, width, height, image::ExtendedColorType::Rgb8)
                .map_err(|e| fail(&e))?;
            drop(rgb);
            let exif = metadata.exif.as_deref().filter(|e| {
                let fits = e.len() <= MAX_JPEG_EXIF;
                if !fits {
                    tracing::warn!(len = e.len(), "EXIF too large for JPEG; dropped");
                }
                fits
            });
            let xmp = metadata
                .xmp
                .as_deref()
                .filter(|x| x.len() <= crate::jpeg::MAX_SEGMENT_DATA - crate::jpeg::XMP_SIG.len());
            if exif.is_some() || xmp.is_some() {
                out = Jpeg::parse(&out)
                    .and_then(|j| j.rebuild(exif, xmp))
                    .ok_or_else(|| EditError::Encode("JPEG metadata insertion failed".into()))?;
            }
        }
        OutputFormat::Png => {
            let (data, color) = if opaque {
                (rgba_to_rgb(pixels), image::ExtendedColorType::Rgb8)
            } else {
                (pixels, image::ExtendedColorType::Rgba8)
            };
            let mut encoder = image::codecs::png::PngEncoder::new_with_quality(
                &mut out,
                image::codecs::png::CompressionType::Default,
                image::codecs::png::FilterType::Adaptive,
            );
            if let Some(icc) = icc {
                encoder.set_icc_profile(icc).map_err(|e| fail(&e))?;
            }
            if let Some(exif) = &metadata.exif {
                encoder
                    .set_exif_metadata(exif.clone())
                    .map_err(|e| fail(&e))?;
            }
            encoder
                .write_image(&data, width, height, color)
                .map_err(|e| fail(&e))?;
            drop(data);
            if let Some(xmp) = &metadata.xmp {
                out = png_chunks::insert_xmp(&out, xmp)
                    .ok_or_else(|| EditError::Encode("PNG metadata insertion failed".into()))?;
            }
        }
        OutputFormat::WebP => {
            let (data, color) = if opaque {
                (rgba_to_rgb(pixels), image_webp::ColorType::Rgb8)
            } else {
                (pixels, image_webp::ColorType::Rgba8)
            };
            let mut encoder = image_webp::WebPEncoder::new(&mut out);
            if let Some(icc) = icc {
                encoder.set_icc_profile(icc);
            }
            if let Some(exif) = &metadata.exif {
                encoder.set_exif_metadata(exif.clone());
            }
            if let Some(xmp) = &metadata.xmp {
                encoder.set_xmp_metadata(xmp.clone());
            }
            let expected = u64::from(width) * u64::from(height) * if opaque { 3 } else { 4 };
            if u64::try_from(data.len()).ok() != Some(expected) {
                // image-webp panics on a size mismatch; never let it get that far.
                return Err(EditError::Encode("buffer size mismatch".into()));
            }
            encoder
                .encode(&data, width, height, color)
                .map_err(|e| fail(&e))?;
        }
    }
    Ok(out)
}

/// Decides which ICC profile to embed, converting the (sRGB) pixels into it when needed:
/// the decoder converted the original's profile to sRGB, so converting back and embedding
/// the original profile keeps wide-gamut photos wide-gamut. A profile we can't convert
/// into (or a grey/CMYK one, which doesn't fit RGB pixels) is dropped: the file is then
/// plain sRGB, which is still correct.
fn output_profile(icc: Option<&[u8]>, pixels: &mut Vec<u8>) -> Option<Vec<u8>> {
    let icc = icc?;
    let profile = ColorProfile::new_from_slice(icc).ok()?;
    if profile.color_space != DataColorSpace::Rgb {
        return None;
    }
    if looks_like_srgb(&profile) {
        return Some(icc.to_vec());
    }
    let srgb = ColorProfile::new_srgb();
    let transform = srgb
        .create_transform_8bit(
            Layout::Rgba,
            &profile,
            Layout::Rgba,
            TransformOptions {
                prefer_fixed_point: false,
                ..TransformOptions::default()
            },
        )
        .ok()?;
    let mut out = vec![0u8; pixels.len()];
    match transform.transform(pixels, &mut out) {
        Ok(()) => {
            *pixels = out;
            Some(icc.to_vec())
        }
        Err(err) => {
            tracing::warn!(%err, "converting back to the original profile failed; saving as sRGB");
            None
        }
    }
}

/// Same test as the decoder uses (`kinora_decode::color`), so "sRGB-like" means the same
/// thing on the way in and out.
fn looks_like_srgb(profile: &ColorProfile) -> bool {
    let srgb = ColorProfile::new_srgb();
    let close = |a: moxcms::Xyzd, b: moxcms::Xyzd| {
        (a.x - b.x).abs() < 0.002 && (a.y - b.y).abs() < 0.002 && (a.z - b.z).abs() < 0.002
    };
    profile.is_matrix_shaper()
        && close(profile.red_colorant, srgb.red_colorant)
        && close(profile.green_colorant, srgb.green_colorant)
        && close(profile.blue_colorant, srgb.blue_colorant)
        && profile.red_trc == srgb.red_trc
}

/// RGBA → RGB in the same buffer (each write position is behind its read position).
fn rgba_to_rgb(mut pixels: Vec<u8>) -> Vec<u8> {
    let count = pixels.len() / 4;
    for i in 0..count {
        let (src, dst) = (i * 4, i * 3);
        pixels.copy_within(src..src + 3, dst);
    }
    pixels.truncate(count * 3);
    pixels.shrink_to_fit();
    pixels
}

/// Composites transparent pixels onto white (JPEG has no alpha).
fn flatten_onto_white(pixels: &mut [u8]) {
    for px in pixels.as_chunks_mut::<4>().0 {
        let a = u16::from(px[3]);
        if a == 255 {
            continue;
        }
        for c in px.iter_mut().take(3) {
            let v = (u16::from(*c) * a + 255 * (255 - a) + 127) / 255;
            *c = u8::try_from(v).unwrap_or(u8::MAX);
        }
        px[3] = 255;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(w: u32, h: u32, alpha: u8) -> RgbaImage {
        let pixels = (0..w * h)
            .flat_map(|i| [u8::try_from(i % 256).unwrap(), 128, 30, alpha])
            .collect();
        RgbaImage::new(w, h, pixels).unwrap()
    }

    fn decode(bytes: &[u8]) -> RgbaImage {
        kinora_decode::decode(&kinora_decode::Request::new(bytes))
            .unwrap()
            .image
    }

    #[test]
    fn png_and_webp_are_lossless() {
        for alpha in [255, 90] {
            let src = image(31, 17, alpha);
            for format in [OutputFormat::Png, OutputFormat::WebP] {
                let bytes = encode(src.clone(), format, &Metadata::default()).unwrap();
                assert_eq!(decode(&bytes), src, "{format:?} alpha {alpha}");
            }
        }
    }

    #[test]
    fn jpeg_round_trip_is_close() {
        let src = image(64, 64, 255);
        let bytes = encode(src.clone(), OutputFormat::JPEG, &Metadata::default()).unwrap();
        let back = decode(&bytes);
        assert_eq!((back.width, back.height), (64, 64));
        let max_err = src
            .pixels
            .iter()
            .zip(&back.pixels)
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap();
        assert!(max_err < 24, "{max_err}");
    }

    #[test]
    fn rgb_compaction_and_flattening() {
        assert_eq!(
            rgba_to_rgb(vec![1, 2, 3, 4, 5, 6, 7, 8]),
            vec![1, 2, 3, 5, 6, 7]
        );
        let mut px = vec![0, 0, 0, 0, 100, 100, 100, 255];
        flatten_onto_white(&mut px);
        assert_eq!(px, vec![255, 255, 255, 255, 100, 100, 100, 255]);
    }

    #[test]
    fn source_format_policy() {
        assert_eq!(
            OutputFormat::for_source(Format::Heif, false),
            OutputFormat::JPEG
        );
        assert_eq!(
            OutputFormat::for_source(Format::Avif, true),
            OutputFormat::Png
        );
        assert!(OutputFormat::WebP.matches(Format::WebP));
        assert!(!OutputFormat::JPEG.matches(Format::Heif));
    }
}
