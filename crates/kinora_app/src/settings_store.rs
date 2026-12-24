//! Loading and saving `settings.toml` (atomic writes; a broken file never blocks startup).

use std::path::{Path, PathBuf};

use kinora_core::settings::Settings;

fn path() -> Option<PathBuf> {
    kinora_platform::paths::config_dir().map(|d| d.join("settings.toml"))
}

/// Loads settings, falling back to defaults (and logging why) on any problem.
#[must_use]
pub fn load() -> Settings {
    path().map_or_else(Settings::default, |path| load_from(&path))
}

fn load_from(path: &Path) -> Settings {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            let (settings, error) = Settings::from_toml(&text);
            if let Some(error) = error {
                tracing::warn!(%error, path = %path.display(), "settings file has problems; those values use defaults");
                // Nothing could be kept (not TOML at all, or every value broken): the
                // defaults are saved over the file at exit, so keep the user's copy.
                if settings.to_toml().ok() == Settings::default().to_toml().ok() {
                    back_up(path);
                }
            }
            settings
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Settings::default(),
        Err(err) => {
            // E.g. not UTF-8 (a hand edit in another encoding): same as above.
            tracing::warn!(%err, "could not read settings; using defaults");
            back_up(path);
            Settings::default()
        }
    }
}

/// Copies an unusable settings file to `settings.toml.broken` next to it (QA APP-02: the
/// file was silently replaced by defaults when the app quit).
fn back_up(path: &Path) {
    let mut name = path.as_os_str().to_owned();
    name.push(".broken");
    let backup = PathBuf::from(name);
    match std::fs::copy(path, &backup) {
        Ok(_) => {
            tracing::warn!(backup = %backup.display(), "kept a copy of the unusable settings file");
        }
        Err(err) => tracing::warn!(%err, "could not keep a copy of the unusable settings file"),
    }
}

/// Saves settings atomically; failures are logged, not fatal.
pub fn save(settings: &Settings) {
    let Some(path) = path() else { return };
    save_to(&path, settings);
}

fn save_to(path: &Path, settings: &Settings) {
    let result = settings
        .to_toml()
        .map_err(|e| e.to_string())
        .and_then(|text| {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            kinora_platform::fs::atomic_write(path, text.as_bytes()).map_err(|e| e.to_string())
        });
    if let Err(err) = result {
        tracing::warn!(%err, "could not save settings");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("kinora-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn unusable_file_is_kept_before_defaults_replace_it() {
        for (name, bytes) in [
            ("not-toml", b"wrap-around = true\n[[[ garbage".as_slice()),
            ("not-utf8", b"theme = \"dark\xff\xfe\"\n".as_slice()),
            (
                "all-bad",
                b"theme = 7\nwrap-around = \"maybe\"\n".as_slice(),
            ),
        ] {
            let dir = scratch(name);
            let file = dir.join("settings.toml");
            std::fs::write(&file, bytes).unwrap();
            let settings = load_from(&file);
            assert_eq!(settings.to_toml().ok(), Settings::default().to_toml().ok());
            save_to(&file, &settings);
            assert_eq!(
                std::fs::read(dir.join("settings.toml.broken")).unwrap(),
                bytes,
                "{name}"
            );
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn partly_broken_file_is_salvaged_without_a_backup() {
        let dir = scratch("partial");
        let file = dir.join("settings.toml");
        std::fs::write(&file, "theme = \"purple\"\nwrap-around = true\n").unwrap();
        let settings = load_from(&file);
        assert!(settings.wrap_around);
        assert!(!dir.join("settings.toml.broken").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unwritable_place_is_not_fatal() {
        let dir = scratch("readonly");
        // A file where the folder should be: create_dir_all fails, save only logs.
        let blocker = dir.join("config");
        std::fs::write(&blocker, "x").unwrap();
        save_to(&blocker.join("settings.toml"), &Settings::default());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
