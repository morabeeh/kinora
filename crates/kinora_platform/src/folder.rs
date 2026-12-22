//! Listing the media files of a folder.
//!
//! Sorting by name never needs file metadata, so [`scan`] only reads directory entries
//! unless `with_metadata` is set (date/size sorting). On Linux the entry type comes from
//! the directory listing itself, so no per-file `stat` happens on slow disks.

use std::io;
use std::path::{Path, PathBuf};

use kinora_core::folder::MediaItem;
use kinora_core::media::classify_extension;

/// Builds a [`MediaItem`] for one path (one `stat`). `None` if it isn't a media file.
#[must_use]
pub fn item_for(path: &Path) -> Option<MediaItem> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    let kind = classify_extension(path.extension()?.to_str()?)?;
    let meta = std::fs::metadata(path).ok();
    Some(MediaItem {
        path: path.to_path_buf(),
        name,
        kind,
        size: meta.as_ref().map_or(0, std::fs::Metadata::len),
        modified: meta.and_then(|m| m.modified().ok()),
        taken: None,
    })
}

/// Lists the media files in `dir`.
///
/// - Hidden files are skipped (dot files; on Windows also the "hidden" attribute).
/// - Symlinks are followed only when they point inside `dir`, or when they are `opened`
///   (the file the user actually opened) — brief §11.
///
/// # Errors
/// If the directory itself can't be read.
pub fn scan(dir: &Path, opened: Option<&Path>, with_metadata: bool) -> io::Result<Vec<MediaItem>> {
    let canonical_dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let mut items = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let Ok(entry) = entry else { continue };
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(kind) = Path::new(&name)
            .extension()
            .and_then(|e| e.to_str())
            .and_then(classify_extension)
        else {
            continue;
        };
        if name.starts_with('.') && opened != Some(path.as_path()) {
            continue;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            let is_opened = opened == Some(path.as_path());
            let target = std::fs::canonicalize(&path).ok();
            let inside = target.as_ref().and_then(|t| t.parent()) == Some(canonical_dir.as_path());
            if !(is_opened || inside) || !target.is_some_and(|t| t.is_file()) {
                continue;
            }
        } else if !file_type.is_file() {
            continue;
        }
        let meta = if with_metadata || cfg!(windows) {
            entry.metadata().ok()
        } else {
            None
        };
        if is_hidden_windows(meta.as_ref()) && opened != Some(path.as_path()) {
            continue;
        }
        let (size, modified) = if with_metadata {
            (
                meta.as_ref().map_or(0, std::fs::Metadata::len),
                meta.and_then(|m| m.modified().ok()),
            )
        } else {
            (0, None)
        };
        items.push(MediaItem {
            path,
            name,
            kind,
            size,
            modified,
            taken: None,
        });
    }
    Ok(items)
}

#[cfg(windows)]
fn is_hidden_windows(meta: Option<&std::fs::Metadata>) -> bool {
    use std::os::windows::fs::MetadataExt as _;
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    meta.is_some_and(|m| m.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0)
}

#[cfg(not(windows))]
fn is_hidden_windows(_meta: Option<&std::fs::Metadata>) -> bool {
    false
}

/// The folder containing `file` (or `.` for a bare file name).
#[must_use]
pub fn parent_dir(file: &Path) -> PathBuf {
    match file.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kinora-scan-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn lists_media_only_and_skips_hidden() {
        let dir = temp_dir("basic");
        for name in ["a.jpg", "b.MKV", "notes.txt", ".hidden.png", "noext"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        std::fs::create_dir(dir.join("sub.jpg")).unwrap();
        let mut names: Vec<_> = scan(&dir, None, false)
            .unwrap()
            .into_iter()
            .map(|i| i.name)
            .collect();
        names.sort();
        assert_eq!(names, ["a.jpg", "b.MKV"]);
        // A hidden file that was explicitly opened is listed.
        let opened = dir.join(".hidden.png");
        assert_eq!(scan(&dir, Some(&opened), false).unwrap().len(), 3);
        let with_meta = scan(&dir, None, true).unwrap();
        assert!(
            with_meta
                .iter()
                .all(|i| i.size == 1 && i.modified.is_some())
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_outside_the_folder_are_skipped() {
        let dir = temp_dir("links");
        let outside = temp_dir("outside");
        std::fs::write(outside.join("secret.jpg"), b"x").unwrap();
        std::fs::write(dir.join("real.jpg"), b"x").unwrap();
        std::os::unix::fs::symlink(outside.join("secret.jpg"), dir.join("link-out.jpg")).unwrap();
        std::os::unix::fs::symlink(dir.join("real.jpg"), dir.join("link-in.jpg")).unwrap();
        let mut names: Vec<_> = scan(&dir, None, false)
            .unwrap()
            .into_iter()
            .map(|i| i.name)
            .collect();
        names.sort();
        assert_eq!(names, ["link-in.jpg", "real.jpg"]);
        let opened = dir.join("link-out.jpg");
        assert_eq!(scan(&dir, Some(&opened), false).unwrap().len(), 3);
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_dir_all(outside).unwrap();
    }

    #[test]
    fn item_and_parent() {
        let dir = temp_dir("item");
        let file = dir.join("x.png");
        std::fs::write(&file, b"abc").unwrap();
        let item = item_for(&file).unwrap();
        assert_eq!(item.size, 3);
        assert!(item_for(&dir.join("x.txt")).is_none());
        assert_eq!(parent_dir(Path::new("x.png")), PathBuf::from("."));
        assert_eq!(parent_dir(&file), dir);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
