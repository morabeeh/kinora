//! In-place EXIF (TIFF) editing (`kinora_edit::tiff`): read/set orientation, prepare for
//! re-encode, and the XMP orientation rewrite. Input = raw TIFF block.
#![no_main]

use kinora_edit::fuzz_api::{
    tiff_orientation, tiff_prepare_for_reencode, tiff_set_orientation, xmp_set_orientation,
};
use libfuzzer_sys::fuzz_target;

fuzz_target!(init: kinora_fuzz::init(), |data: &[u8]| {
    let value = u16::try_from(kinora_fuzz::pick(data, 7) % 8 + 1).unwrap_or(1);
    let _ = tiff_orientation(data);
    if let Some(edited) = tiff_set_orientation(data, value) {
        assert_eq!(tiff_orientation(&edited), Some(value), "orientation not written");
        assert!(edited.len() <= data.len().saturating_add(2 + 12 * 65_536 + 4 + 1));
    }
    let _ = tiff_prepare_for_reencode(data, 123_456, 7);
    let out = xmp_set_orientation(data, value);
    assert!(out.len() <= data.len() + data.len() / 16 + 1);
});
