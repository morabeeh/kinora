//! EXIF reading with kamadak-exif: orientation, date taken, camera summary and the
//! embedded thumbnail.

use std::io::Cursor;

use exif::{In, Tag, Value};

use crate::{Orientation, RgbaImage};

/// The EXIF fields the viewer needs (the full info panel arrives in Phase 4).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExifSummary {
    /// Orientation tag (Normal when missing).
    pub orientation: Orientation,
    /// "Date taken" as written by the camera, e.g. `2024:05:01 12:30:00`.
    pub date_taken: Option<String>,
    /// Camera make and model.
    pub camera: Option<String>,
}

fn read(bytes: &[u8]) -> Option<exif::Exif> {
    exif::Reader::new()
        .read_from_container(&mut Cursor::new(bytes))
        .ok()
}

/// Reads the EXIF summary; all fields optional, never fails.
#[must_use]
pub fn read_exif_summary(bytes: &[u8]) -> ExifSummary {
    let Some(exif) = read(bytes) else {
        return ExifSummary::default();
    };
    let text = |tag: Tag| {
        exif.get_field(tag, In::PRIMARY)
            .and_then(|f| match &f.value {
                Value::Ascii(parts) => parts
                    .first()
                    .map(|p| {
                        String::from_utf8_lossy(p)
                            .trim_matches(char::from(0))
                            .trim()
                            .to_owned()
                    })
                    .filter(|s| !s.is_empty()),
                _ => None,
            })
    };
    let camera = match (text(Tag::Make), text(Tag::Model)) {
        (Some(make), Some(model)) if model.starts_with(&make) => Some(model),
        (Some(make), Some(model)) => Some(format!("{make} {model}")),
        (make, model) => make.or(model),
    };
    ExifSummary {
        orientation: orientation_of(&exif),
        date_taken: text(Tag::DateTimeOriginal).or_else(|| text(Tag::DateTime)),
        camera,
    }
}

fn orientation_of(exif: &exif::Exif) -> Orientation {
    exif.get_field(Tag::Orientation, In::PRIMARY)
        .and_then(|f| f.value.get_uint(0))
        .map_or(Orientation::Normal, Orientation::from_exif)
}

/// Orientation from EXIF only (used for the scaled-JPEG path).
pub(crate) fn orientation(bytes: &[u8]) -> Orientation {
    read(bytes).map_or(Orientation::Normal, |exif| orientation_of(&exif))
}

/// The JPEG thumbnail in IFD1, decoded and oriented like the main image.
pub(crate) fn embedded_thumbnail(bytes: &[u8]) -> Option<RgbaImage> {
    let exif = read(bytes)?;
    let offset = exif
        .get_field(Tag::JPEGInterchangeFormat, In::THUMBNAIL)?
        .value
        .get_uint(0)?;
    let length = exif
        .get_field(Tag::JPEGInterchangeFormatLength, In::THUMBNAIL)?
        .value
        .get_uint(0)?;
    let start = usize::try_from(offset).ok()?;
    let end = start.checked_add(usize::try_from(length).ok()?)?;
    let jpeg = exif.buf().get(start..end)?;
    let image = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg).ok()?;
    let rgba = image.into_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 || w > 1024 || h > 1024 {
        return None;
    }
    RgbaImage::new(w, h, rgba.into_raw()).map(|img| img.oriented(orientation_of(&exif)))
}
