//! End-to-end tests of saving: round trips, metadata preservation, lossless JPEG
//! rotation, and "an interrupted save never damages the original".

use std::fs;
use std::path::{Path, PathBuf};

use image::ImageEncoder;
use proptest::prelude::*;

use crate::adjust::Adjustment;
use crate::geometry::CropRect;
use crate::jpeg::Jpeg;
use crate::save::{SaveMethod, Source, copy_path, export, save, write_atomic, write_atomic_with};
use crate::stack::{EditState, Op};
use crate::{CancelToken, EditError, Metadata, Orient, OutputFormat, RenderOptions};

const XMP: &[u8] = br#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF><rdf:Description tiff:Orientation="6" dc:creator="Kinora test"/></rdf:RDF></x:xmpmeta>"#;

/// A scratch folder, deleted when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("kinora-edit-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(&self.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn gradient(w: u32, h: u32) -> image::RgbImage {
    image::RgbImage::from_fn(w, h, |x, y| {
        let c = |v: u32| u8::try_from(v % 256).unwrap();
        image::Rgb([c(x * 4), c(y * 5), c(x * 2 + y * 3)])
    })
}

/// A camera-like JPEG: EXIF (orientation 6, Make, pixel size, thumbnail IFD), XMP and a
/// Display P3 ICC profile.
fn camera_jpeg() -> Vec<u8> {
    let img = gradient(64, 48);
    let mut out = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 95);
    encoder
        .set_icc_profile(moxcms::ColorProfile::new_display_p3().encode().unwrap())
        .unwrap();
    encoder
        .set_exif_metadata(crate::tiff::tests::sample(Some(6)))
        .unwrap();
    encoder
        .write_image(img.as_raw(), 64, 48, image::ExtendedColorType::Rgb8)
        .unwrap();
    Jpeg::parse(&out).unwrap().rebuild(None, Some(XMP)).unwrap()
}

fn decode(bytes: &[u8]) -> kinora_decode::RgbaImage {
    kinora_decode::decode(&kinora_decode::Request::new(bytes))
        .unwrap()
        .image
}

fn exif_field(bytes: &[u8], tag: exif::Tag, ifd: exif::In) -> Option<u32> {
    let e = exif::Reader::new()
        .read_from_container(&mut std::io::Cursor::new(bytes))
        .ok()?;
    e.get_field(tag, ifd)?.value.get_uint(0)
}

fn export_simple(source: &Source, state: &EditState, format: OutputFormat) -> crate::Export {
    export(
        source,
        state,
        format,
        RenderOptions::default(),
        &CancelToken::new(),
        &|_| {},
    )
    .unwrap()
}

fn save_simple(
    source: &Source,
    state: &EditState,
    target: &Path,
    format: OutputFormat,
) -> Result<SaveMethod, EditError> {
    save(
        source,
        state,
        target,
        format,
        RenderOptions::default(),
        &CancelToken::new(),
        &|_| {},
    )
}

#[test]
fn jpeg_rotation_is_lossless_and_updates_orientation() {
    let dir = Scratch::new("lossless");
    let original = camera_jpeg();
    let path = dir.file("photo.jpg", &original);
    let source = Source::open(&path, u64::MAX).unwrap();
    assert_eq!(source.metadata().orientation(), Orient::from_exif(6));
    // Orientation 6 means "rotate 90° clockwise": the decoder shows it as 48 × 64.
    assert_eq!((source.image().width, source.image().height), (48, 64));

    let state = EditState::default().with(Op::RotateRight);
    let method = save_simple(&source, &state, &path, OutputFormat::JPEG).unwrap();
    assert_eq!(method, SaveMethod::LosslessJpeg);
    let saved = fs::read(&path).unwrap();

    // Compressed image data copied byte for byte.
    let tail = |b: &[u8]| {
        let start = b.windows(2).position(|w| w == [0xFF, 0xDA]).unwrap();
        b[start..].to_vec()
    };
    assert_eq!(tail(&saved), tail(&original));
    // 90° (file) + 90° (edit) = 180° = EXIF 3, in EXIF and XMP; everything else kept.
    assert_eq!(
        exif_field(&saved, exif::Tag::Orientation, exif::In::PRIMARY),
        Some(3)
    );
    let jpeg = Jpeg::parse(&saved).unwrap();
    let xmp = String::from_utf8(jpeg.xmp().unwrap().to_vec()).unwrap();
    assert!(xmp.contains(r#"tiff:Orientation="3""#) && xmp.contains("Kinora test"));
    assert_eq!(jpeg.icc(), Jpeg::parse(&original).unwrap().icc());
    // Shows exactly the rotated picture.
    assert_eq!(
        decode(&saved),
        Orient::ROTATE_RIGHT.apply(decode(&original))
    );
    assert_eq!(dir.names(), ["photo.jpg"]);
}

#[test]
fn jpeg_without_exif_gets_an_orientation_tag() {
    let mut plain = Vec::new();
    gradient(20, 10)
        .write_to(
            &mut std::io::Cursor::new(&mut plain),
            image::ImageFormat::Jpeg,
        )
        .unwrap();
    let source = Source::from_bytes(Path::new("plain.jpg"), plain.clone(), u64::MAX).unwrap();
    let state = EditState::default().with(Op::FlipHorizontal);
    let out = export_simple(&source, &state, OutputFormat::JPEG);
    assert_eq!(out.method, SaveMethod::LosslessJpeg);
    assert_eq!(
        exif_field(&out.bytes, exif::Tag::Orientation, exif::In::PRIMARY),
        Some(2)
    );
    assert_eq!(
        decode(&out.bytes),
        Orient::FLIP_HORIZONTAL.apply(decode(&plain))
    );
}

#[test]
fn reencoded_jpeg_keeps_metadata_and_resets_orientation() {
    let original = camera_jpeg();
    let source = Source::from_bytes(Path::new("photo.jpg"), original.clone(), u64::MAX).unwrap();
    let state = EditState::default()
        .with(Op::Crop(CropRect::new(0.0, 0.0, 0.5, 0.5)))
        .with(Op::Adjust(Adjustment::Exposure, 10.0));
    let out = export_simple(&source, &state, OutputFormat::JPEG);
    assert_eq!(out.method, SaveMethod::Reencoded);
    let b = &out.bytes;
    assert_eq!(
        exif_field(b, exif::Tag::Orientation, exif::In::PRIMARY),
        Some(1)
    );
    assert_eq!(
        exif_field(b, exif::Tag::PixelXDimension, exif::In::PRIMARY),
        Some(24)
    );
    assert_eq!(
        exif_field(b, exif::Tag::PixelYDimension, exif::In::PRIMARY),
        Some(32)
    );
    assert!(exif_field(b, exif::Tag::JPEGInterchangeFormat, exif::In::THUMBNAIL).is_none());
    let make = exif::Reader::new()
        .read_from_container(&mut std::io::Cursor::new(b))
        .unwrap()
        .get_field(exif::Tag::Make, exif::In::PRIMARY)
        .map(|f| f.display_value().to_string());
    assert_eq!(make.as_deref(), Some("\"Cam\""));
    let jpeg = Jpeg::parse(b).unwrap();
    let xmp = String::from_utf8(jpeg.xmp().unwrap().to_vec()).unwrap();
    assert!(xmp.contains(r#"tiff:Orientation="1""#) && xmp.contains("Kinora test"));
    // The wide-gamut profile is kept, and the pixels were converted back into it.
    assert_eq!(jpeg.icc(), Jpeg::parse(&original).unwrap().icc());
    let back = decode(b);
    assert_eq!((back.width, back.height), (24, 32));
}

#[test]
fn colours_survive_the_profile_round_trip() {
    let original = camera_jpeg();
    let source = Source::from_bytes(Path::new("p3.jpg"), original.clone(), u64::MAX).unwrap();
    // A crop of the whole frame minus nothing forces a re-encode without changing pixels.
    let state = EditState::default().with(Op::Adjust(Adjustment::Warmth, 0.01));
    let out = export_simple(&source, &state, OutputFormat::Png);
    let (a, b) = (decode(&original), decode(&out.bytes));
    // Colours outside sRGB were clipped by the decoder (it edits in sRGB), so compare
    // only the in-gamut ones; those must come back within rounding.
    let worst = a
        .pixels
        .chunks(4)
        .zip(b.pixels.chunks(4))
        .filter(|(x, _)| x[..3].iter().all(|v| (3..=252).contains(v)))
        .flat_map(|(x, y)| x.iter().zip(y).map(|(p, q)| p.abs_diff(*q)))
        .max()
        .unwrap();
    assert!(worst <= 3, "P3 → sRGB → P3 → sRGB drifted by {worst}");
    let meta = Metadata::read(&out.bytes, kinora_decode::Format::Png);
    assert!(meta.icc.is_some() && meta.exif.is_some() && meta.xmp.is_some());
}

#[test]
fn png_and_webp_round_trip_with_metadata() {
    for (format, kind) in [
        (OutputFormat::Png, kinora_decode::Format::Png),
        (OutputFormat::WebP, kinora_decode::Format::WebP),
    ] {
        let source = Source::from_bytes(Path::new("photo.jpg"), camera_jpeg(), u64::MAX).unwrap();
        let out = export_simple(&source, &EditState::default(), format);
        assert_eq!(out.method, SaveMethod::Reencoded);
        let meta = Metadata::read(&out.bytes, kind);
        assert_eq!(meta.orientation(), Orient::IDENTITY, "{format:?}");
        assert!(
            meta.exif.is_some() && meta.xmp.is_some() && meta.icc.is_some(),
            "{format:?}"
        );
        // Saved again from the copy: only 8-bit rounding of the sRGB ↔ P3 conversion. It is
        // tiny on average; the worst case is a dark channel next to a saturated one (e.g.
        // sRGB [13, 236, 138]), where one 8-bit P3 step moves the dark channel a few levels.
        let copy = Source::from_bytes(Path::new("copy"), out.bytes.clone(), u64::MAX).unwrap();
        let again = export_simple(&copy, &EditState::default(), format);
        let (a, b) = (decode(&again.bytes), decode(&out.bytes));
        let diffs: Vec<u8> = a
            .pixels
            .iter()
            .zip(&b.pixels)
            .map(|(x, y)| x.abs_diff(*y))
            .collect();
        let worst = diffs.iter().copied().max().unwrap();
        let mean = diffs.iter().map(|&d| f64::from(d)).sum::<f64>()
            / f64::from(u32::try_from(diffs.len()).unwrap());
        assert!(
            worst <= 8 && mean < 0.5,
            "{format:?}: worst {worst}, mean {mean}"
        );
    }
}

#[test]
fn heic_and_avif_are_saved_as_copies() {
    let images = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test_data/images");
    for name in ["photo.heic", "photo.avif"] {
        let path = images.join(name);
        let Ok(source) = Source::open(&path, u64::MAX) else {
            // HEIC needs the system libheif; the decode crate's tests cover its absence.
            assert_eq!(name, "photo.heic", "{name} should decode");
            continue;
        };
        assert!(!source.can_overwrite());
        let err = save_simple(
            &source,
            &EditState::default(),
            &path,
            source.default_format(),
        );
        assert!(matches!(err, Err(EditError::CannotOverwrite(_))), "{name}");
        let format = source.default_format();
        assert_eq!(format, OutputFormat::JPEG);
        let target = source.copy_path(format);
        assert!(target.to_string_lossy().ends_with(" (edited).jpg"));
        let out = export_simple(&source, &EditState::default().with(Op::RotateLeft), format);
        let back = decode(&out.bytes);
        assert_eq!(
            (back.width, back.height),
            (source.image().height, source.image().width)
        );
    }
}

#[test]
fn copy_path_counts_up() {
    let dir = Scratch::new("copies");
    let original = dir.file("cat.JPEG", b"x");
    assert_eq!(
        copy_path(&original, OutputFormat::JPEG),
        dir.0.join("cat (edited).JPEG")
    );
    dir.file("cat (edited).JPEG", b"x");
    assert_eq!(
        copy_path(&original, OutputFormat::JPEG),
        dir.0.join("cat (edited 2).JPEG")
    );
    assert_eq!(
        copy_path(&original, OutputFormat::Png),
        dir.0.join("cat (edited).png")
    );
}

#[test]
fn interrupted_write_never_damages_the_original() {
    let dir = Scratch::new("interrupted");
    let path = dir.file("photo.jpg", b"ORIGINAL");
    // The writer fails half-way through (disk full, unplugged USB stick…).
    let result = write_atomic_with(&path, |file| {
        use std::io::Write;
        file.write_all(b"HALF")?;
        Err(std::io::Error::other("disk full"))
    });
    assert!(matches!(result, Err(EditError::Io { .. })));
    assert_eq!(fs::read(&path).unwrap(), b"ORIGINAL");
    assert_eq!(dir.names(), ["photo.jpg"], "temp file left behind");

    // The process "crashes" (panics) mid-write: same guarantee.
    let crashed = std::panic::catch_unwind(|| {
        let _ = write_atomic_with(&path, |file| {
            use std::io::Write;
            file.write_all(b"HALF")?;
            panic!("simulated crash");
        });
    });
    assert!(crashed.is_err());
    assert_eq!(fs::read(&path).unwrap(), b"ORIGINAL");
    assert_eq!(dir.names(), ["photo.jpg"]);

    // A successful write replaces it completely.
    write_atomic(&path, b"NEW").unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"NEW");
    assert_eq!(dir.names(), ["photo.jpg"]);
}

#[test]
fn failed_rename_and_missing_folder_leave_no_trace() {
    let dir = Scratch::new("rename");
    // The target is a non-empty directory: rename must fail, nothing else changes.
    fs::create_dir(dir.0.join("busy.jpg")).unwrap();
    dir.file("busy.jpg/inside", b"keep");
    assert!(write_atomic(&dir.0.join("busy.jpg"), b"data").is_err());
    assert_eq!(fs::read(dir.0.join("busy.jpg/inside")).unwrap(), b"keep");
    assert_eq!(dir.names(), ["busy.jpg"]);
    assert!(write_atomic(&dir.0.join("missing/x.jpg"), b"data").is_err());
}

#[test]
fn cancelled_save_never_touches_the_target() {
    let dir = Scratch::new("cancel");
    let path = dir.file("photo.jpg", &camera_jpeg());
    let before = fs::read(&path).unwrap();
    let source = Source::open(&path, u64::MAX).unwrap();
    let token = CancelToken::new();
    token.cancel();
    let state = EditState::default().with(Op::Adjust(Adjustment::Contrast, 40.0));
    let result = save(
        &source,
        &state,
        &path,
        OutputFormat::JPEG,
        RenderOptions::default(),
        &token,
        &|_| {},
    );
    assert!(matches!(result, Err(EditError::Cancelled)));
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(dir.names(), ["photo.jpg"]);
}

#[test]
fn saved_copy_leaves_the_original_alone() {
    let dir = Scratch::new("copy");
    let original = camera_jpeg();
    let path = dir.file("photo.jpg", &original);
    let source = Source::open(&path, u64::MAX).unwrap();
    let target = source.copy_path(OutputFormat::JPEG);
    let state = EditState::default().with(Op::Straighten(5.0));
    assert_eq!(
        save_simple(&source, &state, &target, OutputFormat::JPEG).unwrap(),
        SaveMethod::Reencoded
    );
    assert_eq!(fs::read(&path).unwrap(), original);
    assert_eq!(dir.names(), ["photo (edited).jpg", "photo.jpg"]);
    let saved = fs::read(&target).unwrap();
    let exif = exif::Reader::new()
        .read_from_container(&mut std::io::Cursor::new(&saved))
        .unwrap();
    assert!(exif.get_field(exif::Tag::Make, exif::In::PRIMARY).is_some());
}

fn arb_state() -> impl Strategy<Value = EditState> {
    (
        0u8..4,
        any::<bool>(),
        -45.0f64..45.0,
        (0.0f64..0.9, 0.0f64..0.9, 0.05f64..1.0, 0.05f64..1.0),
        proptest::array::uniform7(-100.0f32..100.0),
    )
        .prop_map(|(q, m, deg, (x, y, w, h), sliders)| {
            let mut s = EditState {
                orient: Orient::new(q, m),
                straighten: deg,
                crop: CropRect::new(x, y, w, h),
                ..EditState::default()
            };
            for (a, v) in Adjustment::ALL.iter().zip(sliders) {
                s.adjust.set(*a, v);
            }
            s
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// Any edit saved as PNG decodes to exactly the rendered pixels, at the size the
    /// UI predicted.
    #[test]
    fn png_export_round_trips_any_edit(state in arb_state(), w in 1u32..60, h in 1u32..60) {
        let mut src = Vec::new();
        image::DynamicImage::ImageRgb8(gradient(w, h))
            .write_to(&mut std::io::Cursor::new(&mut src), image::ImageFormat::Png)
            .unwrap();
        let source = Source::from_bytes(Path::new("x.png"), src, u64::MAX).unwrap();
        let rendered = crate::render(source.image(), &state).unwrap();
        prop_assert_eq!((rendered.width, rendered.height), crate::output_size((w, h), &state));
        let out = export_simple(&source, &state, OutputFormat::Png);
        prop_assert_eq!(decode(&out.bytes), rendered);
    }

    /// Orientation-only edits of a JPEG are always lossless and always show the same
    /// picture as rotating the decoded pixels.
    #[test]
    fn lossless_rotation_matches_pixel_rotation(ops in proptest::collection::vec(0u8..4, 1..6)) {
        let original = camera_jpeg();
        let source = Source::from_bytes(Path::new("p.jpg"), original.clone(), u64::MAX).unwrap();
        let mut state = EditState::default();
        for op in ops {
            state = state.with([Op::RotateLeft, Op::RotateRight, Op::FlipHorizontal, Op::FlipVertical][usize::from(op)]);
        }
        let out = export_simple(&source, &state, OutputFormat::JPEG);
        prop_assert_eq!(out.method, SaveMethod::LosslessJpeg);
        prop_assert_eq!(decode(&out.bytes), state.orient.apply(decode(&original)));
    }
}

/// Phase 8 fuzzing finds (`test_data/corrupt/`).
mod fuzz_regressions {
    use super::*;

    fn corrupt(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test_data/corrupt")
            .join(name)
    }

    #[test]
    fn webp_metadata_chunk_claiming_gigabytes_is_not_read() {
        for name in [
            "webp-exif-claims-3gb.webp",
            "webp-anmf-xmp-claims-3gb.webp",
            "webp-anmf-xmp-after-header.webp",
        ] {
            let bytes = std::fs::read(corrupt(name)).unwrap();
            assert_eq!(
                Metadata::read(&bytes, kinora_decode::Format::WebP),
                Metadata::default(),
                "{name}"
            );
        }
    }

    #[test]
    fn lossless_flip_starts_from_the_orientation_the_user_saw() {
        // The EXIF orientation entry has count 256: the decoder shows the image unrotated
        // (160×120), so a horizontal flip must stay 160×120, not become a transpose.
        let path = corrupt("jpeg-orientation-count-256.jpg");
        let source = Source::open(&path, u64::MAX).unwrap();
        assert_eq!((source.image().width, source.image().height), (160, 120));
        let state = EditState {
            orient: Orient::FLIP_HORIZONTAL,
            ..EditState::default()
        };
        let out = export(
            &source,
            &state,
            OutputFormat::JPEG,
            RenderOptions::default(),
            &CancelToken::new(),
            &|_| {},
        )
        .unwrap();
        assert_eq!(out.method, SaveMethod::LosslessJpeg);
        let again = Source::from_bytes(&path, out.bytes, u64::MAX).unwrap();
        assert_eq!((again.image().width, again.image().height), (160, 120));
        assert_eq!(again.metadata().orientation(), Orient::FLIP_HORIZONTAL);
    }
}
