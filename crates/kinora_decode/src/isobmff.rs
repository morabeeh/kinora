//! Just enough ISO-BMFF / HEIF box parsing to read what avif-decode ignores: the primary
//! item's rotation (`irot`) and mirror (`imir`) properties, and whether the file is an
//! image sequence without a still image. Every read is bounds-checked; anything odd
//! means "no information", never an error.

use crate::Orientation;

/// One box: its 4-byte type and its payload (after the header).
struct Bx<'a> {
    kind: [u8; 4],
    body: &'a [u8],
}

fn be_u16(bytes: &[u8], at: usize) -> Option<u16> {
    bytes
        .get(at..at.checked_add(2)?)
        .and_then(|b| <[u8; 2]>::try_from(b).ok())
        .map(u16::from_be_bytes)
}

fn be_u32(bytes: &[u8], at: usize) -> Option<u32> {
    bytes
        .get(at..at.checked_add(4)?)
        .and_then(|b| <[u8; 4]>::try_from(b).ok())
        .map(u32::from_be_bytes)
}

fn be_u64(bytes: &[u8], at: usize) -> Option<u64> {
    bytes
        .get(at..at.checked_add(8)?)
        .and_then(|b| <[u8; 8]>::try_from(b).ok())
        .map(u64::from_be_bytes)
}

/// Iterates the boxes in `bytes`; stops at the first malformed header.
fn boxes(mut bytes: &[u8]) -> impl Iterator<Item = Bx<'_>> {
    std::iter::from_fn(move || {
        let size32 = be_u32(bytes, 0)?;
        let kind = <[u8; 4]>::try_from(bytes.get(4..8)?).ok()?;
        let (header, size) = match size32 {
            0 => (8, bytes.len()),
            1 => (16, usize::try_from(be_u64(bytes, 8)?).ok()?),
            n => (8, usize::try_from(n).ok()?),
        };
        if size < header {
            return None;
        }
        let body = bytes.get(header..size)?;
        bytes = bytes.get(size..).unwrap_or_default();
        Some(Bx { kind, body })
    })
}

fn child(bytes: &[u8], kind: [u8; 4]) -> Option<&[u8]> {
    boxes(bytes).find(|b| b.kind == kind).map(|b| b.body)
}

/// What the HEIF item properties say about the primary image.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct PrimaryInfo {
    /// The file has a `meta` box with a primary item (a still image).
    pub has_primary: bool,
    /// Rotation/mirror to apply, in property order (as [`Orientation`] steps).
    pub transforms: Vec<Orientation>,
    /// Size from the `ispe` property (before rotation), if present.
    pub size: Option<(u32, u32)>,
    /// ICC profile from a `colr` box of type `prof` / `rICC`.
    pub icc: Option<Vec<u8>>,
    /// `colr` type `nclx`: colour primaries and transfer characteristics (ITU-T H.273).
    pub nclx: Option<(u16, u16)>,
}

/// Reads the primary item's transformative properties. `None` if there is no `meta` box.
pub(crate) fn primary_info(file: &[u8]) -> Option<PrimaryInfo> {
    let meta = child(file, *b"meta")?;
    // `meta` is a FullBox: 4 bytes of version + flags before its children.
    let meta = meta.get(4..)?;
    let Some(pitm) = child(meta, *b"pitm") else {
        return Some(PrimaryInfo::default());
    };
    let primary = if pitm.first().copied()? == 0 {
        u32::from(be_u16(pitm, 4)?)
    } else {
        be_u32(pitm, 4)?
    };
    let mut info = PrimaryInfo {
        has_primary: true,
        ..PrimaryInfo::default()
    };
    let Some(iprp) = child(meta, *b"iprp") else {
        return Some(info);
    };
    let properties: Vec<Bx<'_>> = child(iprp, *b"ipco").map(|c| boxes(c).collect())?;
    for ipma in boxes(iprp).filter(|b| &b.kind == b"ipma") {
        for index in associations(ipma.body, primary).unwrap_or_default() {
            let Some(prop) = index.checked_sub(1).and_then(|i| properties.get(i)) else {
                continue;
            };
            let first = prop.body.first().copied();
            match (&prop.kind, first) {
                // irot: `angle` × 90° anti-clockwise.
                (b"irot", Some(angle)) => info.transforms.push(match angle & 3 {
                    1 => Orientation::Rotate270,
                    2 => Orientation::Rotate180,
                    3 => Orientation::Rotate90,
                    _ => Orientation::Normal,
                }),
                // imir: axis 0 = mirror top-to-bottom, 1 = left-to-right (libavif, Chrome).
                (b"imir", Some(axis)) => info.transforms.push(if axis & 1 == 0 {
                    Orientation::FlipV
                } else {
                    Orientation::FlipH
                }),
                (b"colr", Some(_)) => match prop.body.get(..4) {
                    Some(b"prof" | b"rICC") => {
                        info.icc = prop.body.get(4..).map(<[u8]>::to_vec);
                    }
                    Some(b"nclx") => info.nclx = be_u16(prop.body, 4).zip(be_u16(prop.body, 6)),
                    _ => {}
                },
                // ispe is a FullBox: version/flags, then width and height.
                (b"ispe", Some(_)) => {
                    info.size = be_u32(prop.body, 4).zip(be_u32(prop.body, 8));
                }
                _ => {}
            }
        }
    }
    Some(info)
}

/// The 1-based property indices associated with `item` in one `ipma` box.
fn associations(ipma: &[u8], item: u32) -> Option<Vec<usize>> {
    let version = ipma.first().copied()?;
    let flags = be_u32(ipma, 0)? & 0x00FF_FFFF;
    let count = be_u32(ipma, 4)?;
    let mut at = 8usize;
    for _ in 0..count {
        let id = if version < 1 {
            let id = u32::from(be_u16(ipma, at)?);
            at = at.checked_add(2)?;
            id
        } else {
            let id = be_u32(ipma, at)?;
            at = at.checked_add(4)?;
            id
        };
        let n = usize::from(*ipma.get(at)?);
        at = at.checked_add(1)?;
        let wide = flags & 1 == 1;
        let mut out = Vec::new();
        for _ in 0..n {
            let index = if wide {
                let v = be_u16(ipma, at)?;
                at = at.checked_add(2)?;
                usize::from(v & 0x7FFF)
            } else {
                let v = *ipma.get(at)?;
                at = at.checked_add(1)?;
                usize::from(v & 0x7F)
            };
            out.push(index);
        }
        if id == item {
            return Some(out);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bx(kind: [u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = u32::try_from(body.len() + 8)
            .unwrap()
            .to_be_bytes()
            .to_vec();
        out.extend_from_slice(&kind);
        out.extend_from_slice(body);
        out
    }

    fn file(props: &[([u8; 4], u8)], assoc: &[u8]) -> Vec<u8> {
        let ipco: Vec<u8> = props.iter().flat_map(|(k, v)| bx(*k, &[*v])).collect();
        let mut ipma = vec![
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            1,
            0,
            1,
            u8::try_from(assoc.len()).unwrap(),
        ];
        ipma.extend_from_slice(assoc);
        let iprp = [bx(*b"ipco", &ipco), bx(*b"ipma", &ipma)].concat();
        let meta = [
            vec![0, 0, 0, 0],
            bx(*b"pitm", &[0, 0, 0, 0, 0, 1]),
            bx(*b"iprp", &iprp),
        ]
        .concat();
        [bx(*b"ftyp", b"avif\0\0\0\0mif1"), bx(*b"meta", &meta)].concat()
    }

    #[test]
    fn reads_rotation_and_mirror_in_order() {
        let f = file(
            &[(*b"ispe", 0), (*b"irot", 1), (*b"imir", 1)],
            &[0x81, 2, 0x83],
        );
        let info = primary_info(&f).unwrap();
        assert!(info.has_primary);
        assert_eq!(
            info.transforms,
            [Orientation::Rotate270, Orientation::FlipH]
        );
        assert_eq!(
            info.size, None,
            "ispe body here is too short to hold a size"
        );
        let f = file(&[(*b"irot", 3), (*b"imir", 0)], &[1, 2]);
        assert_eq!(
            primary_info(&f).unwrap().transforms,
            [Orientation::Rotate90, Orientation::FlipV]
        );
    }

    #[test]
    fn reads_colour_boxes() {
        let ipco = [
            bx(*b"colr", b"nclx\0\x0c\0\x0d\0\x06\x80"),
            bx(*b"colr", b"profICCDATA"),
        ]
        .concat();
        let ipma = [0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 2, 1, 2];
        let iprp = [bx(*b"ipco", &ipco), bx(*b"ipma", &ipma)].concat();
        let meta = [
            vec![0, 0, 0, 0],
            bx(*b"pitm", &[0, 0, 0, 0, 0, 1]),
            bx(*b"iprp", &iprp),
        ]
        .concat();
        let f = [bx(*b"ftyp", b"avif\0\0\0\0mif1"), bx(*b"meta", &meta)].concat();
        let info = primary_info(&f).unwrap();
        assert_eq!(info.nclx, Some((12, 13)));
        assert_eq!(info.icc.as_deref(), Some(b"ICCDATA".as_slice()));
    }

    #[test]
    fn garbage_gives_nothing() {
        assert_eq!(primary_info(b""), None);
        assert_eq!(primary_info(&[0xFF; 64]), None);
        // Property index past the list, association count past the end.
        let f = file(&[(*b"irot", 1)], &[9]);
        assert_eq!(primary_info(&f).unwrap().transforms, []);
        let mut f = file(&[(*b"irot", 1)], &[1]);
        f.truncate(f.len() - 2);
        assert!(primary_info(&f).is_none_or(|i| i.transforms.is_empty()));
    }

    #[test]
    fn sequence_without_primary_item() {
        let meta = [vec![0, 0, 0, 0], bx(*b"hdlr", &[0; 20])].concat();
        let f = [bx(*b"ftyp", b"avis\0\0\0\0"), bx(*b"meta", &meta)].concat();
        assert!(!primary_info(&f).unwrap().has_primary);
    }
}
