//! Loading and saving `settings.toml` (atomic writes; a broken file never blocks startup).

use std::path::PathBuf;

use kinora_core::settings::Settings;

fn path() -> Option<PathBuf> {
    kinora_platform::paths::config_dir().map(|d| d.join("settings.toml"))
}

/// Loads settings, falling back to defaults (and logging why) on any problem.
#[must_use]
pub fn load() -> Settings {
    let Some(path) = path() else {
        return Settings::default();
    };
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            let (settings, error) = Settings::from_toml(&text);
            if let Some(error) = error {
                tracing::warn!(%error, path = %path.display(), "settings file has problems; those values use defaults");
            }
            settings
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Settings::default(),
        Err(err) => {
            tracing::warn!(%err, "could not read settings; using defaults");
            Settings::default()
        }
    }
}

/// Saves settings atomically; failures are logged, not fatal.
pub fn save(settings: &Settings) {
    let Some(path) = path() else { return };
    let result = settings
        .to_toml()
        .map_err(|e| e.to_string())
        .and_then(|text| {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            kinora_platform::fs::atomic_write(&path, text.as_bytes()).map_err(|e| e.to_string())
        });
    if let Err(err) = result {
        tracing::warn!(%err, "could not save settings");
    }
}
