//! Delete → Trash / Recycle Bin, with Undo (brief §5.6). Kinora never deletes a file
//! permanently: if a drive has no trash, the delete is refused.
//!
//! - Linux: our own implementation of the freedesktop.org Trash specification 1.0 (home
//!   trash `$XDG_DATA_HOME/Trash`, or `$topdir/.Trash/$uid` / `$topdir/.Trash-$uid` on
//!   other drives). We know exactly where the file went, so Undo is a plain rename back.
//!   Nemo, Nautilus and `gio trash --list` see the same entries.
//! - Windows: the Recycle Bin through the `trash` crate (`IFileOperation` with the
//!   recycle flag); Undo finds the item in the Recycle Bin and restores it.
//! - macOS (v1.1): the Trash through the `trash` crate; Undo is not available there.

use std::path::{Path, PathBuf};

/// Why moving to (or restoring from) the trash failed.
#[derive(Debug, thiserror::Error)]
pub enum TrashError {
    /// The file's drive has no usable trash (Kinora then refuses to delete).
    #[error("this drive has no Trash")]
    NoTrash,
    /// Something is already at the original location (Undo would overwrite it).
    #[error("a file with that name already exists")]
    Occupied,
    /// The item is no longer in the trash.
    #[error("the file is no longer in the Trash")]
    Gone,
    /// Undo is not available on this OS.
    #[error("not available on this system")]
    Unsupported,
    /// File-system error.
    #[error("{0}")]
    Io(#[from] std::io::Error),
    /// The OS trash API failed.
    #[error("{0}")]
    Os(String),
}

/// Where a trashed file went, so it can be put back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trashed {
    /// Where the file was.
    pub original: PathBuf,
    /// Linux: the file inside `Trash/files`.
    pub trashed: PathBuf,
    /// Linux: its `.trashinfo` record.
    pub info: PathBuf,
}

/// Whether [`restore`] works on this OS (the UI hides "Undo" otherwise).
#[must_use]
pub const fn can_undo() -> bool {
    !cfg!(target_os = "macos")
}

/// Moves `path` to the trash.
///
/// # Errors
/// No trash on the file's drive, or the move failed (the file is then untouched).
pub fn trash(path: &Path) -> Result<Trashed, TrashError> {
    imp::trash(path)
}

/// Puts a trashed file back where it was.
///
/// # Errors
/// Something now occupies the original path, or the item left the trash.
pub fn restore(item: &Trashed) -> Result<(), TrashError> {
    imp::restore(item)
}

/// Percent-encodes a path for the `Path=` key of a `.trashinfo` file (RFC 2396 escaping,
/// `/` kept), as the Trash spec asks.
#[must_use]
pub fn encode_trash_path(path: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(path.len());
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()/".contains(&byte) {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// The `.trashinfo` file body.
#[must_use]
pub fn trash_info(path_value: &str, deletion_date: &str) -> String {
    format!(
        "[Trash Info]\nPath={}\nDeletionDate={deletion_date}\n",
        encode_trash_path(path_value)
    )
}

/// Candidate names inside the trash for a file called `name`: `name`, `name.2`, …
/// (the extension stays at the end so file managers still show the right icon).
#[must_use]
pub fn candidate_name(name: &str, attempt: u32) -> String {
    if attempt <= 1 {
        return name.to_owned();
    }
    match name.rfind('.') {
        Some(dot) if dot > 0 => {
            let (stem, ext) = name.split_at(dot);
            format!("{stem}.{attempt}{ext}")
        }
        _ => format!("{name}.{attempt}"),
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    #![allow(
        unsafe_code,
        reason = "getuid and localtime_r from libc; each block has a SAFETY comment"
    )]

    use std::fs;
    use std::io;
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
    use std::path::{Path, PathBuf};

    use super::{TrashError, Trashed, candidate_name, trash_info};

    fn uid() -> u32 {
        // SAFETY: getuid has no preconditions and cannot fail.
        unsafe { libc::getuid() }
    }

    /// Local time as `YYYY-MM-DDThh:mm:ss` (the spec asks for local time).
    fn now_local() -> String {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let secs = libc::time_t::try_from(now).unwrap_or(0);
        // SAFETY: an all-zero `tm` is a valid value for this plain C struct.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        // SAFETY: both pointers are valid for the call; localtime_r is the thread-safe
        // variant and only writes into `tm`.
        let ok = !unsafe { libc::localtime_r(&raw const secs, &raw mut tm) }.is_null();
        if !ok {
            return "1970-01-01T00:00:00".to_owned();
        }
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
            i64::from(tm.tm_year) + 1900,
            tm.tm_mon + 1,
            tm.tm_mday,
            tm.tm_hour,
            tm.tm_min,
            tm.tm_sec
        )
    }

    fn data_home() -> Option<PathBuf> {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    }

    /// The mount point holding `path`: walk up while the device stays the same.
    fn top_dir(path: &Path) -> Option<PathBuf> {
        let dev = fs::metadata(path).ok()?.dev();
        let mut top = path.to_path_buf();
        while let Some(parent) = top.parent() {
            if fs::metadata(parent).ok()?.dev() != dev {
                break;
            }
            top = parent.to_path_buf();
        }
        Some(top)
    }

    fn ensure_dirs(trash: &Path) -> io::Result<()> {
        for sub in ["files", "info"] {
            let dir = trash.join(sub);
            if !dir.is_dir() {
                fs::create_dir_all(&dir)?;
                fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
            }
        }
        Ok(())
    }

    /// The trash for the drive holding `dir`, and whether `Path=` is relative to `top`.
    fn trash_for(
        dir: &Path,
        home: Option<PathBuf>,
    ) -> Result<(PathBuf, Option<PathBuf>), TrashError> {
        let dev = fs::metadata(dir)?.dev();
        if let Some(home) = home {
            // The home trash may not exist yet: compare with the closest existing folder.
            let probe = home.ancestors().find(|p| p.exists()).map(Path::to_path_buf);
            if probe.is_some_and(|p| fs::metadata(p).is_ok_and(|m| m.dev() == dev)) {
                let trash = home.join("Trash");
                ensure_dirs(&trash)?;
                return Ok((trash, None));
            }
        }
        let top = top_dir(dir).ok_or(TrashError::NoTrash)?;
        let uid = uid();
        // Method 1: an admin-created $topdir/.Trash with the sticky bit, not a symlink.
        let shared = top.join(".Trash");
        if let Ok(meta) = fs::symlink_metadata(&shared)
            && meta.is_dir()
            && meta.permissions().mode() & 0o1000 != 0
        {
            let mine = shared.join(uid.to_string());
            if ensure_dirs(&mine).is_ok() {
                return Ok((mine, Some(top)));
            }
        }
        // Method 2: $topdir/.Trash-$uid.
        let own = top.join(format!(".Trash-{uid}"));
        if !own.exists() {
            fs::create_dir(&own).map_err(|_| TrashError::NoTrash)?;
            fs::set_permissions(&own, fs::Permissions::from_mode(0o700))?;
        }
        ensure_dirs(&own).map_err(|_| TrashError::NoTrash)?;
        Ok((own, Some(top)))
    }

    pub(super) fn trash(path: &Path) -> Result<Trashed, TrashError> {
        trash_with_home(path, data_home())
    }

    /// [`trash`] with an explicit `$XDG_DATA_HOME` (tests).
    pub(crate) fn trash_with_home(
        path: &Path,
        home: Option<PathBuf>,
    ) -> Result<Trashed, TrashError> {
        let path = std::path::absolute(path)?;
        let meta = fs::symlink_metadata(&path)?;
        if meta.is_dir() {
            // Kinora only trashes the photo or video it shows.
            return Err(TrashError::Io(io::Error::other("folders are not trashed")));
        }
        let parent = path.parent().ok_or(TrashError::NoTrash)?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or(TrashError::NoTrash)?;
        let (trash, top) = trash_for(parent, home)?;
        let path_value = match &top {
            Some(top) => path
                .strip_prefix(top)
                .map_or_else(|_| path.clone(), Path::to_path_buf),
            None => path.clone(),
        };
        let info_body = trash_info(&path_value.to_string_lossy(), &now_local());
        for attempt in 1..10_000 {
            let candidate = candidate_name(&name, attempt);
            let info = trash.join("info").join(format!("{candidate}.trashinfo"));
            let target = trash.join("files").join(&candidate);
            // The info file is created atomically first: it reserves the name.
            let created = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&info);
            let mut file = match created {
                Ok(file) => file,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            };
            if target.exists() {
                drop(file);
                let _ = fs::remove_file(&info);
                continue;
            }
            let written = io::Write::write_all(&mut file, info_body.as_bytes())
                .and_then(|()| file.sync_all());
            drop(file);
            if let Err(e) = written.and_then(|()| fs::rename(&path, &target)) {
                let _ = fs::remove_file(&info);
                return Err(e.into());
            }
            tracing::info!(from = %path.display(), to = %target.display(), "moved to trash");
            return Ok(Trashed {
                original: path,
                trashed: target,
                info,
            });
        }
        Err(TrashError::NoTrash)
    }

    pub(super) fn restore(item: &Trashed) -> Result<(), TrashError> {
        if fs::symlink_metadata(&item.original).is_ok() {
            return Err(TrashError::Occupied);
        }
        if fs::symlink_metadata(&item.trashed).is_err() {
            return Err(TrashError::Gone);
        }
        fs::rename(&item.trashed, &item.original)?;
        let _ = fs::remove_file(&item.info);
        tracing::info!(path = %item.original.display(), "restored from trash");
        Ok(())
    }
}

#[cfg(any(windows, target_os = "macos"))]
mod imp {
    use std::path::{Path, PathBuf};

    use super::{TrashError, Trashed};

    pub(super) fn trash(path: &Path) -> Result<Trashed, TrashError> {
        let path = std::path::absolute(path)?;
        // Windows: note which Recycle Bin items already came from this path, so Undo can
        // find exactly the new one (deletion times have only one-second resolution).
        #[cfg(windows)]
        let before: Vec<std::ffi::OsString> =
            same_path_items(&path).into_iter().map(|i| i.id).collect();
        trash::delete(&path).map_err(|e| TrashError::Os(e.to_string()))?;
        // Windows: the Recycle Bin item's ID (empty if it couldn't be found).
        #[cfg(windows)]
        let trashed = same_path_items(&path)
            .into_iter()
            .find(|i| !before.contains(&i.id))
            .map(|i| PathBuf::from(i.id))
            .unwrap_or_default();
        #[cfg(not(windows))]
        let trashed = PathBuf::new();
        Ok(Trashed {
            original: path,
            trashed,
            info: PathBuf::new(),
        })
    }

    /// Recycle Bin items whose original location is `path`.
    #[cfg(windows)]
    fn same_path_items(path: &Path) -> Vec<trash::TrashItem> {
        let wanted = location_key(path);
        trash::os_limited::list()
            .map(|items| {
                items
                    .into_iter()
                    .filter(|i| location_key(&i.original_path()) == wanted)
                    .collect()
            })
            .unwrap_or_default()
    }

    #[cfg(windows)]
    pub(super) fn restore(item: &Trashed) -> Result<(), TrashError> {
        use trash::os_limited;
        if item.original.exists() {
            return Err(TrashError::Occupied);
        }
        let os = |e: trash::Error| TrashError::Os(e.to_string());
        let candidates = same_path_items(&item.original);
        // The exact item noted when it was trashed; else the newest from that path.
        let chosen = candidates
            .iter()
            .position(|i| !item.trashed.as_os_str().is_empty() && i.id == item.trashed.as_os_str())
            .or_else(|| {
                candidates
                    .iter()
                    .enumerate()
                    .max_by_key(|(_, i)| i.time_deleted)
                    .map(|(n, _)| n)
            })
            .ok_or(TrashError::Gone)?;
        let newest = candidates.into_iter().nth(chosen).ok_or(TrashError::Gone)?;
        os_limited::restore_all([newest]).map_err(os)
    }

    /// A comparable form of a path on Windows: the folder resolved to its long name (the
    /// Recycle Bin records `C:\Users\runneradmin\…` where we may hold `RUNNER~1`), no
    /// `\\?\` prefix, case-insensitive.
    #[cfg(windows)]
    fn location_key(path: &Path) -> String {
        let full = match (
            path.parent().and_then(|d| std::fs::canonicalize(d).ok()),
            path.file_name(),
        ) {
            (Some(dir), Some(name)) => dir.join(name),
            _ => path.to_path_buf(),
        };
        let text = full.to_string_lossy();
        text.strip_prefix(r"\\?\").unwrap_or(&text).to_lowercase()
    }

    #[cfg(target_os = "macos")]
    pub(super) fn restore(_item: &Trashed) -> Result<(), TrashError> {
        Err(TrashError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trashinfo_format() {
        assert_eq!(
            trash_info("/home/me/My Photos/ström.jpg", "2026-12-24T10:00:00"),
            "[Trash Info]\nPath=/home/me/My%20Photos/str%C3%B6m.jpg\nDeletionDate=2026-12-24T10:00:00\n"
        );
        assert_eq!(encode_trash_path("a(1)~b.jpg"), "a(1)~b.jpg");
    }

    #[test]
    fn collision_names_keep_the_extension() {
        assert_eq!(candidate_name("beach.jpg", 1), "beach.jpg");
        assert_eq!(candidate_name("beach.jpg", 2), "beach.2.jpg");
        assert_eq!(candidate_name("README", 3), "README.3");
        assert_eq!(candidate_name(".hidden", 2), ".hidden.2");
    }

    /// Trash and restore a real file (Linux: in a temporary data folder; Windows: in
    /// the real Recycle Bin, then restored).
    #[test]
    #[cfg(not(target_os = "macos"))]
    fn trash_then_undo() {
        let root = std::env::temp_dir().join(format!("kinora-trash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("photos")).unwrap();
        #[cfg(unix)]
        let trash = |p: &Path| imp::trash_with_home(p, Some(root.join("data")));
        let file = root.join("photos").join("beach 1.jpg");
        std::fs::write(&file, b"jpeg").unwrap();
        let first = trash(&file).unwrap();
        assert!(!file.exists());
        // A second file with the same name gets its own slot.
        std::fs::write(&file, b"second").unwrap();
        let second = trash(&file).unwrap();
        #[cfg(unix)]
        {
            assert!(first.trashed.starts_with(root.join("data/Trash/files")));
            assert_ne!(first.trashed, second.trashed);
            let info = std::fs::read_to_string(&first.info).unwrap();
            assert!(
                info.contains("Path=") && info.contains("beach%201.jpg"),
                "{info}"
            );
        }
        restore(&second).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"second");
        // Restoring over an existing file is refused, never overwritten.
        assert!(matches!(restore(&first), Err(TrashError::Occupied)));
        std::fs::remove_file(&file).unwrap();
        restore(&first).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"jpeg");
        #[cfg(unix)]
        assert!(!first.info.exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
