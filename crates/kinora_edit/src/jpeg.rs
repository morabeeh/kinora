//! JPEG marker-segment surgery: read the metadata segments and swap the EXIF/XMP segments
//! while copying every other byte (including the compressed image data) unchanged. This is
//! what makes "rotate a JPEG" lossless: only the orientation tag changes.

/// APP1 signature of an EXIF segment.
pub(crate) const EXIF_SIG: &[u8] = b"Exif\0\0";
/// APP1 signature of an XMP segment.
pub(crate) const XMP_SIG: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
/// APP2 signature of an ICC profile chunk.
const ICC_SIG: &[u8] = b"ICC_PROFILE\0";

const APP0: u8 = 0xE0;
const APP1: u8 = 0xE1;
const APP2: u8 = 0xE2;
const SOS: u8 = 0xDA;
const EOI: u8 = 0xD9;

/// Largest payload of one segment (the length field counts itself).
pub(crate) const MAX_SEGMENT_DATA: usize = 65_533;

/// A parsed JPEG: the header segments and everything from the first scan onwards.
#[derive(Debug)]
pub(crate) struct Jpeg<'a> {
    segments: Vec<(u8, &'a [u8])>,
    tail: &'a [u8],
}

impl<'a> Jpeg<'a> {
    /// Splits the file into segments up to the first SOS. `None` if it isn't a JPEG.
    pub(crate) fn parse(bytes: &'a [u8]) -> Option<Self> {
        let mut rest = bytes.strip_prefix(&[0xFF, 0xD8])?;
        let mut segments = Vec::new();
        loop {
            let start = rest;
            rest = rest.strip_prefix(&[0xFF])?;
            while let Some(r) = rest.strip_prefix(&[0xFF]) {
                rest = r; // fill bytes
            }
            let (&marker, after) = rest.split_first()?;
            rest = after;
            match marker {
                SOS | EOI => {
                    return Some(Self {
                        segments,
                        tail: start,
                    });
                }
                0x01 | 0xD0..=0xD7 => segments.push((marker, &[][..])),
                _ => {
                    let (len, after) = rest.split_first_chunk::<2>()?;
                    let len = usize::from(u16::from_be_bytes(*len)).checked_sub(2)?;
                    let (data, after) = after.split_at_checked(len)?;
                    segments.push((marker, data));
                    rest = after;
                }
            }
        }
    }

    fn app(&self, marker: u8, signature: &'static [u8]) -> impl Iterator<Item = &'a [u8]> + '_ {
        self.segments
            .iter()
            .filter(move |(m, _)| *m == marker)
            .filter_map(move |(_, data)| data.strip_prefix(signature))
    }

    /// The EXIF block (TIFF bytes, without the `Exif\0\0` signature). With several EXIF
    /// segments the last one counts, as in the decoder (zune-jpeg) that showed the picture.
    pub(crate) fn exif(&self) -> Option<&'a [u8]> {
        self.app(APP1, EXIF_SIG).filter(|d| !d.is_empty()).last()
    }

    /// The XMP packet.
    pub(crate) fn xmp(&self) -> Option<&'a [u8]> {
        self.app(APP1, XMP_SIG).next()
    }

    /// The ICC profile, reassembled from its numbered APP2 chunks.
    pub(crate) fn icc(&self) -> Option<Vec<u8>> {
        let mut chunks: Vec<(u8, &[u8])> = self
            .app(APP2, ICC_SIG)
            .filter_map(|d| {
                let (&seq, rest) = d.split_first()?;
                let (_, data) = rest.split_first()?;
                Some((seq, data))
            })
            .collect();
        if chunks.is_empty() {
            return None;
        }
        chunks.sort_by_key(|(seq, _)| *seq);
        Some(
            chunks
                .into_iter()
                .flat_map(|(_, d)| d.iter().copied())
                .collect(),
        )
    }

    /// Rebuilds the file. `exif` / `xmp` set to `Some` replace the existing segment of
    /// that kind (or add one right after the JFIF header); `None` keeps what is there.
    /// Returns `None` when a new segment would be too large for JPEG.
    pub(crate) fn rebuild(&self, exif: Option<&[u8]>, xmp: Option<&[u8]>) -> Option<Vec<u8>> {
        let is_kind = |marker: u8, data: &[u8], sig: &[u8]| marker == APP1 && data.starts_with(sig);
        let mut out = Vec::with_capacity(self.tail.len() + 70_000);
        out.extend_from_slice(&[0xFF, 0xD8]);
        let mut inserted = false;
        let insert = |out: &mut Vec<u8>| -> Option<()> {
            if let Some(tiff) = exif {
                write_segment(out, APP1, &[EXIF_SIG, tiff])?;
            }
            if let Some(packet) = xmp {
                write_segment(out, APP1, &[XMP_SIG, packet])?;
            }
            Some(())
        };
        for &(marker, data) in &self.segments {
            if !inserted && marker != APP0 {
                insert(&mut out)?;
                inserted = true;
            }
            if (exif.is_some() && is_kind(marker, data, EXIF_SIG))
                || (xmp.is_some() && is_kind(marker, data, XMP_SIG))
            {
                continue;
            }
            write_segment(&mut out, marker, &[data])?;
        }
        if !inserted {
            insert(&mut out)?;
        }
        out.extend_from_slice(self.tail);
        Some(out)
    }
}

fn write_segment(out: &mut Vec<u8>, marker: u8, parts: &[&[u8]]) -> Option<()> {
    out.extend_from_slice(&[0xFF, marker]);
    if matches!(marker, 0x01 | 0xD0..=0xD7) {
        return Some(());
    }
    let len: usize = parts.iter().map(|p| p.len()).sum();
    if len > MAX_SEGMENT_DATA {
        return None;
    }
    out.extend_from_slice(&u16::try_from(len + 2).ok()?.to_be_bytes());
    for p in parts {
        out.extend_from_slice(p);
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiny_jpeg() -> Vec<u8> {
        let mut out = Vec::new();
        let img = image::RgbImage::from_pixel(8, 8, image::Rgb([200, 100, 50]));
        img.write_to(
            &mut std::io::Cursor::new(&mut out),
            image::ImageFormat::Jpeg,
        )
        .unwrap();
        out
    }

    #[test]
    fn rebuild_without_changes_is_byte_identical() {
        let src = tiny_jpeg();
        let jpeg = Jpeg::parse(&src).unwrap();
        assert_eq!(jpeg.rebuild(None, None).unwrap(), src);
    }

    #[test]
    fn exif_and_xmp_are_replaced_not_duplicated() {
        let src = tiny_jpeg();
        let once = Jpeg::parse(&src)
            .unwrap()
            .rebuild(Some(b"MM\0\x2aAAAA"), Some(b"<x/>"))
            .unwrap();
        let twice = Jpeg::parse(&once)
            .unwrap()
            .rebuild(Some(b"MM\0\x2aBBBB"), None)
            .unwrap();
        let parsed = Jpeg::parse(&twice).unwrap();
        assert_eq!(parsed.exif(), Some(&b"MM\0\x2aBBBB"[..]));
        assert_eq!(parsed.xmp(), Some(&b"<x/>"[..]));
        assert_eq!(parsed.app(APP1, EXIF_SIG).count(), 1);
        // Still decodes, and the image data is untouched.
        assert!(image::load_from_memory(&twice).is_ok());
        assert!(twice.ends_with(Jpeg::parse(&src).unwrap().tail));
    }

    #[test]
    fn the_last_exif_segment_counts_like_in_the_decoder() {
        let src = tiny_jpeg();
        let mut bytes = vec![0xFF, 0xD8];
        for tiff in [&b"MM\0\x2aFIRST"[..], b"MM\0\x2aLAST", b""] {
            write_segment(&mut bytes, APP1, &[EXIF_SIG, tiff]).unwrap();
        }
        bytes.extend_from_slice(&src[2..]);
        let jpeg = Jpeg::parse(&bytes).unwrap();
        assert_eq!(jpeg.exif(), Some(&b"MM\0\x2aLAST"[..]));
        // A rebuild with a new block replaces all of them.
        let one = Jpeg::parse(&jpeg.rebuild(Some(b"MM\0\x2aNEW"), None).unwrap())
            .unwrap()
            .app(APP1, EXIF_SIG)
            .count();
        assert_eq!(one, 1);
    }

    #[test]
    fn oversized_segment_is_refused() {
        let src = tiny_jpeg();
        let big = vec![0u8; MAX_SEGMENT_DATA];
        assert!(
            Jpeg::parse(&src)
                .unwrap()
                .rebuild(Some(&big), None)
                .is_none()
        );
    }

    #[test]
    fn icc_chunks_are_reassembled_in_order() {
        let mut bytes = vec![0xFF, 0xD8];
        for (seq, data) in [(2u8, &b"world"[..]), (1, &b"hello "[..])] {
            write_segment(&mut bytes, APP2, &[ICC_SIG, &[seq, 2], data]).unwrap();
        }
        bytes.extend_from_slice(&[0xFF, 0xD9]);
        assert_eq!(Jpeg::parse(&bytes).unwrap().icc().unwrap(), b"hello world");
    }

    proptest::proptest! {
        #[test]
        fn random_bytes_never_panic(data in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..300)) {
            let mut bytes = vec![0xFF, 0xD8];
            bytes.extend_from_slice(&data);
            if let Some(j) = Jpeg::parse(&bytes) {
                let _ = (j.exif(), j.xmp(), j.icc());
                let _ = j.rebuild(Some(b"x"), Some(b"y"));
            }
        }
    }
}
