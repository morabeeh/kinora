//! Atomic file writes: write a temporary file in the same folder, flush it to disk, then
//! rename it over the target. A crash or full disk can never leave a half-written file.

use std::io::{self, Write as _};
use std::path::Path;

/// Writes `contents` to `path` atomically.
///
/// # Errors
/// Any I/O error; the original file (if any) is then untouched and the temp file removed.
pub fn atomic_write(path: &Path, contents: &[u8]) -> io::Result<()> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temp = dir.join(format!(".{name}.kinora-tmp-{}", std::process::id()));
    let result = (|| {
        let mut file = std::fs::File::create(&temp)?;
        file.write_all(contents)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_contents_and_leaves_no_temp() {
        let dir = std::env::temp_dir().join(format!("kinora-fs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.toml");
        atomic_write(&file, b"one").unwrap();
        atomic_write(&file, b"two").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"two");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        // Writing into a missing folder fails without side effects.
        assert!(atomic_write(&dir.join("missing/x"), b"x").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
