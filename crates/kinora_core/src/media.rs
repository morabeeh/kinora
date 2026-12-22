//! What kind of file something is, judged by its extension (cheap: no file reads).
//! Content sniffing for images lives in `kinora_decode`; this is only for building the
//! folder list quickly.

/// Images and videos are navigated together in one list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaKind {
    /// A still or animated image.
    Image,
    /// A video (played with libmpv from Phase 3).
    Video,
}

/// Image extensions we list in a folder (lowercase, without the dot).
pub const IMAGE_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "png", "apng", "gif", "webp", "heic", "heif", "hif", "avif",
    "bmp", "dib", "ico", "tif", "tiff", "tga", "pbm", "pgm", "ppm", "pnm", "pam", "qoi", "dds",
    "hdr", "exr", "svg", "svgz", "jxl",
];

/// Video extensions we list in a folder (lowercase, without the dot).
pub const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "m4v", "mkv", "webm", "mov", "avi", "wmv", "flv", "ts", "m2ts", "mts", "3gp", "3g2",
    "ogv", "mpg", "mpeg", "h264", "264", "hevc", "h265", "265",
];

/// Classifies a file by its extension (case-insensitive). `None` = not a media file.
///
/// ```
/// use kinora_core::media::{classify_extension, MediaKind};
/// assert_eq!(classify_extension("JPG"), Some(MediaKind::Image));
/// assert_eq!(classify_extension("mkv"), Some(MediaKind::Video));
/// assert_eq!(classify_extension("txt"), None);
/// ```
#[must_use]
pub fn classify_extension(extension: &str) -> Option<MediaKind> {
    let lower = extension.to_ascii_lowercase();
    if IMAGE_EXTENSIONS.contains(&lower.as_str()) {
        Some(MediaKind::Image)
    } else if VIDEO_EXTENSIONS.contains(&lower.as_str()) {
        Some(MediaKind::Video)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_do_not_overlap_and_are_lowercase() {
        for ext in IMAGE_EXTENSIONS {
            assert!(!VIDEO_EXTENSIONS.contains(ext), "{ext} in both lists");
            assert_eq!(*ext, ext.to_ascii_lowercase());
        }
        for ext in VIDEO_EXTENSIONS {
            assert_eq!(*ext, ext.to_ascii_lowercase());
        }
    }

    #[test]
    fn classifies() {
        assert_eq!(classify_extension("HeIc"), Some(MediaKind::Image));
        assert_eq!(classify_extension("hevc"), Some(MediaKind::Video));
        assert_eq!(classify_extension(""), None);
    }
}
