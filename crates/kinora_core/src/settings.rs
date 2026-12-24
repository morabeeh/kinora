//! User settings (brief §5.9), stored as a human-readable TOML file by the app.
//! Unknown or missing keys fall back to defaults, so old files keep working.

use serde::{Deserialize, Serialize};

use crate::folder::SortOrder;
use crate::hardware::GpuStatus;
use crate::video::BackendChoice;

/// What the mouse wheel does without Ctrl.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WheelAction {
    /// Zoom at the cursor (owner's default, 2026-10-14).
    #[default]
    Zoom,
    /// Previous/next item.
    Navigate,
}

/// Which UI renderer to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RendererChoice {
    /// Pick automatically (hardware first, software fallback).
    #[default]
    Auto,
    /// Force the GPU renderer.
    Hardware,
    /// Force the CPU renderer.
    Software,
}

/// Background behind transparent images.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TransparencyBackground {
    /// Checkerboard (default).
    #[default]
    Checkerboard,
    /// Solid dark.
    Dark,
    /// Solid light.
    Light,
}

/// Colour theme (Settings → General).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeChoice {
    /// Follow the OS light/dark setting (default, `UI_SPEC.md` D2).
    #[default]
    System,
    /// Always light bars and panels (the canvas stays dark).
    Light,
    /// Always dark.
    Dark,
}

/// Animations (Settings → Performance; `UI_SPEC.md` D15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AnimationChoice {
    /// Follow the OS "reduce motion" setting (default).
    #[default]
    System,
    /// Always animate (except in Lite mode).
    On,
    /// Never animate.
    Off,
}

impl AnimationChoice {
    /// Whether to animate, given the OS preference (`None` = unknown) and Lite mode.
    #[must_use]
    pub fn animate(self, os_animations: Option<bool>, lite: bool) -> bool {
        !lite
            && match self {
                Self::System => os_animations.unwrap_or(true),
                Self::On => true,
                Self::Off => false,
            }
    }
}

/// Slideshow (F5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct SlideshowSettings {
    /// Seconds per photo (1–60).
    pub interval_seconds: u32,
    /// Random order.
    pub shuffle: bool,
    /// Videos play to the end before the slideshow moves on.
    pub videos_to_end: bool,
}

impl Default for SlideshowSettings {
    fn default() -> Self {
        Self {
            interval_seconds: 4,
            shuffle: false,
            videos_to_end: true,
        }
    }
}

/// Remembered window placement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WindowPlacement {
    /// Logical width.
    pub width: u32,
    /// Logical height.
    pub height: u32,
    /// Maximized when closed.
    pub maximized: bool,
}

/// Video playback settings (brief §5.5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
#[allow(
    clippy::struct_excessive_bools,
    reason = "a settings record is naturally a bag of on/off switches"
)]
pub struct VideoSettings {
    /// Start playing when navigating to a video.
    pub autoplay: bool,
    /// Volume 0–100, remembered across files.
    pub volume: f64,
    /// Muted, remembered across files.
    pub muted: bool,
    /// Hardware video decoding (`hwdec=auto-safe`).
    pub hardware_decoding: bool,
    /// Left/Right seek inside videos instead of going to the previous/next item.
    pub arrow_keys_seek: bool,
    /// Skip back/forward step in seconds.
    pub skip_seconds: u32,
    /// Output backend preference.
    pub backend: BackendChoice,
}

impl Default for VideoSettings {
    fn default() -> Self {
        Self {
            autoplay: true,
            volume: 100.0,
            muted: false,
            hardware_decoding: true,
            arrow_keys_seek: false,
            skip_seconds: 10,
            backend: BackendChoice::Auto,
        }
    }
}

/// Every user setting. `#[serde(default)]` = missing keys take the default value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
#[allow(
    clippy::struct_excessive_bools,
    reason = "a settings record is naturally a bag of on/off switches"
)]
pub struct Settings {
    /// Folder sort order.
    pub sort: SortOrder,
    /// Wrap around at the folder ends.
    pub wrap_around: bool,
    /// Mouse wheel behaviour.
    pub wheel: WheelAction,
    /// Enlarge small images to fit.
    pub enlarge_small: bool,
    /// Transparent image background.
    pub transparency: TransparencyBackground,
    /// Reuse the running window when opening another file.
    pub single_instance: bool,
    /// Lite mode: `None` = automatic (by tier), `Some(on)` = forced.
    pub lite_mode: Option<bool>,
    /// UI renderer.
    pub renderer: RendererChoice,
    /// Image cache size override in MB (`None` = by hardware).
    pub cache_mb: Option<u64>,
    /// Confirm before deleting.
    pub confirm_delete: bool,
    /// Window placement.
    pub window: Option<WindowPlacement>,
    /// Recently opened files (newest first).
    pub recent: Vec<String>,
    /// The last "Open with" choices per MIME type (brief §5.6).
    pub open_with: crate::file_actions::OpenWithHistory,
    /// GPU probe result from the last run (so the next start can pick the renderer).
    pub last_gpu: GpuStatus,
    /// Version stamp of `last_gpu`; re-probe when the app version changes.
    pub last_gpu_version: String,
    /// Video playback.
    pub video: VideoSettings,
    /// Colour theme.
    pub theme: ThemeChoice,
    /// Animations.
    pub animations: AnimationChoice,
    /// Filmstrip shown (toggled with F, remembered).
    pub filmstrip: bool,
    /// Slideshow.
    pub slideshow: SlideshowSettings,
    /// JPEG quality for Save as / Convert and edited copies (50–100).
    pub jpeg_quality: u32,
    /// Ask before "Save" replaces an original (edit mode; "Don't ask again" turns it off).
    pub confirm_overwrite: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            sort: SortOrder::default(),
            wrap_around: false,
            wheel: WheelAction::Zoom,
            enlarge_small: false,
            transparency: TransparencyBackground::Checkerboard,
            single_instance: true,
            lite_mode: None,
            renderer: RendererChoice::Auto,
            cache_mb: None,
            confirm_delete: true,
            window: None,
            recent: Vec::new(),
            open_with: crate::file_actions::OpenWithHistory::default(),
            last_gpu: GpuStatus::Unknown,
            last_gpu_version: String::new(),
            video: VideoSettings::default(),
            theme: ThemeChoice::System,
            animations: AnimationChoice::System,
            filmstrip: false,
            slideshow: SlideshowSettings::default(),
            jpeg_quality: 92,
            confirm_overwrite: true,
        }
    }
}

/// Maximum entries in the recent-files list.
pub const MAX_RECENT: usize = 10;

impl Settings {
    /// Parses TOML. Invalid files yield defaults plus the error, so a broken settings file
    /// never stops the app from starting.
    #[must_use]
    pub fn from_toml(text: &str) -> (Self, Option<String>) {
        match toml::from_str(text) {
            Ok(settings) => (settings, None),
            Err(err) => (Self::default(), Some(err.to_string())),
        }
    }

    /// Serialises to TOML.
    ///
    /// # Errors
    /// Only if serialisation itself fails (should not happen for this type).
    pub fn to_toml(&self) -> Result<String, toml::ser::Error> {
        toml::to_string_pretty(self)
    }

    /// Moves `path` to the top of the recent list.
    pub fn push_recent(&mut self, path: &str) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_owned());
        self.recent.truncate(MAX_RECENT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let s = Settings {
            wrap_around: true,
            lite_mode: Some(true),
            last_gpu: GpuStatus::Software("llvmpipe".into()),
            ..Settings::default()
        };
        let text = s.to_toml().unwrap();
        let (back, err) = Settings::from_toml(&text);
        assert!(err.is_none(), "{err:?}");
        assert_eq!(back, s);
    }

    #[test]
    fn missing_keys_default_and_garbage_is_survivable() {
        let (s, err) = Settings::from_toml("wrap-around = true\n");
        assert!(err.is_none());
        assert!(s.wrap_around && s.single_instance);
        let (s, err) = Settings::from_toml("this is { not toml");
        assert!(err.is_some());
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn recent_list() {
        let mut s = Settings::default();
        for i in 0..15 {
            s.push_recent(&format!("/p/{i}.jpg"));
        }
        s.push_recent("/p/5.jpg");
        assert_eq!(s.recent.len(), MAX_RECENT);
        assert_eq!(s.recent[0], "/p/5.jpg");
        assert_eq!(s.recent.iter().filter(|p| *p == "/p/5.jpg").count(), 1);
    }
}
