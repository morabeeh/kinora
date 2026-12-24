//! Desktop shell actions (brief §5.6): show a file in the file manager, and set a picture
//! as the desktop wallpaper.
//!
//! - Show in folder: Linux asks the file manager over D-Bus
//!   (`org.freedesktop.FileManager1.ShowItems`: Nemo, Nautilus, Dolphin, Caja, Thunar all
//!   implement it) and falls back to opening the folder with `xdg-open`; Windows uses
//!   `SHOpenFolderAndSelectItems` (Explorer, file selected); macOS `open -R` (Finder).
//! - Wallpaper: the picture is first copied to Kinora's data folder, so renaming or
//!   deleting the original later doesn't break the desktop background. Linux sets it with
//!   `gsettings` (Cinnamon, GNOME, MATE) or `plasma-apply-wallpaperimage` (KDE); Windows
//!   uses `SystemParametersInfoW(SPI_SETDESKWALLPAPER)`; macOS (v1.1) asks Finder.
//!
//! All of these may block for a moment: call them off the UI thread.

use std::path::{Path, PathBuf};

/// Why a shell action failed.
#[derive(Debug, thiserror::Error)]
pub enum ShellError {
    /// The desktop has no way to do this that Kinora knows.
    #[error("this desktop doesn't support it")]
    Unsupported,
    /// A helper program or OS call failed.
    #[error("{0}")]
    Failed(String),
    /// File-system error (copying the wallpaper).
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

/// Formats every supported desktop can use as a wallpaper directly; the app converts
/// anything else (HEIC, AVIF, JPEG XL, WebP…) to JPEG first.
pub const WALLPAPER_FORMATS: &[&str] = &["jpg", "jpeg", "png", "bmp"];

/// Opens the file manager with `file` selected.
///
/// # Errors
/// No file manager could be started.
pub fn show_in_folder(file: &Path) -> Result<(), ShellError> {
    imp::show_in_folder(file)
}

/// Sets `picture` (one of [`WALLPAPER_FORMATS`]) as the desktop wallpaper, via a copy in
/// Kinora's data folder. Returns the copy's path.
///
/// # Errors
/// The copy failed, or the desktop isn't supported.
pub fn set_wallpaper(picture: &Path) -> Result<PathBuf, ShellError> {
    let dir = crate::paths::data_dir()
        .ok_or(ShellError::Unsupported)?
        .join("wallpaper");
    let copy = stable_copy(picture, &dir)?;
    imp::set_wallpaper(&copy)?;
    tracing::info!(path = %copy.display(), "wallpaper set");
    Ok(copy)
}

/// Copies `picture` into `dir` under a new name (desktops ignore a change to the same
/// path) and removes the copies made before.
fn stable_copy(picture: &Path, dir: &Path) -> Result<PathBuf, ShellError> {
    std::fs::create_dir_all(dir)?;
    let ext = picture
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("jpg")
        .to_ascii_lowercase();
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let target = dir.join(format!("wallpaper-{stamp}.{ext}"));
    let bytes = std::fs::read(picture)?;
    crate::fs::atomic_write(&target, &bytes)?;
    if let Ok(read) = std::fs::read_dir(dir) {
        for old in read.filter_map(Result::ok).map(|e| e.path()) {
            let is_old = old != target
                && old
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("wallpaper-"));
            if is_old {
                let _ = std::fs::remove_file(old);
            }
        }
    }
    Ok(target)
}

/// Which wallpaper mechanism a Linux desktop (from `XDG_CURRENT_DESKTOP`) uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxDesktop {
    /// Cinnamon (Linux Mint): `org.cinnamon.desktop.background`.
    Cinnamon,
    /// GNOME, Unity, Budgie, Pantheon: `org.gnome.desktop.background` (+ `-dark`).
    Gnome,
    /// MATE: `org.mate.background picture-filename`.
    Mate,
    /// KDE Plasma: `plasma-apply-wallpaperimage`.
    Kde,
    /// Anything else (Xfce, `LXQt`, tiling WMs): not supported yet.
    Other,
}

impl LinuxDesktop {
    /// Classifies `XDG_CURRENT_DESKTOP` (colon-separated, e.g. `X-Cinnamon`, `ubuntu:GNOME`).
    #[must_use]
    pub fn from_current_desktop(value: &str) -> Self {
        let parts: Vec<String> = value.split(':').map(str::to_ascii_lowercase).collect();
        let has = |name: &str| parts.iter().any(|p| p == name || p == &format!("x-{name}"));
        if has("cinnamon") {
            Self::Cinnamon
        } else if has("mate") {
            Self::Mate
        } else if has("kde") {
            Self::Kde
        } else if has("gnome") || has("unity") || has("budgie") || has("pantheon") {
            Self::Gnome
        } else {
            Self::Other
        }
    }

    /// The commands that set `picture` as wallpaper on this desktop.
    #[must_use]
    pub fn commands(self, picture: &Path) -> Vec<Vec<String>> {
        let uri = crate::open_with::desktop_entry::file_uri(picture);
        let path = picture.to_string_lossy().into_owned();
        let gsettings = |schema: &str, key: &str, value: &str| {
            vec![
                "gsettings".to_owned(),
                "set".to_owned(),
                schema.to_owned(),
                key.to_owned(),
                value.to_owned(),
            ]
        };
        match self {
            Self::Cinnamon => vec![gsettings(
                "org.cinnamon.desktop.background",
                "picture-uri",
                &uri,
            )],
            Self::Gnome => vec![
                gsettings("org.gnome.desktop.background", "picture-uri", &uri),
                gsettings("org.gnome.desktop.background", "picture-uri-dark", &uri),
            ],
            Self::Mate => vec![gsettings("org.mate.background", "picture-filename", &path)],
            Self::Kde => vec![vec!["plasma-apply-wallpaperimage".to_owned(), path]],
            Self::Other => Vec::new(),
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    use std::path::Path;
    use std::process::{Command, Stdio};

    use super::{LinuxDesktop, ShellError};

    fn run(args: &[String]) -> Result<(), ShellError> {
        let (program, rest) = args.split_first().ok_or(ShellError::Unsupported)?;
        let mut command = Command::new(program);
        crate::open_with::clean_child_env(&mut command);
        let status = command
            .args(rest)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| ShellError::Failed(format!("{program}: {e}")))?;
        if status.success() {
            Ok(())
        } else {
            Err(ShellError::Failed(format!(
                "{program} exited with {status}"
            )))
        }
    }

    pub(super) fn show_in_folder(file: &Path) -> Result<(), ShellError> {
        let uri = crate::open_with::desktop_entry::file_uri(file);
        let dbus = zbus::blocking::Connection::session().and_then(|c| {
            c.call_method(
                Some("org.freedesktop.FileManager1"),
                "/org/freedesktop/FileManager1",
                Some("org.freedesktop.FileManager1"),
                "ShowItems",
                &(vec![uri.as_str()], ""),
            )
        });
        match dbus {
            Ok(_) => Ok(()),
            Err(err) => {
                tracing::info!(%err, "FileManager1 not available; opening the folder");
                let folder = file.parent().unwrap_or(file);
                let mut cmd = Command::new("xdg-open");
                cmd.arg(folder);
                crate::open_with::spawn_detached(cmd).map_err(|e| ShellError::Failed(e.to_string()))
            }
        }
    }

    pub(super) fn set_wallpaper(picture: &Path) -> Result<(), ShellError> {
        let desktop = LinuxDesktop::from_current_desktop(
            &std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
        );
        let commands = desktop.commands(picture);
        if commands.is_empty() {
            return Err(ShellError::Unsupported);
        }
        for command in &commands {
            run(command)?;
        }
        Ok(())
    }
}

#[cfg(windows)]
mod imp {
    #![allow(
        unsafe_code,
        reason = "Shell and SystemParametersInfoW calls; each block has a SAFETY comment"
    )]

    use std::os::windows::ffi::OsStrExt as _;
    use std::path::Path;

    use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems};
    use windows::core::HSTRING;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SystemParametersInfoW,
    };

    use super::ShellError;

    pub(super) fn show_in_folder(file: &Path) -> Result<(), ShellError> {
        let _com = crate::open_with::windows_com();
        let path = HSTRING::from(file.as_os_str());
        // SAFETY: valid wide string; the returned ID list is freed below.
        let pidl = unsafe { ILCreateFromPathW(&path) };
        if pidl.is_null() {
            return Err(ShellError::Failed("the file was not found".into()));
        }
        // SAFETY: `pidl` is a valid absolute ID list; zero children means "select it".
        let result = unsafe { SHOpenFolderAndSelectItems(pidl, None, 0) };
        // SAFETY: allocated by ILCreateFromPathW above and not used afterwards.
        unsafe { ILFree(Some(pidl.cast_const())) };
        result.map_err(|e| ShellError::Failed(e.message()))
    }

    pub(super) fn set_wallpaper(picture: &Path) -> Result<(), ShellError> {
        let mut wide: Vec<u16> = picture.as_os_str().encode_wide().collect();
        wide.push(0);
        // SAFETY: SPI_SETDESKWALLPAPER reads a NUL-terminated wide path, which lives for
        // the whole call.
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_SETDESKWALLPAPER,
                0,
                wide.as_mut_ptr().cast(),
                SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
            )
        };
        if ok == 0 {
            return Err(ShellError::Failed(
                std::io::Error::last_os_error().to_string(),
            ));
        }
        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::path::Path;
    use std::process::Command;

    use super::ShellError;

    pub(super) fn show_in_folder(file: &Path) -> Result<(), ShellError> {
        let mut cmd = Command::new("open");
        cmd.arg("-R").arg(file);
        crate::open_with::spawn_detached(cmd).map_err(|e| ShellError::Failed(e.to_string()))
    }

    pub(super) fn set_wallpaper(picture: &Path) -> Result<(), ShellError> {
        let path = picture
            .to_string_lossy()
            .replace('\\', "\\\\")
            .replace('"', "\\\"");
        let script = format!(
            "tell application \"System Events\" to tell every desktop to set picture to \"{path}\""
        );
        let status = Command::new("osascript")
            .args(["-e", &script])
            .status()
            .map_err(|e| ShellError::Failed(e.to_string()))?;
        if status.success() {
            Ok(())
        } else {
            Err(ShellError::Failed(format!(
                "osascript exited with {status}"
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_desktops() {
        use LinuxDesktop as D;
        assert_eq!(D::from_current_desktop("X-Cinnamon"), D::Cinnamon);
        assert_eq!(D::from_current_desktop("ubuntu:GNOME"), D::Gnome);
        assert_eq!(D::from_current_desktop("MATE"), D::Mate);
        assert_eq!(D::from_current_desktop("KDE"), D::Kde);
        assert_eq!(D::from_current_desktop("XFCE"), D::Other);
        assert_eq!(D::from_current_desktop(""), D::Other);
    }

    #[test]
    fn cinnamon_command() {
        let cmds = LinuxDesktop::Cinnamon
            .commands(Path::new("/home/me/.local/share/kinora/wallpaper/w 1.jpg"));
        assert_eq!(
            cmds,
            [[
                "gsettings",
                "set",
                "org.cinnamon.desktop.background",
                "picture-uri",
                "file:///home/me/.local/share/kinora/wallpaper/w%201.jpg"
            ]]
        );
        assert_eq!(LinuxDesktop::Gnome.commands(Path::new("/a.png")).len(), 2);
    }

    #[test]
    fn stable_copy_replaces_older_copies() {
        let dir = std::env::temp_dir().join(format!("kinora-wall-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("Beach.JPG");
        std::fs::write(&source, b"jpeg").unwrap();
        let store = dir.join("store");
        let first = stable_copy(&source, &store).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        let second = stable_copy(&source, &store).unwrap();
        assert_ne!(first, second);
        assert!(!first.exists() && second.exists());
        assert_eq!(second.extension().unwrap(), "jpg");
        assert_eq!(std::fs::read(&second).unwrap(), b"jpeg");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
