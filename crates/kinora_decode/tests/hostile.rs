//! Regression tests for the QA hostile-corpus findings (docs/qa/review-decode.md, DEC-xx).
//! Small fixtures live in `test_data/images/qa/` (made by `xtask/scripts/qa-corpus-images.sh`);
//! everything else is generated here.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test code"
)]

use std::io::Write as _;
use std::path::PathBuf;

use image::ImageEncoder as _;
use kinora_decode::{DecodeError, Decoded, Format, ReadProblem, Request, decode};

fn qa_fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test_data/images/qa")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn px(d: &Decoded, x: u32, y: u32) -> [u8; 4] {
    let i = usize::try_from((y * d.image.width + x) * 4).unwrap();
    d.image.pixels[i..i + 4].try_into().unwrap()
}

/// Colour names of the four quadrant centres (r g b w, ? = other).
fn quads(decoded: &Decoded) -> String {
    let (width, height) = (decoded.image.width, decoded.image.height);
    [(1, 1), (3, 1), (1, 3), (3, 3)]
        .iter()
        .map(|&(qx, qy)| {
            let [red, green, blue, _] = px(decoded, width * qx / 4, height * qy / 4);
            match (
                red > 160,
                green > 160,
                blue > 160,
                red < 90,
                green < 90,
                blue < 90,
            ) {
                (true, _, _, _, true, true) => 'r',
                (_, true, _, true, _, true) => 'g',
                (_, _, true, true, true, _) => 'b',
                (true, true, true, _, _, _) => 'w',
                _ => '?',
            }
        })
        .collect()
}

/// Runs `f` on a thread with the app workers' default 2 MiB stack.
fn on_worker_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap()
}

/// DEC-04: irot / imir were ignored (stored = inverse transform of the quadrant picture).
#[test]
fn avif_rotation_and_mirror_are_applied() {
    for name in ["avif-irot1.avif", "avif-imir0.avif"] {
        let d = decode(&Request::new(&qa_fixture(name))).unwrap();
        assert_eq!(quads(&d), "rgbw", "{name}");
        assert_eq!((d.image.width, d.image.height), (64, 48), "{name}");
    }
}

/// DEC-09: animated AVIF is "not supported yet", not "damaged".
#[test]
fn animated_avif_has_a_clear_message() {
    let err = decode(&Request::new(&qa_fixture("avif-animated.avif"))).unwrap_err();
    assert!(
        matches!(err, DecodeError::UnsupportedFeature { .. }),
        "{err:?}"
    );
    assert!(
        err.user_message().contains("animation"),
        "{}",
        err.user_message()
    );
}

/// DEC-14: arithmetic-coded JPEG is "not supported", not "damaged".
#[test]
fn arithmetic_jpeg_has_a_clear_message() {
    let err = decode(&Request::new(&qa_fixture("arithmetic.jpg"))).unwrap_err();
    assert!(
        matches!(&err, DecodeError::UnsupportedFeature { feature, .. } if feature.contains("arithmetic")),
        "{err:?}"
    );
}

fn svg_page(body: &str) -> Vec<u8> {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="64" height="48"><rect width="64" height="48" fill="red"/>{body}</svg>"#
    )
    .into_bytes()
}

/// DEC-01: 100 000 nested groups overflowed the stack (process abort).
#[test]
fn deeply_nested_svg_is_rejected_not_a_stack_overflow() {
    let deep = svg_page(&format!(
        "{}{}",
        "<g opacity=\"0.9\">".repeat(100_000),
        "</g>".repeat(100_000)
    ));
    let err = on_worker_stack(move || decode(&Request::new(&deep).extension(Some("svg"))));
    assert!(matches!(err, Err(DecodeError::Corrupt(_))), "{err:?}");
    // Just under the limit still renders on a worker stack (comments/CDATA don't count).
    let ok = svg_page(&format!(
        "<!-- <g><g><g> --><![CDATA[<g><g>]]>{}<rect width=\"9\" height=\"9\" fill=\"lime\"/>{}",
        "<g opacity=\"0.9\">".repeat(250),
        "</g>".repeat(250)
    ));
    let d = on_worker_stack(move || decode(&Request::new(&ok)).unwrap());
    assert_eq!(d.format, Format::Svg);
}

/// DEC-03: `<image href="/abs/file.svg">` read local files (and `/dev/zero` would never end).
#[test]
fn svg_never_reads_external_files() {
    let dir = std::env::temp_dir().join(format!("kinora-qa-svg-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let canary = dir.join("canary.svg");
    std::fs::write(
        &canary,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8" fill="lime"/></svg>"#,
    )
    .unwrap();
    let c = canary.display();
    for body in [
        format!(r#"<image href="{c}" width="64" height="48"/>"#),
        format!(r#"<image xlink:href="file://{c}" width="64" height="48"/>"#),
        r#"<image href="/dev/zero" width="64" height="48"/>"#.to_owned(),
        r#"<image href="canary.svg" width="64" height="48"/>"#.to_owned(),
    ] {
        let d = decode(&Request::new(&svg_page(&body))).unwrap();
        let [r, g, _, _] = px(&d, 32, 24);
        assert!(r > 200 && g < 50, "external image was loaded: {body}");
    }
    // An embedded data: URL SVG still renders.
    let inner = r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8" fill="lime"/></svg>"#;
    let data = format!(
        r#"<image href="data:image/svg+xml;utf8,{}" width="64" height="48"/>"#,
        inner
            .replace('"', "'")
            .replace('<', "%3C")
            .replace('>', "%3E")
    );
    let d = decode(&Request::new(&svg_page(&data))).unwrap();
    let [r, g, _, _] = px(&d, 32, 24);
    assert!(
        g > 200 && r < 50,
        "data: URL SVG should render: {:?}",
        px(&d, 32, 24)
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// DEC-05: the 8192 px cap was defeated by a 1e-3 scale floor (1e9 → "too large").
#[test]
fn absurd_svg_sizes_are_capped_not_refused() {
    let wide = br#"<svg xmlns="http://www.w3.org/2000/svg" width="1e9" height="1e6"><rect width="1e9" height="1e6" fill="red"/></svg>"#;
    let d = decode(&Request::new(wide)).unwrap();
    assert_eq!((d.image.width, d.image.height), (8192, 8));
    let vb = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1e30 1e29"><rect width="1e30" height="1e29" fill="red"/></svg>"#;
    let d = decode(&Request::new(vb)).unwrap();
    assert_eq!(d.image.width, 8192);
}

/// DEC-06: SVGZ inflation was unbounded (1 MB file → 1 GB in memory).
#[test]
fn svgz_bomb_is_capped() {
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(br#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"><!--"#)
        .unwrap();
    let spaces = vec![b' '; 1 << 20];
    for _ in 0..140 {
        gz.write_all(&spaces).unwrap();
    }
    gz.write_all(b"--></svg>").unwrap();
    let bytes = gz.finish().unwrap();
    let err = decode(&Request::new(&bytes).extension(Some("svgz"))).unwrap_err();
    assert!(matches!(err, DecodeError::Corrupt(_)), "{err:?}");
}

fn flat_jpeg(w: u32, h: u32) -> Vec<u8> {
    let img = image::GrayImage::from_pixel(w, h, image::Luma([128]));
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 50)
        .write_image(img.as_raw(), w, h, image::ExtendedColorType::L8)
        .unwrap();
    out
}

/// DEC-07: a JPEG a little over the memory budget was refused instead of decoded at 1/2.
#[test]
fn jpeg_slightly_over_budget_is_reduced() {
    let bytes = flat_jpeg(4000, 3000);
    // Full RGBA = 48 MB; budget 40 MB → 1/2 scale (12 MB).
    let d = decode(&Request::new(&bytes).max_bytes(40_000_000)).unwrap();
    assert_eq!((d.image.width, d.image.height), (2000, 1500));
    assert_eq!(d.full_size, (4000, 3000));
    // 5 MB budget: 1/2 (12 MB) does not fit, 1/4 (3 MB) does: no refusal.
    let d = decode(&Request::new(&bytes).max_bytes(5_000_000)).unwrap();
    assert_eq!((d.image.width, d.image.height), (1000, 750));
    // Budget below even 1/8 → a clear "too large".
    let err = decode(&Request::new(&bytes).max_bytes(100_000)).unwrap_err();
    assert_eq!(
        err,
        DecodeError::TooLarge {
            width: 4000,
            height: 3000
        }
    );
}

/// DEC-11: ICO with an RGB (not RGBA) PNG entry, or a 0 (= 256) size entry, was "damaged".
#[test]
fn ico_with_rgb_png_entry_decodes() {
    let img = image::RgbImage::from_pixel(32, 32, image::Rgb([255, 0, 0]));
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(img.as_raw(), 32, 32, image::ExtendedColorType::Rgb8)
        .unwrap();
    for side in [32u8, 0] {
        let mut ico = vec![0, 0, 1, 0, 1, 0, side, side, 0, 0, 1, 0, 32, 0];
        ico.extend_from_slice(&u32::try_from(png.len()).unwrap().to_le_bytes());
        ico.extend_from_slice(&22u32.to_le_bytes());
        ico.extend_from_slice(&png);
        let d = decode(&Request::new(&ico)).unwrap();
        assert_eq!((d.format, d.image.width), (Format::Ico, 32));
        assert_eq!(px(&d, 5, 5), [255, 0, 0, 255]);
    }
}

/// DEC-10: a PNG claiming more than the allocator limit said "(0 × 0 pixels)".
#[test]
fn too_large_without_a_size_has_no_zero_pixels_text() {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    png.extend_from_slice(&0x7FFF_FFFFu32.to_be_bytes());
    png.extend_from_slice(&0x7FFF_FFFFu32.to_be_bytes());
    png.extend_from_slice(&[8, 2, 0, 0, 0]);
    let crc = {
        let mut h = flate2::Crc::new();
        h.update(&png[12..29]);
        h.sum()
    };
    png.extend_from_slice(&crc.to_be_bytes());
    let err = decode(&Request::new(&png)).unwrap_err();
    assert!(!err.to_string().contains("0 × 0"), "{err}");
    assert!(
        !err.user_message().contains("0 × 0"),
        "{}",
        err.user_message()
    );
}

/// Orchestrator finding: unreadable files were reported as "damaged"; FIFOs blocked for ever.
#[test]
fn read_file_refuses_non_files() {
    let dir = std::env::temp_dir().join(format!("kinora-qa-read-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    assert_eq!(
        kinora_decode::read_file(&dir.join("missing.jpg")).unwrap_err(),
        DecodeError::Unreadable(ReadProblem::NotFound)
    );
    assert_eq!(
        kinora_decode::read_file(&dir).unwrap_err(),
        DecodeError::Unreadable(ReadProblem::IsDirectory)
    );
    #[cfg(unix)]
    {
        let fifo = dir.join("fifo.png");
        let made = std::process::Command::new("mkfifo").arg(&fifo).status();
        if made.is_ok_and(|s| s.success()) {
            // Would block for ever if it were opened.
            assert_eq!(
                kinora_decode::read_file(&fifo).unwrap_err(),
                DecodeError::Unreadable(ReadProblem::Other)
            );
        }
    }
    let file = dir.join("ok.bin");
    std::fs::write(&file, b"abc").unwrap();
    assert_eq!(kinora_decode::read_file(&file).unwrap(), b"abc");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// DEC-16: animation frames skipped the ICC conversion that the first (still) frame got.
#[test]
fn animation_frames_get_the_same_colour_conversion() {
    // 3 frames of sRGB (200, 100, 50) stored as Display P3 values (187, 105, 62) + P3 ICC.
    let decoded = decode(&Request::new(&qa_fixture("apng-icc-p3.png"))).unwrap();
    let frames = decoded.frames.as_ref().expect("animated");
    assert_eq!(frames.len(), 3);
    for frame in std::iter::once(&decoded.image).chain(frames.iter().map(|f| &f.image)) {
        let at = usize::try_from((8 * frame.width + 8) * 4).unwrap();
        let centre = &frame.pixels[at..at + 3];
        let close = centre
            .iter()
            .zip([200u8, 100, 50])
            .all(|(&got, want)| got.abs_diff(want) <= 3);
        assert!(close, "{centre:?}");
    }
}

/// A JPEG carrying `thumb` as its EXIF (IFD1) thumbnail.
fn with_exif_thumbnail(main: &[u8], thumb: &[u8]) -> Vec<u8> {
    // TIFF, little endian: IFD0 (1 entry: Orientation = 1) → IFD1 (offset + length).
    let mut tiff = b"II*\0\x08\0\0\0".to_vec();
    tiff.extend_from_slice(&[1, 0, 0x12, 0x01, 3, 0, 1, 0, 0, 0, 1, 0, 0, 0]);
    tiff.extend_from_slice(&26u32.to_le_bytes()); // next IFD
    tiff.extend_from_slice(&[2, 0]);
    tiff.extend_from_slice(&[0x01, 0x02, 4, 0, 1, 0, 0, 0]);
    tiff.extend_from_slice(&56u32.to_le_bytes()); // thumbnail offset
    tiff.extend_from_slice(&[0x02, 0x02, 4, 0, 1, 0, 0, 0]);
    tiff.extend_from_slice(&u32::try_from(thumb.len()).unwrap().to_le_bytes());
    tiff.extend_from_slice(&0u32.to_le_bytes());
    assert_eq!(tiff.len(), 56);
    tiff.extend_from_slice(thumb);
    let mut app1 = b"Exif\0\0".to_vec();
    app1.extend_from_slice(&tiff);
    let mut out = vec![0xFF, 0xD8, 0xFF, 0xE1];
    out.extend_from_slice(&u16::try_from(app1.len() + 2).unwrap().to_be_bytes());
    out.extend_from_slice(&app1);
    out.extend_from_slice(&main[2..]);
    out
}

/// DEC-25: the EXIF thumbnail was fully decoded before its "≤ 1024 px" check.
#[test]
fn huge_exif_thumbnail_is_not_decoded() {
    let main = flat_jpeg(64, 48);
    let small = flat_jpeg(160, 120);
    let ok = with_exif_thumbnail(&main, &small);
    let thumb = kinora_decode::embedded_thumbnail(&ok).expect("a 160×120 thumbnail");
    assert_eq!((thumb.width, thumb.height), (160, 120));
    // Same thumbnail, SOF patched to claim 11000 × 11000 (363 MB of RGB, under the 512 MB default limit of `image`).
    let mut huge = small.clone();
    let sof = huge.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
    huge[sof + 5..sof + 7].copy_from_slice(&11_000u16.to_be_bytes());
    huge[sof + 7..sof + 9].copy_from_slice(&11_000u16.to_be_bytes());
    let started = std::time::Instant::now();
    assert!(kinora_decode::embedded_thumbnail(&with_exif_thumbnail(&main, &huge)).is_none());
    assert!(
        started.elapsed() < std::time::Duration::from_millis(500),
        "{:?}",
        started.elapsed()
    );
}

/// DEC-21: the budget counted 4 B/px, but a 16-bit RGBA PNG needs 8 B/px first (+ 4 for
/// the result): a 16000² one allocated 3 GB under a 1.5 GB budget and the app aborted.
#[test]
fn sixteen_bit_peak_memory_is_counted() {
    let img = image::Rgba::<u16>([65535, 0, 0, 65535]);
    let buf = image::ImageBuffer::from_pixel(100, 100, img);
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba16(buf)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    // RGBA8 result 40 KB fits 50 KB, but 80 KB (16-bit) + 40 KB = 120 KB > 2 × 50 KB.
    let err = decode(&Request::new(&png).max_bytes(50_000)).unwrap_err();
    assert_eq!(
        err,
        DecodeError::TooLarge {
            width: 100,
            height: 100
        }
    );
    // With room for the peak it decodes as before.
    let d = decode(&Request::new(&png).max_bytes(60_000)).unwrap();
    assert_eq!(px(&d, 1, 1), [255, 0, 0, 255]);
}
