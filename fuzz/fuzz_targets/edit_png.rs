//! XMP insertion into an encoded PNG (`kinora_edit::png_chunks`). The result must still be
//! a PNG the `image` decoder can read the XMP back from.
#![no_main]

use kinora_edit::fuzz_api::png_insert_xmp;
use libfuzzer_sys::fuzz_target;

const XMP: &[u8] = b"<x:xmpmeta>fuzz</x:xmpmeta>";

fuzz_target!(init: kinora_fuzz::init(), |data: &[u8]| {
    if let Some(out) = png_insert_xmp(data, XMP) {
        assert!(out.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(out.len(), data.len() + 12 + 22 + XMP.len());
    }
});
