//! Desktop accessibility preferences: "reduce motion" and high contrast (`UI_SPEC.md` D15, §5.1).
//!
//! - Linux: GNOME/Cinnamon keep "enable animations" in `GSettings`; we ask the `gsettings`
//!   tool (present on every GNOME/Cinnamon/MATE desktop) instead of linking `GLib`. High
//!   contrast has no portable signal on Linux, so it is reported as off.
//! - Windows: `SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION / SPI_GETHIGHCONTRAST)`.
//! - macOS: not read yet (v1.1).
//!
//! Spawning `gsettings` takes a few milliseconds: call [`read`] off the UI thread.
#![cfg_attr(
    windows,
    allow(
        unsafe_code,
        reason = "SystemParametersInfoW is a C API; the block only passes owned out-buffers"
    )
)]

/// What the desktop asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DesktopPrefs {
    /// `Some(false)` when the user turned animations off; `None` when unknown.
    pub animations: Option<bool>,
    /// A high-contrast theme is active (Windows only).
    pub high_contrast: bool,
}

/// Reads the desktop preferences. Never fails: unknown values stay `None`/`false`.
#[must_use]
pub fn read() -> DesktopPrefs {
    imp::read()
}

/// Parses `gsettings get … enable-animations` output (`true` / `false`).
#[must_use]
pub fn parse_gsettings_bool(output: &str) -> Option<bool> {
    match output.trim() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    use super::{DesktopPrefs, parse_gsettings_bool};

    fn gsettings(schema: &str, key: &str) -> Option<bool> {
        let mut command = std::process::Command::new("gsettings");
        crate::open_with::clean_child_env(&mut command);
        let output = command
            .args(["get", schema, key])
            .stderr(std::process::Stdio::null())
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        parse_gsettings_bool(&String::from_utf8_lossy(&output.stdout))
    }

    pub(super) fn read() -> DesktopPrefs {
        // Cinnamon (Linux Mint) honours the GNOME key too; GNOME first, then Cinnamon's own.
        let animations = gsettings("org.gnome.desktop.interface", "enable-animations")
            .or_else(|| gsettings("org.cinnamon.desktop.interface", "enable-animations"));
        DesktopPrefs {
            animations,
            high_contrast: false,
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::DesktopPrefs;
    use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST, SystemParametersInfoW,
    };

    pub(super) fn read() -> DesktopPrefs {
        let mut animations: i32 = 1;
        // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL into the pointed-to i32, which
        // lives for the whole call.
        let ok_anim = unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                (&raw mut animations).cast(),
                0,
            )
        };
        let mut contrast = HIGHCONTRASTW {
            cbSize: u32::try_from(std::mem::size_of::<HIGHCONTRASTW>()).unwrap_or(0),
            dwFlags: 0,
            lpszDefaultScheme: std::ptr::null_mut(),
        };
        // SAFETY: SPI_GETHIGHCONTRAST fills the HIGHCONTRASTW struct whose cbSize we set;
        // the struct lives for the whole call.
        let ok_contrast = unsafe {
            SystemParametersInfoW(
                SPI_GETHIGHCONTRAST,
                contrast.cbSize,
                (&raw mut contrast).cast(),
                0,
            )
        };
        DesktopPrefs {
            animations: (ok_anim != 0).then_some(animations != 0),
            high_contrast: ok_contrast != 0 && (contrast.dwFlags & HCF_HIGHCONTRASTON) != 0,
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::DesktopPrefs;

    pub(super) fn read() -> DesktopPrefs {
        DesktopPrefs::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gsettings_output() {
        assert_eq!(parse_gsettings_bool("true\n"), Some(true));
        assert_eq!(parse_gsettings_bool("false"), Some(false));
        assert_eq!(parse_gsettings_bool("No such schema"), None);
    }

    #[test]
    fn read_never_panics() {
        let _ = read();
    }
}
