//! Decode tests: every v1 format, EXIF orientations 1–8, scaled JPEG, animation, and

// Integration-test helpers are not `#[test]` functions, so clippy.toml's test exemptions
// do not reach them. A panic in test code is simply a test failure.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test code"
)]
//! hostile input (empty, random, truncated, decompression-bomb headers).

use std::io::Cursor;
use std::path::PathBuf;

use image::{ImageEncoder as _, Rgba};
use kinora_decode::{DecodeError, Format, Request, decode, sniff};
use proptest::prelude::*;

fn fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test_data/images")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// 96×64 gradient with a red 16×16 marker at the top-left (same as `source.png`).
fn source() -> image::RgbaImage {
    image::RgbaImage::from_fn(96, 64, |x, y| {
        if x < 16 && y < 16 {
            Rgba([255, 0, 0, 255])
        } else {
            Rgba([
                0,
                u8::try_from(x * 2).unwrap(),
                255 - u8::try_from(y * 3).unwrap(),
                255,
            ])
        }
    })
}

fn encode(format: image::ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    let img = image::DynamicImage::ImageRgba8(source());
    let img = if matches!(format, image::ImageFormat::Jpeg | image::ImageFormat::Pnm) {
        image::DynamicImage::ImageRgb8(img.to_rgb8())
    } else {
        img
    };
    img.write_to(&mut out, format).unwrap();
    out.into_inner()
}

fn is_red(px: &[u8]) -> bool {
    px[0] > 180 && px[1] < 90 && px[2] < 90
}

fn pixel(d: &kinora_decode::Decoded, x: u32, y: u32) -> [u8; 4] {
    let i = usize::try_from((y * d.image.width + x) * 4).unwrap();
    d.image.pixels[i..i + 4].try_into().unwrap()
}

fn assert_marker_top_left(d: &kinora_decode::Decoded) {
    assert_eq!((d.image.width, d.image.height), (96, 64), "{:?}", d.format);
    assert!(
        is_red(&pixel(d, 4, 4)),
        "{:?}: {:?}",
        d.format,
        pixel(d, 4, 4)
    );
    assert!(!is_red(&pixel(d, 80, 50)), "{:?}", d.format);
}

#[test]
fn committed_fixtures_decode() {
    for (name, format) in [
        ("source.png", Format::Png),
        ("photo.heic", Format::Heif),
        ("photo.avif", Format::Avif),
        ("photo.jxl", Format::Jxl),
    ] {
        let bytes = fixture(name);
        let d = decode(&Request::new(&bytes)).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(d.format, format);
        assert_marker_top_left(&d);
        assert!(!d.has_alpha && !d.is_reduced());
    }
}

#[test]
fn generated_formats_decode() {
    use image::ImageFormat as F;
    for (format, ext) in [
        (F::Png, "png"),
        (F::Jpeg, "jpg"),
        (F::Gif, "gif"),
        (F::Bmp, "bmp"),
        (F::Tiff, "tif"),
        (F::Tga, "tga"),
        (F::Qoi, "qoi"),
        (F::Pnm, "ppm"),
        (F::WebP, "webp"),
        (F::Ico, "ico"),
    ] {
        let bytes = encode(format);
        let d = decode(&Request::new(&bytes).extension(Some(ext)))
            .unwrap_or_else(|e| panic!("{ext}: {e}"));
        assert_marker_top_left(&d);
    }
}

#[test]
fn sixteen_bit_png() {
    let img = image::DynamicImage::ImageRgba8(source()).to_rgba16();
    let mut out = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba16(img)
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    let d = decode(&Request::new(out.get_ref())).unwrap();
    assert_marker_top_left(&d);
}

#[test]
fn hdr_and_exr_are_tone_mapped() {
    let img = image::Rgb32FImage::from_fn(8, 8, |x, _| {
        image::Rgb([f32::from(u8::try_from(x).unwrap()) * 4.0, 0.0, 0.0])
    });
    for format in [image::ImageFormat::Hdr, image::ImageFormat::OpenExr] {
        let mut out = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb32F(img.clone())
            .write_to(&mut out, format)
            .unwrap();
        let d = decode(&Request::new(out.get_ref())).unwrap_or_else(|e| panic!("{format:?}: {e}"));
        // Very bright (28.0) maps close to, but below, white; black stays black.
        assert_eq!(pixel(&d, 0, 0)[0], 0, "{format:?}");
        let bright = pixel(&d, 7, 0)[0];
        assert!((240..=255).contains(&bright), "{format:?}: {bright}");
        assert!(
            pixel(&d, 1, 0)[0] > 100,
            "{format:?}: mid-tones keep detail"
        );
    }
}

/// Inserts an EXIF APP1 segment with only the Orientation tag right after the SOI marker.
fn with_orientation(jpeg: &[u8], orientation: u16) -> Vec<u8> {
    let mut tiff = Vec::new();
    tiff.extend_from_slice(b"II*\0");
    tiff.extend_from_slice(&8u32.to_le_bytes()); // IFD0 offset
    tiff.extend_from_slice(&1u16.to_le_bytes()); // one entry
    tiff.extend_from_slice(&0x0112u16.to_le_bytes()); // Orientation
    tiff.extend_from_slice(&3u16.to_le_bytes()); // SHORT
    tiff.extend_from_slice(&1u32.to_le_bytes()); // count
    tiff.extend_from_slice(&orientation.to_le_bytes());
    tiff.extend_from_slice(&[0, 0]);
    tiff.extend_from_slice(&0u32.to_le_bytes()); // no next IFD
    let mut app1 = b"Exif\0\0".to_vec();
    app1.extend_from_slice(&tiff);
    let len = u16::try_from(app1.len() + 2).unwrap();
    let mut out = jpeg[..2].to_vec();
    out.extend_from_slice(&[0xFF, 0xE1]);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(&app1);
    out.extend_from_slice(&jpeg[2..]);
    out
}

#[test]
fn all_eight_exif_orientations() {
    let base = encode(image::ImageFormat::Jpeg);
    for orientation in 1..=8u16 {
        let bytes = with_orientation(&base, orientation);
        assert_eq!(
            kinora_decode::read_exif_summary(&bytes).orientation,
            kinora_decode::Orientation::from_exif(orientation.into())
        );
        // Both the full decoder and the scaled (jpeg-decoder) path must agree.
        for target in [None, Some((20, 20))] {
            let d = decode(&Request::new(&bytes).target(target)).unwrap();
            let (w, h) = (d.image.width, d.image.height);
            let swapped = orientation >= 5;
            assert_eq!(
                w > h,
                !swapped,
                "orientation {orientation} target {target:?}: {w}×{h}"
            );
            assert_eq!(d.full_size, if swapped { (64, 96) } else { (96, 64) });
            let (mx, my) = (w / 12, h / 12);
            let corner = match orientation {
                1 | 5 => (mx, my),
                2 | 6 => (w - 1 - mx, my),
                3 | 7 => (w - 1 - mx, h - 1 - my),
                _ => (mx, h - 1 - my),
            };
            assert!(
                is_red(&pixel(&d, corner.0, corner.1)),
                "orientation {orientation} target {target:?}: no red at {corner:?}"
            );
        }
    }
}

fn big_jpeg(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, y| {
        image::Rgb([
            u8::try_from(x % 256).unwrap(),
            u8::try_from(y % 256).unwrap(),
            128,
        ])
    });
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 80)
        .write_image(img.as_raw(), w, h, image::ExtendedColorType::Rgb8)
        .unwrap();
    out
}

#[test]
fn scaled_jpeg_decode_for_screen_target() {
    let bytes = big_jpeg(2000, 1500);
    let d = decode(&Request::new(&bytes).target(Some((400, 300)))).unwrap();
    assert_eq!((d.image.width, d.image.height), (500, 375)); // 1/4 scale covers 400×300
    assert_eq!(d.full_size, (2000, 1500));
    assert!(d.is_reduced());
    // Target close to full size: full decode.
    let d = decode(&Request::new(&bytes).target(Some((1900, 1400)))).unwrap();
    assert!(!d.is_reduced());
}

#[test]
fn huge_jpeg_is_reduced_to_fit_memory_limit() {
    let bytes = big_jpeg(2000, 1500);
    let d = decode(&Request::new(&bytes).max_bytes(2000 * 1500)).unwrap();
    assert!(d.is_reduced());
    assert!(d.image.byte_size() <= 2000 * 1500);
}

#[test]
fn animations() {
    for name in ["anim.webp", "anim.png"] {
        let bytes = fixture(name);
        let d = decode(&Request::new(&bytes)).unwrap();
        let frames = d
            .frames
            .as_ref()
            .unwrap_or_else(|| panic!("{name} not animated"));
        // FFmpeg's WebP muxer may merge near-identical frames, so WebP has 2 or 3.
        assert!(
            frames.len() >= 2 && frames.len() <= 3,
            "{name}: {}",
            frames.len()
        );
        assert!(frames.iter().all(|f| f.delay_ms >= 20));
        let still = decode(&Request::new(&bytes).animation(false)).unwrap();
        assert!(still.frames.is_none());
    }
    // Animated GIF generated in memory.
    let mut out = Vec::new();
    {
        let mut enc = image::codecs::gif::GifEncoder::new(&mut out);
        for i in 0..4u8 {
            let frame = image::RgbaImage::from_pixel(10, 10, Rgba([i * 60, 0, 0, 255]));
            enc.encode_frame(image::Frame::new(frame)).unwrap();
        }
    }
    let d = decode(&Request::new(&out)).unwrap();
    assert_eq!(d.frames.map(|f| f.len()), Some(4));
    // A still PNG is not "animated".
    assert!(
        decode(&Request::new(&fixture("source.png")))
            .unwrap()
            .frames
            .is_none()
    );
}

#[test]
fn svg_renders_to_target() {
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50"><rect width="50" height="50" fill="red"/></svg>"#;
    let d = decode(&Request::new(svg).target(Some((400, 400)))).unwrap();
    assert_eq!(d.format, Format::Svg);
    assert_eq!((d.image.width, d.image.height), (400, 200));
    assert!(is_red(&pixel(&d, 10, 10)));
    assert_eq!(pixel(&d, 390, 10)[3], 0, "unpainted area is transparent");
    assert!(d.has_alpha);
}

#[test]
fn hostile_input_is_an_error_not_a_crash() {
    assert_eq!(decode(&Request::new(b"")).unwrap_err(), DecodeError::Empty);
    assert_eq!(
        decode(&Request::new(b"just some text")).unwrap_err(),
        DecodeError::Unsupported
    );
    for name in [
        "truncated-photo.heic",
        "truncated-photo.avif",
        "truncated-photo.jxl",
    ] {
        let err = decode(&Request::new(&fixture(name))).unwrap_err();
        // `Panicked` is fine too: e.g. avif-parse hits a debug assertion, which we catch.
        assert!(
            matches!(err, DecodeError::Corrupt(_) | DecodeError::Panicked),
            "{name}: {err:?}"
        );
        assert!(err.user_message().len() > 10);
    }
    // Truncated animation: must terminate (the spike found an infinite loop here).
    let _ = decode(&Request::new(&fixture("truncated-anim.webp")));
    // Truncated JPEG / PNG / GIF: error or partial image, never a panic.
    for format in [
        image::ImageFormat::Jpeg,
        image::ImageFormat::Png,
        image::ImageFormat::Gif,
    ] {
        let bytes = encode(format);
        for cut in [10, bytes.len() / 3, bytes.len() / 2, bytes.len() - 5] {
            let _ = decode(&Request::new(&bytes[..cut]));
        }
    }
}

/// Every hand-made or fuzzer-found damaged file in `test_data/corrupt/` (Phase 8): an
/// error or a picture within the limit, never a panic, a hang or a huge allocation.
#[test]
fn corrupt_files_are_handled() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test_data/corrupt");
    let mut count = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        // `upstream/` holds inputs that crash a dependency we can't fix (fuzz/README.md).
        if path.is_dir() {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        let ext = path.extension().and_then(|e| e.to_str());
        for target in [None, Some((64, 48))] {
            let request = Request::new(&bytes)
                .extension(ext)
                .target(target)
                .max_bytes(64 << 20);
            if let Ok(d) = decode(&request) {
                assert!(d.image.byte_size() <= 64 << 20, "{}", path.display());
            }
        }
        let _ = kinora_decode::read_exif_summary(&bytes);
        let _ = kinora_decode::read_exif_details(&bytes);
        let _ = kinora_decode::embedded_thumbnail(&bytes);
        count += 1;
    }
    assert!(count >= 20, "only {count} files in {}", dir.display());
}

#[test]
fn webp_metadata_chunk_claiming_gigabytes_is_skipped() {
    // Fuzzer find: a 258-byte WebP whose EXIF chunk claims 3.2 GB; image-webp would
    // allocate that much before reading.
    let bytes = std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../test_data/corrupt/webp-exif-claims-3gb.webp"),
    )
    .unwrap();
    assert!(!kinora_decode::webp_metadata_in_bounds(&bytes));
    assert!(kinora_decode::webp_metadata_in_bounds(&fixture(
        "anim.webp"
    )));
    let _ = decode(&Request::new(&bytes));
}

#[test]
fn orientation_is_the_same_on_the_scaled_and_full_paths() {
    // Fuzzer find: an orientation entry with count 256 (garbage). The full decode (image
    // crate) ignores it; the scaled-JPEG path (kamadak-exif) must ignore it too.
    let bytes = std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../test_data/corrupt/jpeg-orientation-count-256.jpg"),
    )
    .unwrap();
    let full = decode(&Request::new(&bytes)).unwrap();
    let scaled = decode(&Request::new(&bytes).target(Some((40, 30)))).unwrap();
    assert!(scaled.is_reduced());
    assert_eq!(full.full_size, scaled.full_size);
    assert_eq!(full.full_size, (160, 120));
    assert_eq!(
        kinora_decode::read_exif_summary(&bytes).orientation,
        kinora_decode::Orientation::Normal
    );
    // An IFD0 whose "next IFD" points at itself: kamadak-exif rejects the whole block, the
    // `image` reader still finds orientation 6. Both decode paths must agree.
    let bytes = std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../test_data/corrupt/jpeg-exif-ifd-loop.jpg"),
    )
    .unwrap();
    let full = decode(&Request::new(&bytes)).unwrap();
    let scaled = decode(&Request::new(&bytes).target(Some((6, 8)))).unwrap();
    assert!(scaled.is_reduced());
    assert_eq!(full.full_size, (12, 16));
    assert_eq!(scaled.full_size, full.full_size);
    assert!(scaled.image.width < scaled.image.height);
}

#[test]
fn decompression_bomb_header_is_rejected_before_allocating() {
    // A valid PNG whose IHDR claims 100 000 × 100 000 pixels (40 GB of RGBA).
    let mut png = encode(image::ImageFormat::Png);
    png[16..20].copy_from_slice(&100_000u32.to_be_bytes());
    png[20..24].copy_from_slice(&100_000u32.to_be_bytes());
    let crc = crc32(&png[12..29]);
    png[29..33].copy_from_slice(&crc.to_be_bytes());
    let err = decode(&Request::new(&png)).unwrap_err();
    assert!(matches!(err, DecodeError::TooLarge { .. }), "{err:?}");
    // Same for JPEG via the SOF header (65 000 × 65 000).
    let mut jpeg = encode(image::ImageFormat::Jpeg);
    let sof = jpeg.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
    jpeg[sof + 5..sof + 7].copy_from_slice(&65_000u16.to_be_bytes());
    jpeg[sof + 7..sof + 9].copy_from_slice(&65_000u16.to_be_bytes());
    let result = decode(&Request::new(&jpeg).max_bytes(100_000_000));
    match result {
        Err(DecodeError::TooLarge { .. } | DecodeError::Corrupt(_)) => {}
        Ok(d) => assert!(
            d.image.byte_size() <= 100_000_000,
            "reduced decode within limit"
        ),
        Err(other) => panic!("{other:?}"),
    }
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

#[test]
fn sniffing_ignores_wrong_extension() {
    let png = encode(image::ImageFormat::Png);
    assert_eq!(sniff(&png, Some("jpg")), Some(Format::Png));
    let d = decode(&Request::new(&png).extension(Some("jpg"))).unwrap();
    assert_eq!(d.format, Format::Png);
}

#[test]
fn plain_jpeg_has_no_embedded_thumbnail() {
    assert!(kinora_decode::embedded_thumbnail(&encode(image::ImageFormat::Jpeg)).is_none());
    assert!(kinora_decode::embedded_thumbnail(b"garbage").is_none());
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 300, ..ProptestConfig::default() })]

    /// Fuzz-lite: valid magic numbers followed by random bytes never panic or hang.
    #[test]
    fn random_payloads_never_panic(
        prefix in prop::sample::select(vec![
            &b"\xFF\xD8\xFF"[..], b"\x89PNG\r\n\x1a\n", b"GIF89a", b"RIFF\0\0\0\0WEBPVP8 ",
            b"\0\0\0\x18ftypheic\0\0\0\0mif1", b"\0\0\0\x18ftypavif\0\0\0\0mif1", b"\xFF\x0A",
            b"BM", b"II*\0", b"qoif", b"P6\n", b"#?RADIANCE\n", b"<svg xmlns='http://www.w3.org/2000/svg'>",
        ]),
        tail in prop::collection::vec(any::<u8>(), 0..512),
    ) {
        let mut bytes = prefix.to_vec();
        bytes.extend_from_slice(&tail);
        let _ = decode(&Request::new(&bytes).max_bytes(64 * 1024 * 1024));
    }
}
