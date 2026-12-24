//! Reading the metadata blocks we carry over to saved files: EXIF (raw TIFF bytes), XMP
//! (raw packet) and the ICC colour profile.

use std::io::Cursor;

use image::ImageDecoder;
use kinora_decode::Format;

use crate::jpeg::{EXIF_SIG, Jpeg};
use crate::orient::Orient;
use crate::tiff::{Tiff, xmp_set_orientation};

/// The metadata blocks of an image, as raw bytes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Metadata {
    /// EXIF as a TIFF block (starts with `II`/`MM`).
    pub exif: Option<Vec<u8>>,
    /// The XMP packet (UTF-8 XML).
    pub xmp: Option<Vec<u8>>,
    /// The ICC colour profile.
    pub icc: Option<Vec<u8>>,
}

impl Metadata {
    /// Reads the metadata of a file in `format`. Missing or unreadable blocks are `None`
    /// (never an error: a file with broken metadata can still be edited).
    ///
    /// Coverage: JPEG, PNG and WebP: all three. HEIF/AVIF: EXIF only (their pixels are
    /// already converted to sRGB by the decoder, so no profile is needed). TIFF: ICC and
    /// XMP (TIFF's EXIF is the file structure itself and isn't copied).
    #[must_use]
    pub fn read(bytes: &[u8], format: Format) -> Self {
        let mut meta = match format {
            Format::Jpeg => Jpeg::parse(bytes).map_or_else(Self::default, |j| Self {
                exif: j.exif().map(<[u8]>::to_vec),
                xmp: j.xmp().map(<[u8]>::to_vec),
                icc: j.icc(),
            }),
            Format::Png => image::codecs::png::PngDecoder::new(Cursor::new(bytes))
                .map_or_else(|_| Self::default(), from_decoder),
            // A chunk that lies about its size would be allocated at that size.
            Format::WebP if !kinora_decode::webp_metadata_in_bounds(bytes) => Self::default(),
            Format::WebP => image::codecs::webp::WebPDecoder::new(Cursor::new(bytes))
                .map_or_else(|_| Self::default(), from_decoder),
            Format::Tiff => image::codecs::tiff::TiffDecoder::new(Cursor::new(bytes)).map_or_else(
                |_| Self::default(),
                |d| Self {
                    exif: None,
                    ..from_decoder(d)
                },
            ),
            Format::Heif | Format::Avif => Self {
                exif: exif::Reader::new()
                    .read_from_container(&mut Cursor::new(bytes))
                    .ok()
                    .map(|e| e.buf().to_vec()),
                ..Self::default()
            },
            _ => Self::default(),
        };
        // Some writers keep the APP1 signature in PNG/WebP EXIF chunks.
        if let Some(exif) = &mut meta.exif
            && let Some(stripped) = exif.strip_prefix(EXIF_SIG)
        {
            *exif = stripped.to_vec();
        }
        meta.exif = meta.exif.filter(|e| Tiff::parse(e).is_some());
        meta.xmp = meta.xmp.filter(|x| !x.is_empty());
        meta.icc = meta.icc.filter(|x| !x.is_empty());
        meta
    }

    /// The EXIF orientation of the stored pixels (what the decoder already applied).
    #[must_use]
    pub fn orientation(&self) -> Orient {
        self.exif
            .as_deref()
            .and_then(Tiff::parse)
            .and_then(|t| t.orientation())
            .map_or(Orient::IDENTITY, Orient::from_exif)
    }

    /// The metadata for a re-encoded `width × height` image whose pixels are upright:
    /// orientation reset to 1 (EXIF and XMP), stale thumbnail dropped, pixel size updated.
    /// An EXIF block we can't edit safely is dropped rather than copied wrong.
    #[must_use]
    pub fn for_reencoded(&self, width: u32, height: u32) -> Self {
        let exif = self.exif.as_deref().and_then(|e| {
            let mut tiff = Tiff::parse(e)?;
            tiff.prepare_for_reencode(width, height)?;
            Some(tiff.into_bytes())
        });
        if self.exif.is_some() && exif.is_none() {
            tracing::warn!("dropping an EXIF block that couldn't be updated");
        }
        Self {
            exif,
            xmp: self.xmp.as_deref().map(|x| xmp_set_orientation(x, 1)),
            icc: self.icc.clone(),
        }
    }
}

fn from_decoder(mut decoder: impl ImageDecoder) -> Metadata {
    Metadata {
        exif: decoder.exif_metadata().ok().flatten(),
        xmp: decoder.xmp_metadata().ok().flatten(),
        icc: decoder.icc_profile().ok().flatten(),
    }
}
