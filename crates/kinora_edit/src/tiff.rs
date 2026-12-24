//! Minimal in-place editing of an EXIF block (a TIFF structure): read/write the
//! orientation tag, unlink the embedded thumbnail, fix the pixel-size tags. Every other
//! byte stays as the camera wrote it, so maker notes and GPS data survive untouched.
//!
//! Layout reminder: header (`II`/`MM`, 42, offset of IFD0) → IFD = entry count (u16),
//! 12-byte entries (tag, type, count, value-or-offset), offset of the next IFD (u32).
//! Offsets count from the start of the TIFF block.

/// EXIF tag: orientation (IFD0, SHORT).
const ORIENTATION: u16 = 0x0112;
/// EXIF tag: pointer to the Exif sub-IFD (IFD0, LONG).
const EXIF_IFD: u16 = 0x8769;
/// EXIF tags: pixel width/height of the image (Exif IFD, SHORT or LONG).
const PIXEL_X: u16 = 0xA002;
const PIXEL_Y: u16 = 0xA003;

const TYPE_SHORT: u16 = 3;
const TYPE_LONG: u16 = 4;

/// Largest EXIF block we write (a JPEG APP1 segment holds 65 535 bytes, minus the length
/// field and the `Exif\0\0` signature).
pub(crate) const MAX_JPEG_EXIF: usize = 65_533 - 6;

/// A TIFF block being edited.
#[derive(Debug, Clone)]
pub(crate) struct Tiff {
    data: Vec<u8>,
    big_endian: bool,
}

impl Tiff {
    /// Parses the header; `None` if this isn't a TIFF block.
    pub(crate) fn parse(data: &[u8]) -> Option<Self> {
        let big_endian = match data.get(..2)? {
            b"MM" => true,
            b"II" => false,
            _ => return None,
        };
        let tiff = Self {
            data: data.to_vec(),
            big_endian,
        };
        (tiff.u16_at(2)? == 42).then_some(tiff)
    }

    /// A minimal EXIF block with only an orientation tag.
    pub(crate) fn with_only_orientation(value: u16) -> Vec<u8> {
        let mut data = b"MM\0\x2a\0\0\0\x08".to_vec();
        data.extend_from_slice(&1u16.to_be_bytes());
        data.extend_from_slice(&ORIENTATION.to_be_bytes());
        data.extend_from_slice(&TYPE_SHORT.to_be_bytes());
        data.extend_from_slice(&1u32.to_be_bytes());
        data.extend_from_slice(&value.to_be_bytes());
        data.extend_from_slice(&[0, 0]);
        data.extend_from_slice(&0u32.to_be_bytes());
        data
    }

    pub(crate) fn into_bytes(self) -> Vec<u8> {
        self.data
    }

    fn u16_at(&self, at: usize) -> Option<u16> {
        let b: [u8; 2] = self.data.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if self.big_endian {
            u16::from_be_bytes(b)
        } else {
            u16::from_le_bytes(b)
        })
    }

    fn u32_at(&self, at: usize) -> Option<u32> {
        let b: [u8; 4] = self.data.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if self.big_endian {
            u32::from_be_bytes(b)
        } else {
            u32::from_le_bytes(b)
        })
    }

    fn put_u16(&mut self, at: usize, value: u16) -> Option<()> {
        let bytes = if self.big_endian {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        };
        self.data
            .get_mut(at..at.checked_add(2)?)?
            .copy_from_slice(&bytes);
        Some(())
    }

    fn put_u32(&mut self, at: usize, value: u32) -> Option<()> {
        let bytes = if self.big_endian {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        };
        self.data
            .get_mut(at..at.checked_add(4)?)?
            .copy_from_slice(&bytes);
        Some(())
    }

    fn ifd0(&self) -> Option<usize> {
        usize::try_from(self.u32_at(4)?).ok()
    }

    /// Byte offsets of every entry in the IFD at `ifd`, and of its next-IFD pointer.
    fn entries(&self, ifd: usize) -> Option<(Vec<usize>, usize)> {
        let count = usize::from(self.u16_at(ifd)?);
        let first = ifd.checked_add(2)?;
        let next = first.checked_add(count.checked_mul(12)?)?;
        // The whole IFD must be inside the block.
        self.u32_at(next)?;
        Some(((0..count).map(|i| first + i * 12).collect(), next))
    }

    fn find(&self, ifd: usize, tag: u16) -> Option<usize> {
        self.entries(ifd)?
            .0
            .into_iter()
            .find(|&e| self.u16_at(e) == Some(tag))
    }

    /// The orientation value (1–8), if the tag is present and readable.
    ///
    /// Only a single SHORT counts, exactly as in the decoders that showed the picture (the
    /// `image` crate, and kamadak-exif in `kinora_decode`): a lossless rotation must start
    /// from the orientation the user saw (found by fuzzing, `test_data/corrupt/`).
    pub(crate) fn orientation(&self) -> Option<u16> {
        let entry = self.find(self.ifd0()?, ORIENTATION)?;
        let single_short = self.u16_at(entry + 2)? == TYPE_SHORT && self.u32_at(entry + 4)? == 1;
        if single_short {
            self.u16_at(entry + 8)
        } else {
            None
        }
    }

    /// Writes a single SHORT/LONG value into `entry` (inline: no offsets move).
    fn put_number(&mut self, entry: usize, value: u32) -> Option<()> {
        if let Ok(short) = u16::try_from(value) {
            self.put_u16(entry + 2, TYPE_SHORT)?;
            self.put_u32(entry + 4, 1)?;
            self.put_u32(entry + 8, 0)?;
            self.put_u16(entry + 8, short)
        } else {
            self.put_u16(entry + 2, TYPE_LONG)?;
            self.put_u32(entry + 4, 1)?;
            self.put_u32(entry + 8, value)
        }
    }

    /// Sets the orientation tag. When the tag is missing, a copy of IFD0 with the extra
    /// entry is appended at the end and the header is pointed at it: existing offsets stay
    /// valid because nothing before them moves.
    pub(crate) fn set_orientation(&mut self, value: u16) -> Option<()> {
        let ifd0 = self.ifd0()?;
        if let Some(entry) = self.find(ifd0, ORIENTATION) {
            return self.put_number(entry, u32::from(value));
        }
        let (entries, next) = self.entries(ifd0)?;
        let next_ifd = self.u32_at(next)?;
        let mut raw: Vec<[u8; 12]> = entries
            .iter()
            .map(|&e| self.data.get(e..e + 12)?.try_into().ok())
            .collect::<Option<_>>()?;
        let mut new_entry = [0u8; 12];
        let tag_type_count = if self.big_endian {
            [ORIENTATION.to_be_bytes(), TYPE_SHORT.to_be_bytes()].concat()
        } else {
            [ORIENTATION.to_le_bytes(), TYPE_SHORT.to_le_bytes()].concat()
        };
        new_entry.get_mut(..4)?.copy_from_slice(&tag_type_count);
        let one = if self.big_endian {
            1u32.to_be_bytes()
        } else {
            1u32.to_le_bytes()
        };
        new_entry.get_mut(4..8)?.copy_from_slice(&one);
        let v = if self.big_endian {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        };
        new_entry.get_mut(8..10)?.copy_from_slice(&v);
        // Entries must stay sorted by tag.
        let tag_of = |e: &[u8; 12]| {
            let b = [e[0], e[1]];
            if self.big_endian {
                u16::from_be_bytes(b)
            } else {
                u16::from_le_bytes(b)
            }
        };
        let at = raw.partition_point(|e| tag_of(e) < ORIENTATION);
        raw.insert(at, new_entry);

        if self.data.len() % 2 == 1 {
            self.data.push(0);
        }
        let new_ifd = u32::try_from(self.data.len()).ok()?;
        let count = u16::try_from(raw.len()).ok()?;
        let start = self.data.len();
        self.data.resize(start + 2 + raw.len() * 12 + 4, 0);
        self.put_u16(start, count)?;
        for (i, e) in raw.iter().enumerate() {
            let at = start + 2 + i * 12;
            self.data.get_mut(at..at + 12)?.copy_from_slice(e);
        }
        self.put_u32(start + 2 + raw.len() * 12, next_ifd)?;
        self.put_u32(4, new_ifd)
    }

    /// Prepares the block for a re-encoded image of `width × height` whose pixels are
    /// already upright: orientation → 1, the thumbnail (IFD1, now stale) is unlinked, and
    /// the Exif pixel-size tags are updated.
    pub(crate) fn prepare_for_reencode(&mut self, width: u32, height: u32) -> Option<()> {
        let ifd0 = self.ifd0()?;
        if let Some(entry) = self.find(ifd0, ORIENTATION) {
            self.put_number(entry, 1)?;
        }
        let (_, next) = self.entries(ifd0)?;
        self.put_u32(next, 0)?;
        if let Some(entry) = self.find(ifd0, EXIF_IFD)
            && let Some(exif) = self.u32_at(entry + 8).and_then(|v| usize::try_from(v).ok())
        {
            for (tag, value) in [(PIXEL_X, width), (PIXEL_Y, height)] {
                if let Some(e) = self.find(exif, tag) {
                    self.put_number(e, value)?;
                }
            }
        }
        Some(())
    }
}

/// Sets `tiff:Orientation` in an XMP packet (attribute or element form). Other bytes are
/// unchanged; a packet without the property is returned as is.
pub(crate) fn xmp_set_orientation(xmp: &[u8], value: u16) -> Vec<u8> {
    const KEY: &[u8] = b"tiff:Orientation";
    let digit = value.to_string().into_bytes();
    let mut out = Vec::with_capacity(xmp.len());
    let mut rest = xmp;
    while let Some(pos) = find(rest, KEY) {
        let (head, tail) = rest.split_at(pos + KEY.len());
        out.extend_from_slice(head);
        rest = tail;
        // Attribute: tiff:Orientation="6"   Element: <tiff:Orientation>6</...>
        let skip = match rest {
            [b'=', b'"' | b'\'', ..] => 2,
            [b'>', ..] => 1,
            _ => continue,
        };
        let (lead, after) = rest.split_at(skip);
        let digits = after.iter().take_while(|b| b.is_ascii_digit()).count();
        out.extend_from_slice(lead);
        rest = after;
        if digits > 0 {
            out.extend_from_slice(&digit);
            rest = after.get(digits..).unwrap_or_default();
        }
    }
    out.extend_from_slice(rest);
    out
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A little-endian EXIF block: IFD0 (`Make`, optional `Orientation`, Exif pointer) →
    /// IFD1 (a fake thumbnail pointer); Exif IFD (`PixelXDimension`, `PixelYDimension`).
    pub(crate) fn sample(orientation: Option<u16>) -> Vec<u8> {
        let mut entries: Vec<(u16, u16, u32, u32)> =
            vec![(0x010F, 2, 4, u32::from_le_bytes(*b"Cam\0"))];
        if let Some(o) = orientation {
            entries.push((ORIENTATION, TYPE_SHORT, 1, u32::from(o)));
        }
        let ifd0_len = 2 + 12 * (entries.len() + 1) + 4;
        let exif_at = 8 + ifd0_len;
        let exif_len = 2 + 12 * 2 + 4;
        let ifd1_at = exif_at + exif_len;
        entries.push((EXIF_IFD, TYPE_LONG, 1, u32::try_from(exif_at).unwrap()));
        let mut d = b"II\x2a\0\x08\0\0\0".to_vec();
        let ifd = |d: &mut Vec<u8>, entries: &[(u16, u16, u32, u32)], next: u32| {
            d.extend_from_slice(&u16::try_from(entries.len()).unwrap().to_le_bytes());
            for &(tag, ty, count, value) in entries {
                d.extend_from_slice(&tag.to_le_bytes());
                d.extend_from_slice(&ty.to_le_bytes());
                d.extend_from_slice(&count.to_le_bytes());
                d.extend_from_slice(&value.to_le_bytes());
            }
            d.extend_from_slice(&next.to_le_bytes());
        };
        ifd(&mut d, &entries, u32::try_from(ifd1_at).unwrap());
        ifd(
            &mut d,
            &[
                (PIXEL_X, TYPE_SHORT, 1, 4000),
                (PIXEL_Y, TYPE_LONG, 1, 3000),
            ],
            0,
        );
        ifd(&mut d, &[(0x0201, TYPE_LONG, 1, 0)], 0);
        d
    }

    fn read(data: &[u8]) -> exif::Exif {
        exif::Reader::new().read_raw(data.to_vec()).unwrap()
    }

    fn field(e: &exif::Exif, tag: exif::Tag) -> Option<u32> {
        e.get_field(tag, exif::In::PRIMARY)?.value.get_uint(0)
    }

    #[test]
    fn reads_and_patches_orientation_in_place() {
        let data = sample(Some(6));
        let mut t = Tiff::parse(&data).unwrap();
        assert_eq!(t.orientation(), Some(6));
        t.set_orientation(3).unwrap();
        let out = t.into_bytes();
        assert_eq!(out.len(), data.len());
        assert_eq!(field(&read(&out), exif::Tag::Orientation), Some(3));
        assert_eq!(field(&read(&out), exif::Tag::PixelXDimension), Some(4000));
    }

    #[test]
    fn adds_a_missing_orientation_tag() {
        let data = sample(None);
        let mut t = Tiff::parse(&data).unwrap();
        assert_eq!(t.orientation(), None);
        t.set_orientation(8).unwrap();
        let out = t.into_bytes();
        let e = read(&out);
        assert_eq!(field(&e, exif::Tag::Orientation), Some(8));
        // Everything else is still reachable.
        assert_eq!(field(&e, exif::Tag::PixelYDimension), Some(3000));
        assert!(e.get_field(exif::Tag::Make, exif::In::PRIMARY).is_some());
        assert!(
            e.get_field(exif::Tag::JPEGInterchangeFormat, exif::In::THUMBNAIL)
                .is_some()
        );
    }

    #[test]
    fn prepare_for_reencode_resets_and_unlinks_thumbnail() {
        let mut t = Tiff::parse(&sample(Some(6))).unwrap();
        t.prepare_for_reencode(70_000, 50).unwrap();
        let e = read(&t.into_bytes());
        assert_eq!(field(&e, exif::Tag::Orientation), Some(1));
        assert_eq!(field(&e, exif::Tag::PixelXDimension), Some(70_000));
        assert_eq!(field(&e, exif::Tag::PixelYDimension), Some(50));
        assert!(
            e.get_field(exif::Tag::JPEGInterchangeFormat, exif::In::THUMBNAIL)
                .is_none()
        );
    }

    #[test]
    fn minimal_block_is_valid() {
        let e = read(&Tiff::with_only_orientation(5));
        assert_eq!(field(&e, exif::Tag::Orientation), Some(5));
    }

    #[test]
    fn garbage_is_rejected_not_panicking() {
        assert!(Tiff::parse(b"").is_none());
        assert!(Tiff::parse(b"II\x2a\0").is_some_and(|t| t.orientation().is_none()));
        let mut bad = Tiff::parse(b"MM\0\x2a\xff\xff\xff\xff").unwrap();
        assert!(bad.set_orientation(1).is_none());
        assert!(bad.prepare_for_reencode(1, 1).is_none());
        // An IFD that claims more entries than there are bytes.
        let mut short = Tiff::parse(b"II\x2a\0\x08\0\0\0\xff\xff").unwrap();
        assert!(short.orientation().is_none());
        assert!(short.set_orientation(1).is_none());
    }

    #[test]
    fn orientation_must_be_one_short_like_the_decoders_read_it() {
        // Fuzzing found an orientation entry with count 256 (value at an offset past the
        // end): the decoders ignore it, so we must too, or a flip is saved as a transpose.
        let block = |ty: u16, count: u32| {
            let mut d = b"II\x2a\0\x08\0\0\0\x01\0".to_vec();
            d.extend_from_slice(&ORIENTATION.to_le_bytes());
            d.extend_from_slice(&ty.to_le_bytes());
            d.extend_from_slice(&count.to_le_bytes());
            d.extend_from_slice(&5u32.to_le_bytes());
            d.extend_from_slice(&0u32.to_le_bytes());
            d
        };
        let mut t = Tiff::parse(&block(TYPE_SHORT, 256)).unwrap();
        assert_eq!(t.orientation(), None);
        t.set_orientation(2).unwrap();
        assert_eq!(t.orientation(), Some(2));
        assert_eq!(
            field(&read(&t.into_bytes()), exif::Tag::Orientation),
            Some(2)
        );
        assert_eq!(
            Tiff::parse(&block(TYPE_LONG, 1)).unwrap().orientation(),
            None
        );
        assert_eq!(
            Tiff::parse(&block(TYPE_SHORT, 1)).unwrap().orientation(),
            Some(5)
        );
    }

    #[test]
    fn xmp_orientation_both_forms() {
        let attr = br#"<rdf:Description tiff:Orientation="6" tiff:Make="x"/>"#;
        assert_eq!(
            xmp_set_orientation(attr, 1),
            br#"<rdf:Description tiff:Orientation="1" tiff:Make="x"/>"#.to_vec()
        );
        let elem = b"<tiff:Orientation>8</tiff:Orientation>";
        assert_eq!(
            xmp_set_orientation(elem, 3),
            b"<tiff:Orientation>3</tiff:Orientation>".to_vec()
        );
        let none = b"<x:xmpmeta/>";
        assert_eq!(xmp_set_orientation(none, 1), none.to_vec());
    }

    proptest::proptest! {
        #[test]
        fn random_bytes_never_panic(data in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..200)) {
            let mut prefixed = b"II\x2a\0".to_vec();
            prefixed.extend_from_slice(&data);
            if let Some(mut t) = Tiff::parse(&prefixed) {
                let _ = t.orientation();
                let _ = t.clone().set_orientation(6);
                let _ = t.prepare_for_reencode(10, 10);
            }
            let _ = xmp_set_orientation(&data, 1);
        }
    }
}
