//! Content sniffing: the file's first bytes decide the format, the extension is only a
//! fallback for formats without magic bytes (TGA) or text formats (SVG).

/// Formats Kinora can decode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs, reason = "variant names are the format names")]
pub enum Format {
    Jpeg,
    Png,
    Gif,
    WebP,
    Avif,
    Heif,
    Jxl,
    Bmp,
    Ico,
    Tiff,
    Tga,
    Pnm,
    Qoi,
    Dds,
    Hdr,
    Exr,
    Svg,
}

impl Format {
    /// Short display name ("JPEG", "HEIF"…).
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Jpeg => "JPEG",
            Self::Png => "PNG",
            Self::Gif => "GIF",
            Self::WebP => "WebP",
            Self::Avif => "AVIF",
            Self::Heif => "HEIF",
            Self::Jxl => "JPEG XL",
            Self::Bmp => "BMP",
            Self::Ico => "ICO",
            Self::Tiff => "TIFF",
            Self::Tga => "TGA",
            Self::Pnm => "PNM",
            Self::Qoi => "QOI",
            Self::Dds => "DDS",
            Self::Hdr => "HDR",
            Self::Exr => "OpenEXR",
            Self::Svg => "SVG",
        }
    }
}

/// Detects the format from content, then from `extension`. `None` = unknown.
///
/// ```
/// use kinora_decode::{sniff, Format};
/// assert_eq!(sniff(b"\x89PNG\r\n\x1a\n....", Some("jpg")), Some(Format::Png));
/// assert_eq!(sniff(&[0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 0, 32, 8], Some("tga")), Some(Format::Tga));
/// ```
#[must_use]
pub fn sniff(bytes: &[u8], extension: Option<&str>) -> Option<Format> {
    by_content(bytes).or_else(|| by_extension(bytes, extension?))
}

fn by_content(bytes: &[u8]) -> Option<Format> {
    let at = |range: std::ops::Range<usize>| bytes.get(range).unwrap_or_default();
    let format = match bytes {
        [0xFF, 0xD8, 0xFF, ..] => Format::Jpeg,
        [0x89, b'P', b'N', b'G', ..] => Format::Png,
        [b'G', b'I', b'F', b'8', ..] => Format::Gif,
        [0xFF, 0x0A, ..] | [0, 0, 0, 0x0C, b'J', b'X', b'L', b' ', ..] => Format::Jxl,
        [b'B', b'M', ..] => Format::Bmp,
        [0, 0, 1 | 2, 0, ..] if is_ico(bytes) => Format::Ico,
        [b'I', b'I', 42, 0, ..] | [b'M', b'M', 0, 42, ..] => Format::Tiff,
        [b'q', b'o', b'i', b'f', ..] => Format::Qoi,
        [b'D', b'D', b'S', b' ', ..] => Format::Dds,
        [0x76, 0x2F, 0x31, 0x01, ..] => Format::Exr,
        [b'#', b'?', ..] => Format::Hdr,
        [b'P', b'1'..=b'7', ..] => Format::Pnm,
        _ if at(0..4) == b"RIFF" && at(8..12) == b"WEBP" => Format::WebP,
        _ if at(4..8) == b"ftyp" => match at(8..12) {
            b"avif" | b"avis" => Format::Avif,
            b"heic" | b"heix" | b"heim" | b"heis" | b"hevc" | b"hevx" | b"mif1" | b"msf1" => {
                // `mif1` is generic HEIF; AVIF files often use it with an `avif` compatible brand.
                if compatible_brands(bytes).any(|b| b == b"avif")
                    && !compatible_brands(bytes).any(|b| b == b"heic")
                {
                    Format::Avif
                } else {
                    Format::Heif
                }
            }
            _ => return None,
        },
        _ if looks_like_svg(bytes) => Format::Svg,
        _ => return None,
    };
    Some(format)
}

/// ICO/CUR: reserved 0, type 1 or 2, image count ≥ 1, and a sane first entry.
fn is_ico(bytes: &[u8]) -> bool {
    let count = bytes
        .get(4..6)
        .and_then(|c| <[u8; 2]>::try_from(c).ok())
        .map_or(0, u16::from_le_bytes);
    let reserved = bytes.get(9).copied().unwrap_or(1);
    count > 0 && count < 256 && reserved == 0
}

fn compatible_brands(bytes: &[u8]) -> impl Iterator<Item = &[u8; 4]> {
    let size = bytes
        .get(0..4)
        .and_then(|s| <[u8; 4]>::try_from(s).ok())
        .map_or(0, u32::from_be_bytes);
    let end = usize::try_from(size).unwrap_or(0).min(bytes.len());
    bytes
        .get(16..end)
        .unwrap_or_default()
        .as_chunks::<4>()
        .0
        .iter()
}

fn looks_like_svg(bytes: &[u8]) -> bool {
    // gzip (svgz) is handled by extension; plain SVG must mention <svg early on.
    let head = bytes.get(..bytes.len().min(4096)).unwrap_or_default();
    let text = String::from_utf8_lossy(head);
    let trimmed = text.trim_start_matches('\u{feff}').trim_start();
    (trimmed.starts_with("<?xml") || trimmed.starts_with("<svg") || trimmed.starts_with("<!--"))
        && text.contains("<svg")
}

fn by_extension(bytes: &[u8], extension: &str) -> Option<Format> {
    match extension.to_ascii_lowercase().as_str() {
        // TGA has no magic number; require a plausible header so random bytes aren't "TGA".
        "tga" if bytes.len() >= 18 && matches!(bytes.get(2), Some(1..=3 | 9..=11)) => {
            Some(Format::Tga)
        }
        "svgz" if bytes.starts_with(&[0x1F, 0x8B]) => Some(Format::Svg),
        _ => None,
    }
}

/// `false` when a WebP file's ICC, EXIF or XMP chunk claims more bytes than the file has.
///
/// `image-webp` allocates a metadata chunk's *claimed* size before reading it (up to 4 GB
/// for a 300-byte file; found by fuzzing): on Windows that commit can fail and abort the
/// process. Callers skip the metadata of such a file (the pixels may still decode).
/// Mirrors where image-webp looks: the top-level chunks, and the first two sub-chunks of
/// the first animation frame (`ANMF`), which it records under their own names.
#[must_use]
pub fn webp_metadata_in_bounds(bytes: &[u8]) -> bool {
    let len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    let header = |position: u64| {
        let at = usize::try_from(position).ok()?;
        let [k0, k1, k2, k3, s0, s1, s2, s3] = *bytes.get(at..)?.first_chunk::<8>()?;
        let size = u64::from(u32::from_le_bytes([s0, s1, s2, s3]));
        Some((
            [k0, k1, k2, k3],
            size,
            position.saturating_add(8).saturating_add(size),
        ))
    };
    let lies = |kind: [u8; 4], end: u64| end > len && matches!(&kind, b"ICCP" | b"EXIF" | b"XMP ");
    let mut first_frame = true;
    // Chunk headers start after `RIFF`, the size and `WEBP`; sizes are padded to even.
    let mut position: u64 = 12;
    while let Some((kind, size, end)) = header(position) {
        if lies(kind, end) {
            return false;
        }
        if &kind == b"ANMF" && first_frame {
            first_frame = false;
            // image-webp reads the second sub-chunk header from wherever its reader is (right
            // after the first header) rather than after the first sub-chunk's data, so
            // both places are checked.
            let first = position.saturating_add(8 + 16);
            if let Some((sub_kind, sub_size, sub_end)) = header(first) {
                let second = [
                    first.saturating_add(8),
                    sub_end.saturating_add(sub_size & 1),
                ];
                let seconds = second
                    .into_iter()
                    .filter_map(header)
                    .any(|(k, _, e)| lies(k, e));
                if lies(sub_kind, sub_end) || seconds {
                    return false;
                }
            }
        }
        position = end.saturating_add(size & 1);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magic_numbers() {
        assert_eq!(sniff(&[0xFF, 0xD8, 0xFF, 0xE0], None), Some(Format::Jpeg));
        assert_eq!(sniff(b"GIF89a", None), Some(Format::Gif));
        assert_eq!(sniff(b"RIFF\0\0\0\0WEBPVP8 ", None), Some(Format::WebP));
        assert_eq!(
            sniff(b"\0\0\0\x18ftypavif\0\0\0\0mif1", None),
            Some(Format::Avif)
        );
        assert_eq!(
            sniff(b"\0\0\0\x18ftypheic\0\0\0\0mif1", None),
            Some(Format::Heif)
        );
        assert_eq!(
            sniff(b"\0\0\0\x18ftypmif1\0\0\0\0avif", None),
            Some(Format::Avif)
        );
        assert_eq!(sniff(b"\0\0\0\x18ftypmp42\0\0\0\0isom", None), None);
        assert_eq!(sniff(b"qoif", None), Some(Format::Qoi));
        assert_eq!(sniff(b"P6\n1 1\n255\n", None), Some(Format::Pnm));
        assert_eq!(
            sniff(b"<?xml version=\"1.0\"?>\n<svg xmlns=", Some("txt")),
            Some(Format::Svg)
        );
    }

    #[test]
    fn webp_metadata_bounds() {
        let webp = |chunk: &[u8], size: u32| {
            let mut b = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0".to_vec();
            b.extend_from_slice(&[0; 10]);
            b.extend_from_slice(b"VP8 \x03\0\0\0abc\0");
            b.extend_from_slice(chunk);
            b.extend_from_slice(&size.to_le_bytes());
            b.extend_from_slice(b"MM\0\x2a");
            b
        };
        assert!(webp_metadata_in_bounds(&webp(b"EXIF", 4)));
        // The fuzzer's find: an EXIF chunk claiming 3.2 GB in a tiny file.
        assert!(!webp_metadata_in_bounds(&webp(b"EXIF", 3_203_137_876)));
        assert!(!webp_metadata_in_bounds(&webp(b"ICCP", 5)));
        assert!(!webp_metadata_in_bounds(&webp(b"XMP ", u32::MAX)));
        // A truncated image chunk alone is fine (the decoder reports that itself).
        assert!(webp_metadata_in_bounds(&webp(b"VP8L", u32::MAX)));
        assert!(webp_metadata_in_bounds(b"RIFF"));
        // Second fuzzer find: the lie hides in the first animation frame's sub-chunks.
        let mut anim = b"RIFF\x20\0\0\0WEBPVP8X\x0a\0\0\0".to_vec();
        anim.extend_from_slice(&[0; 10]);
        anim.extend_from_slice(b"ANMF\xb8\x01\0\0");
        anim.extend_from_slice(&[0; 16]);
        anim.extend_from_slice(b"XMP \x02\x56\xb7\xcf<x/>");
        assert!(!webp_metadata_in_bounds(&anim));
        let at = anim.len() - 12;
        anim[at..at + 4].copy_from_slice(b"VP8L");
        assert!(webp_metadata_in_bounds(&anim));
        // Third find: the lie sits right after the first sub-chunk *header*.
        let mut seq = b"RIFF\x20\0\0\0WEBPVP8X\x0a\0\0\0".to_vec();
        seq.extend_from_slice(&[0; 10]);
        seq.extend_from_slice(b"ANMF\xb8\x89\x47\x4e");
        seq.extend_from_slice(&[0; 16]);
        seq.extend_from_slice(b"\x04\x02\0\0\0\0\x17\0XMP 3y\x8e\xfe<x/>");
        assert!(!webp_metadata_in_bounds(&seq));
    }

    #[test]
    fn content_beats_extension() {
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\n", Some("jpg")), Some(Format::Png));
    }

    #[test]
    fn unknown_stays_unknown() {
        assert_eq!(sniff(b"hello world", Some("jpg")), None);
        assert_eq!(sniff(b"", None), None);
        assert_eq!(sniff(b"\0\0\x07\0", Some("tga")), None);
    }
}
