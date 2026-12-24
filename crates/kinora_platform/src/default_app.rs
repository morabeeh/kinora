//! File-type registration and the "Set Kinora as default viewer…" helper (brief §5.6).
//!
//! Registration makes Kinora *appear* in the system's "Open with" lists without taking
//! over any type; only the explicit helper changes defaults, and only for photos.
//!
//! - Linux: a `.desktop` entry with our MIME types (installed by the packages in Phase 7;
//!   for portable/dev runs [`register`] writes a user copy pointing at the running
//!   program). The helper writes `[Default Applications]` in the user's
//!   `~/.config/mimeapps.list`, which Nemo, Nautilus and `xdg-open` all read.
//! - Windows: per-user registration under `HKCU\Software\Classes` (a `Kinora.Media` `ProgID`
//!   listed in each extension's `OpenWithProgids`, plus Capabilities and
//!   `RegisteredApplications`). Windows doesn't let programs set defaults, so the helper
//!   opens Settings → Default apps on Kinora's page.
//! - macOS (v1.1): `Info.plist` document types (packaging); no helper.

use std::path::Path;

use kinora_core::file_actions::mime_type;
use kinora_core::media::{IMAGE_EXTENSIONS, VIDEO_EXTENSIONS};

use crate::open_with::APP_ID;
use crate::shell::ShellError;

/// What the helper did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefaultOutcome {
    /// Kinora is now the default for photos (Linux).
    Done,
    /// The OS's own default-apps page was opened for the user to finish (Windows).
    SettingsOpened,
}

/// Whether this OS has the helper (the Settings row is hidden otherwise).
#[must_use]
pub const fn helper_available() -> bool {
    !cfg!(target_os = "macos")
}

/// Every MIME type Kinora opens (photos first), without duplicates.
#[must_use]
pub fn all_mime_types() -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for ext in IMAGE_EXTENSIONS.iter().chain(VIDEO_EXTENSIONS) {
        if let Some(m) = mime_type(ext)
            && !out.contains(&m)
        {
            out.push(m);
        }
    }
    out
}

/// The photo MIME types the helper makes Kinora the default for.
#[must_use]
pub fn photo_mime_types() -> Vec<&'static str> {
    all_mime_types()
        .into_iter()
        .filter(|m| m.starts_with("image/"))
        .collect()
}

/// The `.desktop` entry for a Kinora program at `exe` (the packaged one uses `kinora`).
#[must_use]
pub fn desktop_entry_text(exe: &str) -> String {
    let quoted = if exe.contains([' ', '"', '\\', '$', '`']) {
        let escaped = exe
            .replace('\\', "\\\\\\\\")
            .replace('"', "\\\\\"")
            .replace('$', "\\\\$")
            .replace('`', "\\\\`");
        format!("\"{escaped}\"")
    } else {
        exe.to_owned()
    };
    let mut mimes = all_mime_types().join(";");
    mimes.push(';');
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Kinora\n\
         GenericName=Photo and video viewer\n\
         Comment=View photos and videos quickly\n\
         Exec={quoted} %F\n\
         Icon={APP_ID}\n\
         Terminal=false\n\
         Categories=Graphics;Viewer;AudioVideo;Player;\n\
         Keywords=photo;picture;image;video;viewer;\n\
         StartupNotify=true\n\
         MimeType={mimes}\n"
    )
}

/// Sets `id` as the default for `mimes` in the text of a `mimeapps.list`, keeping every
/// other line (and the other groups) as they were.
#[must_use]
pub fn set_defaults_in(text: &str, id: &str, mimes: &[&str]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut in_defaults = false;
    let mut saw_defaults = false;
    let mut pending: Vec<&str> = mimes.to_vec();
    let flush = |out: &mut Vec<String>, pending: &mut Vec<&str>| {
        // Insert before trailing blank lines of the group.
        let at = out
            .iter()
            .rposition(|l| !l.trim().is_empty())
            .map_or(out.len(), |i| i + 1);
        for (offset, mime) in pending.drain(..).enumerate() {
            out.insert(at + offset, format!("{mime}={id};"));
        }
    };
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            if in_defaults {
                flush(&mut out, &mut pending);
            }
            in_defaults = trimmed == "[Default Applications]";
            saw_defaults |= in_defaults;
            out.push(line.to_owned());
            continue;
        }
        if in_defaults
            && let Some((key, _)) = trimmed.split_once('=')
            && let Some(at) = pending.iter().position(|m| *m == key.trim())
        {
            let mime = pending.remove(at);
            out.push(format!("{mime}={id};"));
            continue;
        }
        out.push(line.to_owned());
    }
    if in_defaults {
        flush(&mut out, &mut pending);
    }
    if !saw_defaults {
        if out.last().is_some_and(|l| !l.trim().is_empty()) {
            out.push(String::new());
        }
        out.push("[Default Applications]".to_owned());
        out.extend(pending.iter().map(|m| format!("{m}={id};")));
    }
    let mut text = out.join("\n");
    text.push('\n');
    text
}

/// Makes sure Kinora is listed in the system's "Open with" (portable/dev runs; the
/// packages install their own registration). Never changes a default.
///
/// # Errors
/// The registration could not be written.
pub fn register() -> Result<(), ShellError> {
    #[cfg(not(target_os = "macos"))]
    {
        imp::register()
    }
    // macOS registers through the app bundle's Info.plist (packaging).
    #[cfg(target_os = "macos")]
    {
        Ok(())
    }
}

/// "Set Kinora as default viewer…".
///
/// # Errors
/// The registration or the defaults could not be written, or no settings page opened.
pub fn make_default() -> Result<DefaultOutcome, ShellError> {
    register()?;
    imp::make_default()
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    use std::path::PathBuf;

    use super::{DefaultOutcome, desktop_entry_text, photo_mime_types, set_defaults_in};
    use crate::open_with::APP_ID;
    use crate::open_with::linux::XdgDirs;
    use crate::shell::ShellError;

    fn desktop_file_name() -> String {
        format!("{APP_ID}.desktop")
    }

    pub(super) fn register() -> Result<(), ShellError> {
        let dirs = XdgDirs::from_env();
        let name = desktop_file_name();
        let user_dir = dirs
            .data
            .first()
            .map(|d| d.join("applications"))
            .ok_or(ShellError::Unsupported)?;
        let user_file = user_dir.join(&name);
        // An installed (system or Flatpak) entry: nothing to do. A user entry we wrote
        // earlier is refreshed, in case the program moved.
        let installed = dirs
            .data
            .iter()
            .skip(1)
            .any(|d| d.join("applications").join(&name).is_file());
        if installed {
            return Ok(());
        }
        let exe: PathBuf = std::env::var_os("APPIMAGE")
            .map(PathBuf::from)
            .or_else(|| std::env::current_exe().ok())
            .ok_or(ShellError::Unsupported)?;
        std::fs::create_dir_all(&user_dir)?;
        crate::fs::atomic_write(
            &user_file,
            desktop_entry_text(&exe.to_string_lossy()).as_bytes(),
        )?;
        tracing::info!(path = %user_file.display(), "registered Kinora for its file types");
        Ok(())
    }

    pub(super) fn make_default() -> Result<DefaultOutcome, ShellError> {
        let dirs = XdgDirs::from_env();
        let file = dirs
            .config
            .first()
            .map(|c| c.join("mimeapps.list"))
            .ok_or(ShellError::Unsupported)?;
        let old = std::fs::read_to_string(&file).unwrap_or_default();
        let new = set_defaults_in(&old, &desktop_file_name(), &photo_mime_types());
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        crate::fs::atomic_write(&file, new.as_bytes())?;
        tracing::info!(path = %file.display(), "Kinora is now the default for photos");
        Ok(DefaultOutcome::Done)
    }
}

#[cfg(windows)]
mod imp {
    #![allow(
        unsafe_code,
        reason = "registry and ShellExecuteW calls; each block has a SAFETY comment"
    )]

    use std::os::windows::ffi::OsStrExt as _;

    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
        RegCreateKeyExW, RegSetValueExW,
    };

    use super::DefaultOutcome;
    use crate::shell::ShellError;
    use kinora_core::media::{IMAGE_EXTENSIONS, VIDEO_EXTENSIONS};

    /// The registry root (tests use their own).
    pub(crate) const ROOT: &str = r"Software";
    const PROG_ID: &str = "Kinora.Media";
    const APP_NAME: &str = "Kinora";

    fn wide(text: &str) -> Vec<u16> {
        std::ffi::OsStr::new(text)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    /// Writes one string value (`name` = "" for the key's default value).
    pub(crate) fn set_value(path: &str, name: &str, value: &str) -> Result<(), ShellError> {
        let key_path = wide(path);
        let mut key: HKEY = std::ptr::null_mut();
        // SAFETY: valid NUL-terminated strings and out-pointer; the key is closed below.
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                key_path.as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                std::ptr::null(),
                &raw mut key,
                std::ptr::null_mut(),
            )
        };
        if status != ERROR_SUCCESS {
            return Err(ShellError::Failed(format!(
                "registry {path}: error {status}"
            )));
        }
        let name_w = wide(name);
        let data = wide(value);
        let bytes = u32::try_from(data.len() * 2).unwrap_or(0);
        // SAFETY: `key` is open; `data` is a NUL-terminated wide string of `bytes` bytes.
        let status = unsafe {
            RegSetValueExW(
                key,
                if name.is_empty() {
                    std::ptr::null()
                } else {
                    name_w.as_ptr()
                },
                0,
                REG_SZ,
                data.as_ptr().cast(),
                bytes,
            )
        };
        // SAFETY: closes the key opened above.
        unsafe { RegCloseKey(key) };
        if status != ERROR_SUCCESS {
            return Err(ShellError::Failed(format!(
                "registry {path}\\{name}: error {status}"
            )));
        }
        Ok(())
    }

    /// Per-user registration under `root` (normally `Software`).
    pub(crate) fn register_under(root: &str, exe: &str) -> Result<(), ShellError> {
        let classes = format!(r"{root}\Classes");
        let prog = format!(r"{classes}\{PROG_ID}");
        set_value(&prog, "", "Kinora photo or video")?;
        set_value(&format!(r"{prog}\DefaultIcon"), "", &format!("\"{exe}\",0"))?;
        set_value(
            &format!(r"{prog}\shell\open\command"),
            "",
            &format!("\"{exe}\" \"%1\""),
        )?;
        let caps = format!(r"{root}\{APP_NAME}\Capabilities");
        set_value(&caps, "ApplicationName", APP_NAME)?;
        set_value(
            &caps,
            "ApplicationDescription",
            "A fast, private photo and video viewer",
        )?;
        for ext in IMAGE_EXTENSIONS.iter().chain(VIDEO_EXTENSIONS) {
            let dotted = format!(".{ext}");
            set_value(&format!(r"{caps}\FileAssociations"), &dotted, PROG_ID)?;
            // Listed in "Open with", never made the default.
            set_value(&format!(r"{classes}\{dotted}\OpenWithProgids"), PROG_ID, "")?;
        }
        set_value(
            &format!(r"{root}\RegisteredApplications"),
            APP_NAME,
            &format!(r"Software\{APP_NAME}\Capabilities"),
        )?;
        Ok(())
    }

    fn notify_shell() {
        use windows_sys::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
        // SAFETY: SHCNE_ASSOCCHANGED takes no item pointers.
        unsafe {
            SHChangeNotify(
                i32::try_from(SHCNE_ASSOCCHANGED).unwrap_or(0x0800_0000),
                SHCNF_IDLIST,
                std::ptr::null(),
                std::ptr::null(),
            );
        }
    }

    pub(super) fn register() -> Result<(), ShellError> {
        let exe = std::env::current_exe()?;
        register_under(ROOT, &exe.to_string_lossy())?;
        notify_shell();
        Ok(())
    }

    pub(super) fn make_default() -> Result<DefaultOutcome, ShellError> {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let open = wide("open");
        let target = wide(&format!(
            "ms-settings:defaultapps?registeredAppUser={APP_NAME}"
        ));
        // SAFETY: valid NUL-terminated strings; no parent window.
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                open.as_ptr(),
                target.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        // ShellExecuteW returns a value > 32 on success.
        if result.addr() <= 32 {
            return Err(ShellError::Failed("could not open Settings".into()));
        }
        Ok(DefaultOutcome::SettingsOpened)
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::DefaultOutcome;
    use crate::shell::ShellError;

    pub(super) fn make_default() -> Result<DefaultOutcome, ShellError> {
        Err(ShellError::Unsupported)
    }
}

/// Whether `path` is Kinora's own desktop entry file name.
#[must_use]
pub fn is_own_entry(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n == format!("{APP_ID}.desktop"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open_with::desktop_entry;

    #[test]
    fn mime_lists() {
        let all = all_mime_types();
        assert!(all.contains(&"image/jpeg") && all.contains(&"video/mp4"));
        let unique: std::collections::HashSet<_> = all.iter().collect();
        assert_eq!(unique.len(), all.len());
        assert!(photo_mime_types().iter().all(|m| m.starts_with("image/")));
    }

    #[test]
    fn our_entry_parses_and_launches_the_file() {
        for exe in ["/usr/bin/kinora", "/home/me/My Apps/kinora \"x\".AppImage"] {
            let text = desktop_entry_text(exe);
            let entry = desktop_entry::parse("k.desktop", &text, Path::new("/x"), &[]).unwrap();
            assert_eq!(entry.exec.first().map(String::as_str), Some(exe));
            assert!(entry.mime_types.contains(&"image/heic".to_owned()));
            let cmd = desktop_entry::command_for(&entry, Path::new("/p/a b.jpg"));
            assert_eq!(cmd, [exe, "/p/a b.jpg"]);
        }
    }

    #[test]
    fn defaults_are_merged_into_mimeapps_list() {
        let old = "[Added Associations]\nimage/png=gimp.desktop;\n\n\
                   [Default Applications]\nimage/jpeg=eog.desktop\nvideo/mp4=vlc.desktop;\n\n\
                   [Removed Associations]\nimage/gif=x.desktop;\n";
        let new = set_defaults_in(old, "k.desktop", &["image/jpeg", "image/png"]);
        assert_eq!(
            new,
            "[Added Associations]\nimage/png=gimp.desktop;\n\n\
             [Default Applications]\nimage/jpeg=k.desktop;\nvideo/mp4=vlc.desktop;\nimage/png=k.desktop;\n\n\
             [Removed Associations]\nimage/gif=x.desktop;\n"
        );
        let parsed = desktop_entry::MimeApps::parse(&new);
        assert_eq!(parsed.default["image/png"], ["k.desktop"]);
        assert_eq!(parsed.added["image/png"], ["gimp.desktop"]);
        // No file yet / no group yet.
        assert_eq!(
            set_defaults_in("", "k.desktop", &["image/gif"]),
            "[Default Applications]\nimage/gif=k.desktop;\n"
        );
        assert_eq!(
            set_defaults_in("[Added Associations]\na=b;\n", "k.desktop", &["image/gif"]),
            "[Added Associations]\na=b;\n\n[Default Applications]\nimage/gif=k.desktop;\n"
        );
    }

    /// The `.desktop` file the packages install must be the one the app writes for
    /// portable runs (with `Exec=kinora`). `KINORA_WRITE_PACKAGING=1` regenerates it.
    #[test]
    fn packaged_desktop_file_matches() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../packaging/linux")
            .join(format!("{APP_ID}.desktop"));
        let expected = desktop_entry_text("kinora");
        if std::env::var_os("KINORA_WRITE_PACKAGING").is_some() {
            std::fs::write(&path, &expected).unwrap();
        }
        let actual = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            actual, expected,
            "regenerate with KINORA_WRITE_PACKAGING=1 cargo test -p kinora_platform"
        );
    }

    /// The Windows installer registers every extension the app lists.
    #[test]
    fn windows_installer_lists_every_extension() {
        let nsh = include_str!("../../../packaging/windows/extensions.nsh");
        for ext in IMAGE_EXTENSIONS.iter().chain(VIDEO_EXTENSIONS) {
            assert!(
                nsh.contains(&format!("!insertmacro Assoc {ext}\n")),
                "{ext}"
            );
            assert!(
                nsh.contains(&format!("!insertmacro Unassoc {ext}\n")),
                "{ext}"
            );
        }
    }

    #[test]
    fn own_entry_name() {
        assert!(is_own_entry(Path::new(
            "/usr/share/applications/io.github.morabeeh.Kinora.desktop"
        )));
        assert!(!is_own_entry(Path::new("/x/vlc.desktop")));
    }

    #[cfg(windows)]
    #[test]
    fn registers_under_a_test_key() {
        let root = format!(r"Software\KinoraTest{}", std::process::id());
        imp::register_under(&root, r"C:\Program Files\Kinora\kinora.exe").unwrap();
        imp::set_value(&root, "check", "ok").unwrap();
        // Clean up: remove the whole test tree.
        let status = std::process::Command::new("reg")
            .args(["delete", &format!(r"HKCU\{root}"), "/f"])
            .status()
            .unwrap();
        assert!(status.success());
    }
}
