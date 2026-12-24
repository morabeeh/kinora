//! Full decode of any sniffed format (JPEG, PNG, GIF, WebP, AVIF, HEIF, JPEG XL, BMP, ICO,
//! TIFF, TGA, PNM, QOI, DDS, HDR, EXR, SVG) under a 64 MB buffer limit, with and without
//! a screen target (DCT-scaled JPEG path) and animation frames.
#![no_main]

use kinora_decode::{Request, decode};
use kinora_fuzz::{MAX_BYTES, pick};
use libfuzzer_sys::fuzz_target;

/// Extension hints: only TGA and SVGZ are sniffed by extension, the rest must be ignored.
const EXTENSIONS: [Option<&str>; 6] = [
    None,
    Some("tga"),
    Some("svgz"),
    Some("jpg"),
    Some("svg"),
    Some("heic"),
];

fuzz_target!(init: kinora_fuzz::init(), |data: &[u8]| {
    // Known, unfixable on our side: rav1d 1.1.0 aborts the process on any AV1 frame error
    // (fuzz/README.md "Findings"). CI sets this so the job stays useful for everything else.
    if kinora_fuzz::skip_avif() && kinora_decode::sniff(data, None) == Some(kinora_decode::Format::Avif) {
        return;
    }
    let choice = pick(data, 1);
    let ext = EXTENSIONS[usize::try_from(choice % 6).unwrap_or(0)];
    let target = match (choice >> 8) % 3 {
        0 => None,
        1 => Some((64, 48)),
        _ => Some((1920, 1080)),
    };
    let request = Request::new(data)
        .extension(ext)
        .target(target)
        .max_bytes(MAX_BYTES)
        .animation((choice >> 16) % 2 == 0);
    if let Ok(decoded) = decode(&request) {
        let img = &decoded.image;
        assert_eq!(img.pixels.len() as u64, u64::from(img.width) * u64::from(img.height) * 4);
        assert!(img.byte_size() <= MAX_BYTES, "{}x{} exceeds the limit", img.width, img.height);
        if let Some(frames) = &decoded.frames {
            assert!(frames.len() <= kinora_decode::MAX_ANIMATION_FRAMES);
            for f in frames {
                assert!(f.image.byte_size() <= MAX_BYTES);
            }
        }
    }
});
