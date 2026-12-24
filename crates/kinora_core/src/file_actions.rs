//! Pure rules behind the file actions of Phase 5 (brief §5.6): MIME types for "Open with",
//! the "last 3 choices per type" history, and checking a new file name before a rename.
//!
//! No I/O here: `kinora_platform` does the actual launching, renaming and trashing.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// How many "Open with" choices are remembered per file type (brief §5.6).
pub const OPEN_WITH_HISTORY: usize = 3;

/// The MIME type for a lowercase extension, as the freedesktop shared-mime-info database
/// names it (Linux "Open with" lists are keyed by it). `None` for unknown extensions.
///
/// ```
/// use kinora_core::file_actions::mime_type;
/// assert_eq!(mime_type("JPG"), Some("image/jpeg"));
/// assert_eq!(mime_type("mkv"), Some("video/x-matroska"));
/// ```
#[must_use]
pub fn mime_type(extension: &str) -> Option<&'static str> {
    let mime = match extension.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" | "jpe" | "jfif" => "image/jpeg",
        "png" => "image/png",
        "apng" => "image/apng",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" | "hif" => "image/heic",
        "heif" => "image/heif",
        "avif" => "image/avif",
        "bmp" | "dib" => "image/bmp",
        "ico" => "image/vnd.microsoft.icon",
        "tif" | "tiff" => "image/tiff",
        "tga" => "image/x-tga",
        "pbm" => "image/x-portable-bitmap",
        "pgm" => "image/x-portable-graymap",
        "ppm" => "image/x-portable-pixmap",
        "pnm" | "pam" => "image/x-portable-anymap",
        "qoi" => "image/qoi",
        "dds" => "image/x-dds",
        "hdr" => "image/vnd.radiance",
        "exr" => "image/x-exr",
        "svg" => "image/svg+xml",
        "svgz" => "image/svg+xml-compressed",
        "jxl" => "image/jxl",
        "mp4" => "video/mp4",
        "m4v" => "video/x-m4v",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "avi" => "video/x-msvideo",
        "wmv" => "video/x-ms-wmv",
        "flv" => "video/x-flv",
        "ts" | "m2ts" | "mts" => "video/mp2t",
        "3gp" => "video/3gpp",
        "3g2" => "video/3gpp2",
        "ogv" => "video/ogg",
        "mpg" | "mpeg" => "video/mpeg",
        "h264" | "264" => "video/h264",
        "hevc" | "h265" | "265" => "video/h265",
        _ => return None,
    };
    Some(mime)
}

/// Other names applications use for the same type in their `MimeType=` lists. The first
/// entry is always `mime` itself.
#[must_use]
pub fn mime_aliases(mime: &str) -> Vec<&str> {
    let extra: &[&str] = match mime {
        "image/jpeg" => &["image/jpg", "image/pjpeg"],
        "image/apng" => &["image/png"],
        "image/heic" => &["image/heif", "image/heic-sequence"],
        "image/heif" => &["image/heic", "image/heif-sequence"],
        "image/bmp" => &["image/x-bmp", "image/x-ms-bmp"],
        "image/vnd.microsoft.icon" => &["image/x-icon", "image/x-ico"],
        "image/x-tga" => &["image/x-targa"],
        "image/x-portable-pixmap" | "image/x-portable-graymap" | "image/x-portable-bitmap" => {
            &["image/x-portable-anymap"]
        }
        "image/svg+xml-compressed" => &["image/svg+xml"],
        "image/jxl" => &["image/x-jxl"],
        "video/x-matroska" => &["video/matroska", "video/mkv"],
        "video/x-m4v" => &["video/mp4"],
        "video/mp4" => &["video/x-m4v", "video/mp4v-es"],
        "video/x-msvideo" => &["video/avi", "video/msvideo", "video/vnd.avi"],
        "video/mp2t" => &["video/vnd.dlna.mpeg-tts"],
        "video/mpeg" => &["video/x-mpeg", "video/mpeg-system"],
        "video/x-flv" => &["video/flv"],
        "video/ogg" => &["video/x-ogg", "application/ogg"],
        _ => &[],
    };
    std::iter::once(mime).chain(extra.iter().copied()).collect()
}

/// The last few "Open with" choices per MIME type, newest first (stored in the settings).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OpenWithHistory {
    by_type: BTreeMap<String, Vec<String>>,
}

impl OpenWithHistory {
    /// Remembers that `app_id` was used for `mime` (moves it to the front, keeps 3).
    pub fn record(&mut self, mime: &str, app_id: &str) {
        let list = self.by_type.entry(mime.to_owned()).or_default();
        list.retain(|a| a != app_id);
        list.insert(0, app_id.to_owned());
        list.truncate(OPEN_WITH_HISTORY);
    }

    /// Drops empty and over-long lists (a hand-edited or hostile settings file); returns
    /// `true` if anything changed.
    pub fn trim(&mut self) -> bool {
        let before = self.by_type.len();
        let mut changed = false;
        self.by_type.retain(|_, list| {
            if list.len() > OPEN_WITH_HISTORY {
                list.truncate(OPEN_WITH_HISTORY);
                changed = true;
            }
            !list.is_empty()
        });
        changed || self.by_type.len() != before
    }

    /// The remembered app ids for `mime`, newest first.
    #[must_use]
    pub fn recent(&self, mime: &str) -> &[String] {
        self.by_type.get(mime).map_or(&[], Vec::as_slice)
    }

    /// Orders `apps` for the menu: remembered choices first (newest first), then the
    /// system default, then the rest in their given order. Returns the number of
    /// remembered entries at the front (the menu draws a separator after them).
    pub fn order<T>(
        &self,
        mime: &str,
        apps: &mut [T],
        id: impl Fn(&T) -> &str,
        default_id: Option<&str>,
    ) -> usize {
        let recent = self.recent(mime);
        let rank = |app: &T| -> (usize, usize) {
            let app_id = id(app);
            match recent.iter().position(|r| r == app_id) {
                Some(i) => (0, i),
                None if Some(app_id) == default_id => (1, 0),
                None => (2, 0),
            }
        };
        // Stable sort keeps the platform's order among equals.
        apps.sort_by_key(|a| rank(a));
        apps.iter().take_while(|a| rank(a).0 == 0).count()
    }
}

/// Why a new file name was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NameError {
    /// Nothing typed (or only spaces).
    #[error("The name can't be empty.")]
    Empty,
    /// `.` or `..`.
    #[error("That name is reserved.")]
    Reserved,
    /// A path separator or (Windows) a forbidden character.
    #[error("The name can't contain {0}")]
    BadCharacter(char),
    /// Longer than file systems allow (255 bytes).
    #[error("The name is too long.")]
    TooLong,
    /// Ends in a dot or space (Windows silently drops them).
    #[error("The name can't end with a dot or a space.")]
    BadEnding,
}

/// Checks a new file name typed into the inline rename field. `windows_rules` adds the
/// characters and endings Windows forbids (the app passes `cfg!(windows)`).
///
/// # Errors
/// The first rule the name breaks.
pub fn check_file_name(name: &str, windows_rules: bool) -> Result<(), NameError> {
    if name.trim().is_empty() {
        return Err(NameError::Empty);
    }
    if name == "." || name == ".." || (windows_rules && is_windows_device_name(name)) {
        return Err(NameError::Reserved);
    }
    // ext4 & co. count UTF-8 bytes; NTFS counts UTF-16 units, so a 200-character CJK name
    // (600 bytes) is fine on Windows (CORE-10).
    let too_long = if windows_rules {
        name.encode_utf16().count() > 255
    } else {
        name.len() > 255
    };
    if too_long {
        return Err(NameError::TooLong);
    }
    let forbidden: &[char] = if windows_rules {
        &['/', '\\', '<', '>', ':', '"', '|', '?', '*']
    } else {
        &['/']
    };
    if let Some(c) = name
        .chars()
        .find(|c| forbidden.contains(c) || *c == '\0' || (windows_rules && c.is_control()))
    {
        return Err(NameError::BadCharacter(c));
    }
    if windows_rules && (name.ends_with('.') || name.ends_with(' ')) {
        return Err(NameError::BadEnding);
    }
    Ok(())
}

/// `CON`, `NUL`, `COM1`, `LPT1`… with or without an extension (`nul.jpg`): Windows maps
/// these to devices, so a rename to one fails or, worse, writes to the device (CORE-09).
fn is_windows_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
    let upper = stem.to_ascii_uppercase();
    match upper.as_str() {
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" => true,
        _ => {
            let (prefix, digit) = (upper.get(..3), upper.get(3..));
            matches!(prefix, Some("COM" | "LPT"))
                && matches!(
                    digit,
                    Some(
                        "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                    )
                )
        }
    }
}

/// The part of `name` the rename field pre-selects: everything before the last dot
/// (the whole name when there is no extension or the name starts with its only dot).
/// In bytes, because Slint's text selection offsets are byte offsets.
#[must_use]
pub fn stem_len(name: &str) -> usize {
    match name.rfind('.') {
        Some(0) | None => name.len(),
        Some(i) => i,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::{IMAGE_EXTENSIONS, VIDEO_EXTENSIONS};

    #[test]
    fn every_listed_extension_has_a_mime_type() {
        for ext in IMAGE_EXTENSIONS {
            let mime = mime_type(ext).unwrap();
            assert!(mime.starts_with("image/"), "{ext} → {mime}");
        }
        for ext in VIDEO_EXTENSIONS {
            let mime = mime_type(ext).unwrap();
            assert!(mime.starts_with("video/"), "{ext} → {mime}");
        }
        assert_eq!(mime_type("txt"), None);
    }

    #[test]
    fn aliases_start_with_the_type_itself() {
        assert_eq!(mime_aliases("image/jpeg")[0], "image/jpeg");
        assert!(mime_aliases("video/x-matroska").contains(&"video/matroska"));
        assert_eq!(mime_aliases("image/png"), vec!["image/png"]);
    }

    #[test]
    fn history_keeps_three_newest_first() {
        let mut h = OpenWithHistory::default();
        for app in ["a", "b", "c", "d"] {
            h.record("image/jpeg", app);
        }
        h.record("image/jpeg", "c");
        assert_eq!(h.recent("image/jpeg"), ["c", "d", "b"]);
        assert_eq!(h.recent("video/mp4").len(), 0);
    }

    #[test]
    fn history_orders_the_menu() {
        let mut h = OpenWithHistory::default();
        h.record("image/png", "gimp");
        h.record("image/png", "vlc");
        let mut apps = vec!["eog", "gimp", "krita", "vlc", "gone"];
        let pinned = h.order("image/png", &mut apps, |a| a, Some("krita"));
        assert_eq!(apps, ["vlc", "gimp", "krita", "eog", "gone"]);
        assert_eq!(pinned, 2);
        // A remembered app that is no longer installed simply isn't in the list.
        let mut apps = vec!["eog"];
        assert_eq!(h.order("image/png", &mut apps, |a| a, None), 0);
    }

    #[test]
    fn history_serialises_as_a_table() {
        let mut h = OpenWithHistory::default();
        h.record("image/jpeg", "vlc.desktop");
        let text = toml::to_string(&h).unwrap();
        assert!(
            text.contains("\"image/jpeg\" = [\"vlc.desktop\"]"),
            "{text}"
        );
    }

    #[test]
    fn file_names() {
        assert_eq!(check_file_name("beach.jpg", false), Ok(()));
        assert_eq!(check_file_name("  ", false), Err(NameError::Empty));
        assert_eq!(check_file_name("..", false), Err(NameError::Reserved));
        assert_eq!(
            check_file_name("a/b.jpg", false),
            Err(NameError::BadCharacter('/'))
        );
        assert_eq!(check_file_name("a:b.jpg", false), Ok(()));
        assert_eq!(
            check_file_name("a:b.jpg", true),
            Err(NameError::BadCharacter(':'))
        );
        assert_eq!(check_file_name("photo.", true), Err(NameError::BadEnding));
        assert_eq!(
            check_file_name(&"x".repeat(256), false),
            Err(NameError::TooLong)
        );
    }

    #[test]
    fn windows_device_names_are_reserved() {
        for name in [
            "CON",
            "con.jpg",
            "Nul.tar.gz",
            "COM1.png",
            "lpt9",
            "aux .jpg",
            "COM¹.jpg",
        ] {
            assert_eq!(
                check_file_name(name, true),
                Err(NameError::Reserved),
                "{name}"
            );
            assert_eq!(
                check_file_name(name, false),
                Ok(()),
                "{name} is fine on Linux"
            );
        }
        for name in [
            "console.jpg",
            "COM10.jpg",
            "nullable.png",
            "com.jpg",
            "LPT.png",
            "icon.jpg",
        ] {
            assert_eq!(check_file_name(name, true), Ok(()), "{name}");
        }
    }

    #[test]
    fn length_limit_follows_the_file_system() {
        let cjk = "写".repeat(200); // 200 UTF-16 units, 600 UTF-8 bytes
        assert_eq!(check_file_name(&cjk, true), Ok(()));
        assert_eq!(check_file_name(&cjk, false), Err(NameError::TooLong));
        let emoji = "😀".repeat(128); // 256 UTF-16 units (surrogate pairs)
        assert_eq!(check_file_name(&emoji, true), Err(NameError::TooLong));
    }

    #[test]
    fn stem_selection() {
        assert_eq!(stem_len("beach.jpg"), 5);
        assert_eq!(stem_len("archive.tar.gz"), 11);
        assert_eq!(stem_len("README"), 6);
        assert_eq!(stem_len(".hidden"), 7);
        assert_eq!(stem_len("strand.jpeg"), "strand".len());
    }
}
