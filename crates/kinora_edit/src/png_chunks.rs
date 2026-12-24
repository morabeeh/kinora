//! Adds an XMP packet to an encoded PNG (as the standard `iTXt` chunk with the keyword
//! `XML:com.adobe.xmp`); the `image` crate's PNG encoder writes ICC and EXIF itself but
//! has no XMP option.

const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// Inserts `xmp` before the first `IDAT` chunk. `None` if `png` isn't a valid PNG.
pub(crate) fn insert_xmp(png: &[u8], xmp: &[u8]) -> Option<Vec<u8>> {
    let mut data = b"XML:com.adobe.xmp\0".to_vec();
    // compression flag, compression method, empty language tag, empty translated keyword
    data.extend_from_slice(&[0, 0, 0, 0]);
    data.extend_from_slice(xmp);
    insert_before_idat(png, *b"iTXt", &data)
}

fn insert_before_idat(png: &[u8], kind: [u8; 4], data: &[u8]) -> Option<Vec<u8>> {
    let mut rest = png.strip_prefix(SIGNATURE)?;
    let mut offset = SIGNATURE.len();
    loop {
        let (len, after) = rest.split_first_chunk::<4>()?;
        let (chunk_kind, _) = after.split_first_chunk::<4>()?;
        if chunk_kind == b"IDAT" {
            break;
        }
        let total = usize::try_from(u32::from_be_bytes(*len))
            .ok()?
            .checked_add(12)?;
        rest = rest.get(total..)?;
        offset = offset.checked_add(total)?;
    }
    let mut out = Vec::with_capacity(png.len() + data.len() + 12);
    out.extend_from_slice(png.get(..offset)?);
    out.extend_from_slice(&u32::try_from(data.len()).ok()?.to_be_bytes());
    let crc_start = out.len();
    out.extend_from_slice(&kind);
    out.extend_from_slice(data);
    let crc = crc32(out.get(crc_start..)?);
    out.extend_from_slice(&crc.to_be_bytes());
    out.extend_from_slice(png.get(offset..)?);
    Some(out)
}

/// CRC-32 (ISO 3309 / PNG), bitwise: chunks are small, so no table is needed.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageDecoder;

    #[test]
    fn crc_matches_the_reference_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn inserted_xmp_is_read_back_by_the_decoder() {
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(3, 2, image::Rgba([1, 2, 3, 4]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let with = insert_xmp(&png, b"<x:xmpmeta>hi</x:xmpmeta>").unwrap();
        let mut decoder = image::codecs::png::PngDecoder::new(std::io::Cursor::new(&with)).unwrap();
        assert_eq!(
            decoder.xmp_metadata().unwrap().as_deref(),
            Some(&b"<x:xmpmeta>hi</x:xmpmeta>"[..])
        );
        assert!(image::load_from_memory(&with).is_ok());
        assert!(insert_xmp(b"not a png", b"x").is_none());
    }
}
