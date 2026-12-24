//! JPEG encoding for the wallpaper conversion (Phase 5). Phase 6's `kinora_edit` brings the
//! full, metadata-preserving encoders; this is only the "make a picture the desktop can
//! read" step, so metadata is not carried over.

/// Encodes an RGBA image as a JPEG (alpha dropped onto black, quality 1–100).
///
/// # Errors
/// The encoder failed (should not happen for valid buffers).
pub fn jpeg(image: &kinora_decode::RgbaImage, quality: u8) -> Result<Vec<u8>, image::ImageError> {
    let rgb: Vec<u8> = image
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[r, g, b, a]| {
            let over_black =
                |c: u8| u8::try_from(u16::from(c) * u16::from(a) / 255).unwrap_or(u8::MAX);
            [over_black(r), over_black(g), over_black(b)]
        })
        .collect();
    let mut out = Vec::new();
    let encoder =
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality.clamp(1, 100));
    image::ImageEncoder::write_image(
        encoder,
        &rgb,
        image.width,
        image.height,
        image::ExtendedColorType::Rgb8,
    )?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_a_small_image_that_decodes_again() {
        let image = kinora_decode::RgbaImage {
            width: 4,
            height: 2,
            pixels: [200_u8, 10, 10, 255].repeat(8),
        };
        let bytes = jpeg(&image, 90).unwrap();
        assert_eq!(bytes.get(..2), Some(&[0xFF, 0xD8][..]));
        let back = kinora_decode::decode(&kinora_decode::Request::new(&bytes)).unwrap();
        assert_eq!((back.image.width, back.image.height), (4, 2));
    }
}
