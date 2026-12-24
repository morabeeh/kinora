//! Where Kinora keeps its files (XDG on Linux, `%APPDATA%` on Windows,
//! `~/Library/Application Support` on macOS).

use std::path::PathBuf;

fn dirs() -> Option<directories::ProjectDirs> {
    directories::ProjectDirs::from("", "", "Kinora")
}

/// Folder for `settings.toml`. `KINORA_CONFIG_DIR` overrides it (tests, portable use).
#[must_use]
pub fn config_dir() -> Option<PathBuf> {
    std::env::var_os("KINORA_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| dirs().map(|d| d.config_dir().to_path_buf()))
}

/// Folder for data Kinora keeps (the wallpaper copy). Under `KINORA_CONFIG_DIR` when set.
#[must_use]
pub fn data_dir() -> Option<PathBuf> {
    std::env::var_os("KINORA_CONFIG_DIR")
        .map(|c| PathBuf::from(c).join("data"))
        .or_else(|| dirs().map(|d| d.data_dir().to_path_buf()))
}

/// Folder for rotating log files.
#[must_use]
pub fn log_dir() -> Option<PathBuf> {
    config_dir()
        .filter(|_| std::env::var_os("KINORA_CONFIG_DIR").is_some())
        .map(|c| c.join("logs"))
        .or_else(|| dirs().map(|d| d.data_local_dir().join("logs")))
}

/// Folder for the runtime socket (Linux: `$XDG_RUNTIME_DIR`, private to the user).
#[must_use]
pub fn runtime_dir() -> Option<PathBuf> {
    dirs().and_then(|d| d.runtime_dir().map(std::path::Path::to_path_buf))
}
