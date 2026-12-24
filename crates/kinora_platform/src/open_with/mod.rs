//! "Open with…" (brief §5.6): the applications registered for a file's type, launching
//! one of them, and the system's own app chooser ("Choose another app…").
//!
//! - Linux: freedesktop `.desktop` entries + `mimeapps.list` ([`desktop_entry`]), launched
//!   with their `Exec` field codes; the chooser is the desktop portal's `OpenFile` dialog.
//! - Windows: the Shell's association handlers (`SHAssocEnumHandlers`, what Explorer's
//!   own "Open with" menu shows); the chooser is `SHOpenWithDialog`.
//! - macOS (v1.1): only the default application (`open`), compile-checked.
//!
//! Every function here may touch the disk or the shell: call them off the UI thread.

#[cfg(not(windows))]
mod child_env;
pub mod desktop_entry;
#[cfg(all(unix, not(target_os = "macos")))]
pub mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod win;

use std::path::Path;

/// Kinora's application ID (reverse DNS, also the `.desktop` file name and Flatpak ID).
pub const APP_ID: &str = "io.github.morabeeh.Kinora";

/// An application that can open the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    /// Stable ID used to launch it and to remember it (desktop file ID on Linux, the
    /// handler's program path or app ID on Windows).
    pub id: String,
    /// Display name ("VLC media player").
    pub name: String,
}

/// What the "Open with" menu offers for one file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppList {
    /// Applications, the system default first.
    pub apps: Vec<App>,
    /// The ID of the system default, when known.
    pub default: Option<String>,
    /// The OS has its own app chooser ("Choose another app…").
    pub can_choose_other: bool,
}

/// Why opening with another app failed.
#[derive(Debug, thiserror::Error)]
pub enum OpenWithError {
    /// The app was uninstalled since the menu was built.
    #[error("that app is no longer installed")]
    NotInstalled,
    /// Starting the program failed.
    #[error("could not start the app: {0}")]
    Launch(#[source] std::io::Error),
    /// The desktop portal (Linux) refused or is missing.
    #[error("the system app chooser is not available: {0}")]
    Portal(String),
    /// A Windows shell call failed.
    #[error("the Windows shell refused: {0}")]
    Shell(String),
    /// Not available on this OS.
    #[error("not available on this system")]
    Unsupported,
}

/// The applications for `file` (by its extension's MIME type). Never fails: an unknown
/// type or a broken registry just gives fewer entries.
#[must_use]
pub fn apps_for(file: &Path) -> AppList {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let ext = file.extension().and_then(|e| e.to_str()).unwrap_or("");
        let Some(mime) = kinora_core::file_actions::mime_type(ext) else {
            return AppList {
                can_choose_other: true,
                ..AppList::default()
            };
        };
        linux::apps_for(&kinora_core::file_actions::mime_aliases(mime))
    }
    #[cfg(windows)]
    {
        win::apps_for(file)
    }
    #[cfg(target_os = "macos")]
    {
        macos::apps_for(file)
    }
}

/// Opens `file` with the app `id` from [`apps_for`].
///
/// # Errors
/// The app is gone or could not be started.
pub fn launch(id: &str, file: &Path) -> Result<(), OpenWithError> {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        linux::launch(id, file)
    }
    #[cfg(windows)]
    {
        win::launch(id, file)
    }
    #[cfg(target_os = "macos")]
    {
        macos::launch(id, file)
    }
}

/// Shows the OS's own "Open with" chooser for `file`. `parent`: the native window
/// (X11 window ID / `HWND`) the chooser belongs to. Blocks until the chooser closes on
/// Windows; returns as soon as the portal took the request on Linux.
///
/// # Errors
/// No chooser on this system, or it refused.
pub fn choose_other(file: &Path, parent: Option<u64>) -> Result<(), OpenWithError> {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        linux::choose_other(file, parent)
    }
    #[cfg(windows)]
    {
        win::choose_other(file, parent)
    }
    #[cfg(target_os = "macos")]
    {
        let _ = (file, parent);
        Err(OpenWithError::Unsupported)
    }
}

/// Initialises COM on the calling thread until the returned guard drops (Windows).
#[cfg(windows)]
pub(crate) fn windows_com() -> win::Com {
    win::Com::init()
}

/// Gives `command` the environment the desktop gave us: when Kinora runs from an
/// `AppImage`, the bundle's library and plugin paths must not reach other programs
/// ([`child_env`]). No change otherwise. Use it for every program Kinora starts.
#[cfg(not(windows))]
pub(crate) fn clean_child_env(command: &mut std::process::Command) {
    child_env::clean(command);
}

/// Starts a program without a console and without waiting for it; a helper thread reaps
/// it when it exits (so no zombie processes are left on Unix). The program gets the
/// original desktop environment, not the `AppImage`'s ([`clean_child_env`]).
#[cfg(not(windows))]
pub(crate) fn spawn_detached(mut command: std::process::Command) -> Result<(), OpenWithError> {
    use std::process::Stdio;
    clean_child_env(&mut command);
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(OpenWithError::Launch)?;
    let reaper = std::thread::Builder::new()
        .name("child-reaper".into())
        .spawn(move || {
            let _ = child.wait();
        });
    if let Err(err) = reaper {
        tracing::debug!(%err, "no reaper thread; the child is left to the OS");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing_never_panics() {
        let _ = apps_for(Path::new("/nonexistent/photo.jpg"));
        let _ = apps_for(Path::new("no-extension"));
    }

    // macOS `open -a` reports a missing app only after it started (asynchronously).
    #[test]
    #[cfg(not(target_os = "macos"))]
    fn launching_an_unknown_app_fails_cleanly() {
        let err = launch("no-such-app.desktop", Path::new("/tmp/x.jpg"));
        assert!(err.is_err());
    }
}
