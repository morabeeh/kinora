//! JPEG marker-segment surgery (`kinora_edit::jpeg`): parse, read EXIF/XMP/ICC, rebuild
//! with new EXIF/XMP. A rebuilt file must parse again and carry exactly the new blocks.
#![no_main]

use kinora_edit::fuzz_api::{jpeg_metadata, jpeg_rebuild};
use libfuzzer_sys::fuzz_target;

const EXIF: &[u8] = b"MM\0\x2a\0\0\0\x08\0\0\0\0\0\0";
const XMP: &[u8] = b"<x:xmpmeta><tiff:Orientation>1</tiff:Orientation></x:xmpmeta>";

fuzz_target!(init: kinora_fuzz::init(), |data: &[u8]| {
    let Some(_) = jpeg_metadata(data) else { return };
    if let Some(same) = jpeg_rebuild(data, None, None) {
        assert!(jpeg_metadata(&same).is_some(), "an unchanged rebuild must parse");
    }
    if let Some(new) = jpeg_rebuild(data, Some(EXIF), Some(XMP)) {
        let (exif, xmp, _) = jpeg_metadata(&new).expect("rebuilt JPEG must parse");
        assert_eq!(exif, Some(EXIF));
        assert_eq!(xmp, Some(XMP));
    }
});
