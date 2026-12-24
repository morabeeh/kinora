//! EXIF reading with kamadak-exif: orientation, date taken, camera summary and the
//! embedded thumbnail.

use std::io::Cursor;

use exif::{In, Tag, Value};

use crate::{Orientation, RgbaImage};

/// The EXIF fields the viewer needs for sorting and orientation (the info panel uses
/// [`ExifDetails`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExifSummary {
    /// Orientation tag (Normal when missing).
    pub orientation: Orientation,
    /// "Date taken" as written by the camera, e.g. `2024:05:01 12:30:00`.
    pub date_taken: Option<String>,
    /// Camera make and model.
    pub camera: Option<String>,
}

/// Everything the info panel shows from EXIF (brief §5.8). All optional; values are
/// already formatted for display ("f/1.7", "1/250 s").
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExifDetails {
    /// Date taken, `2024-05-01 12:30:00`.
    pub date_taken: Option<String>,
    /// Camera make and model.
    pub camera: Option<String>,
    /// Lens model.
    pub lens: Option<String>,
    /// Focal length, `6.9 mm`.
    pub focal_length: Option<String>,
    /// Aperture, `f/1.7`.
    pub aperture: Option<String>,
    /// Exposure time, `1/250 s`.
    pub shutter: Option<String>,
    /// ISO speed.
    pub iso: Option<u32>,
    /// Whether the flash fired.
    pub flash: Option<bool>,
    /// GPS latitude and longitude in degrees (south and west negative).
    pub gps: Option<(f64, f64)>,
}

/// Formats a GPS position as plain coordinates, `52.37000° N, 4.89000° E`.
#[must_use]
pub fn format_gps(lat: f64, lon: f64) -> String {
    let ns = if lat < 0.0 { 'S' } else { 'N' };
    let ew = if lon < 0.0 { 'W' } else { 'E' };
    format!("{:.5}° {ns}, {:.5}° {ew}", lat.abs(), lon.abs())
}

fn rational(exif: &exif::Exif, tag: Tag) -> Option<(u32, u32)> {
    match &exif.get_field(tag, In::PRIMARY)?.value {
        Value::Rational(v) => v.first().map(|r| (r.num, r.denom)),
        _ => None,
    }
}

fn ratio(num: u32, denom: u32) -> Option<f64> {
    (denom != 0).then(|| f64::from(num) / f64::from(denom))
}

fn trim_number(value: f64) -> String {
    let text = format!("{value:.1}");
    text.strip_suffix(".0").map_or(text.clone(), str::to_owned)
}

fn shutter_text(num: u32, denom: u32) -> Option<String> {
    let seconds = ratio(num, denom)?;
    if seconds <= 0.0 {
        return None;
    }
    if seconds >= 0.3 {
        return Some(format!("{} s", trim_number(seconds)));
    }
    let inverse = (1.0 / seconds).round();
    Some(format!("1/{inverse} s"))
}

fn gps_coordinate(exif: &exif::Exif, value: Tag, reference: Tag) -> Option<f64> {
    let Value::Rational(parts) = &exif.get_field(value, In::PRIMARY)?.value else {
        return None;
    };
    let get = |i: usize| parts.get(i).and_then(|r| ratio(r.num, r.denom));
    let degrees = get(0)? + get(1).unwrap_or(0.0) / 60.0 + get(2).unwrap_or(0.0) / 3600.0;
    let negative = match &exif.get_field(reference, In::PRIMARY)?.value {
        Value::Ascii(text) => text
            .first()
            .and_then(|t| t.first())
            .is_some_and(|c| matches!(c, b'S' | b'W')),
        _ => false,
    };
    degrees
        .is_finite()
        .then_some(if negative { -degrees } else { degrees })
}

/// Reads the info-panel details; never fails (missing data stays `None`).
#[must_use]
pub fn read_exif_details(bytes: &[u8]) -> ExifDetails {
    let Some(exif) = read(bytes) else {
        return ExifDetails::default();
    };
    let summary = read_exif_summary(bytes);
    let text = |tag: Tag| ascii(&exif, tag);
    let date_taken = summary.date_taken.map(|d| {
        // "2024:05:01 12:30:00" → "2024-05-01 12:30:00"
        let (date, time) = d.split_once(' ').unwrap_or((d.as_str(), ""));
        format!("{} {time}", date.replace(':', "-"))
            .trim()
            .to_owned()
    });
    let iso = exif
        .get_field(Tag::PhotographicSensitivity, In::PRIMARY)
        .and_then(|f| f.value.get_uint(0));
    let flash = exif
        .get_field(Tag::Flash, In::PRIMARY)
        .and_then(|f| f.value.get_uint(0))
        .map(|v| v & 1 == 1);
    let lat = gps_coordinate(&exif, Tag::GPSLatitude, Tag::GPSLatitudeRef);
    let lon = gps_coordinate(&exif, Tag::GPSLongitude, Tag::GPSLongitudeRef);
    ExifDetails {
        date_taken,
        camera: summary.camera,
        lens: text(Tag::LensModel),
        focal_length: rational(&exif, Tag::FocalLength)
            .and_then(|(n, d)| ratio(n, d))
            .map(|mm| format!("{} mm", trim_number(mm))),
        aperture: rational(&exif, Tag::FNumber)
            .and_then(|(n, d)| ratio(n, d))
            .map(|f| format!("f/{}", trim_number(f))),
        shutter: rational(&exif, Tag::ExposureTime).and_then(|(n, d)| shutter_text(n, d)),
        iso,
        flash,
        gps: lat.zip(lon),
    }
}

fn ascii(exif: &exif::Exif, tag: Tag) -> Option<String> {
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
    // Check the size in the header first: the thumbnail is attacker-controlled and the
    // full decoder would happily allocate and decode a "thumbnail" of 65535² (DEC-25).
    let mut header = jpeg_decoder::Decoder::new(std::io::Cursor::new(jpeg));
    header.read_info().ok()?;
    let info = header.info()?;
    if info.width == 0 || info.height == 0 || info.width > 1024 || info.height > 1024 {
        return None;
    }
    let image = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg).ok()?;
    let rgba = image.into_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 || w > 1024 || h > 1024 {
        return None;
    }
    RgbaImage::new(w, h, rgba.into_raw()).map(|img| img.oriented(orientation_of(&exif)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shutter_and_numbers() {
        assert_eq!(shutter_text(1, 250).as_deref(), Some("1/250 s"));
        assert_eq!(shutter_text(1, 2).as_deref(), Some("0.5 s"));
        assert_eq!(shutter_text(2, 1).as_deref(), Some("2 s"));
        assert_eq!(shutter_text(1, 0), None);
        assert_eq!(trim_number(1.7), "1.7");
        assert_eq!(trim_number(4.0), "4");
    }

    #[test]
    fn gps_text() {
        assert_eq!(format_gps(52.37, -4.89), "52.37000° N, 4.89000° W");
        assert_eq!(format_gps(-33.9, 151.2), "33.90000° S, 151.20000° E");
    }

    #[test]
    fn garbage_has_no_details() {
        assert_eq!(read_exif_details(b"not an image"), ExifDetails::default());
    }
}
