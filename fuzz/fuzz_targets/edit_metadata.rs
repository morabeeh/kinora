//! `kinora_edit::Metadata` reading for every format it handles (JPEG segments, PNG/WebP/
//! TIFF through the `image` decoders, HEIF/AVIF through kamadak-exif), then the metadata
//! update a re-encode does (orientation reset, thumbnail unlinked, pixel size).
//!
//! Differential check for JPEG: the orientation edit mode starts from (our own JPEG/TIFF
//! reader) must be the one the viewer showed (the `image` crate's reader, which both
//! `kinora_decode` JPEG paths use).
#![no_main]

use std::io::Cursor;

use image::ImageDecoder as _;
use kinora_decode::Format;
use kinora_edit::Metadata;
use libfuzzer_sys::fuzz_target;

fuzz_target!(init: kinora_fuzz::init(), |data: &[u8]| {
    let formats = [Format::Jpeg, Format::Png, Format::WebP, Format::Tiff, Format::Heif];
    let sniffed = kinora_decode::sniff(data, None);
    for format in formats.into_iter().filter(|f| sniffed.is_none_or(|s| s == *f || s == Format::Avif)) {
        let meta = Metadata::read(data, format);
        let ours = meta.orientation().to_exif();
        let re = meta.for_reencoded(4000, 3000);
        assert_eq!(re.icc, meta.icc);
        if let Some(exif) = &re.exif {
            assert_eq!(kinora_edit::fuzz_api::tiff_orientation(exif).unwrap_or(1), 1, "orientation not reset");
        }
        // Only where lossless rotation can happen: our segment parser accepted the file
        // (otherwise edit mode re-encodes the already-upright pixels).
        // and its EXIF is editable (else lossless rotation falls back to re-encoding too).
        let parsed = kinora_edit::fuzz_api::jpeg_metadata(data).is_some()
            && meta.exif.as_deref().is_none_or(|e| kinora_edit::fuzz_api::tiff_set_orientation(e, 1).is_some());
        if format == Format::Jpeg && sniffed == Some(Format::Jpeg) && parsed {
            let viewer = image::codecs::jpeg::JpegDecoder::new(Cursor::new(data))
                .ok()
                .and_then(|mut d| d.orientation().ok())
                .map(|o| u16::from(o.to_exif()));
            if let Some(viewer) = viewer {
                assert_eq!(ours, viewer, "edit and full-size viewer disagree on the orientation");
            }
        }
    }
});
