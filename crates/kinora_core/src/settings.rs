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

/// Allowed image-cache override in MB (Settings → Performance).
pub const CACHE_MB_RANGE: (u64, u64) = (32, 4096);

/// Builds settings from a valid TOML table whose values don't all fit: starting from the
/// defaults, each top-level key (and each key of a nested table such as `[video]`) is
/// tried on its own and kept only if the whole record still deserialises.
fn salvage(user: toml::Table) -> (Settings, Vec<String>) {
    // Round-trips through TOML text on purpose: `toml::from_str::<Settings>` is already in
    // the binary, a `toml::Value` deserializer for `Settings` added ~64 KB to the release binary.
    let parse = |table: &toml::Table| toml::from_str::<Settings>(&table.to_string()).ok();
    let base = toml::to_string(&Settings::default())
        .ok()
        .and_then(|text| text.parse::<toml::Table>().ok());
    let Some(mut base) = base else {
        return (
            Settings::default(),
            vec!["could not read the settings".to_owned()],
        );
    };
    let fits = |table: &toml::Table| parse(table).is_some();
    let mut rejected = Vec::new();
    for (key, value) in user {
        match (base.get(&key).cloned(), value) {
            (Some(toml::Value::Table(mut nested)), toml::Value::Table(fields)) => {
                for (field, field_value) in fields {
                    let mut candidate_nested = nested.clone();
                    candidate_nested.insert(field.clone(), field_value);
                    let mut candidate = base.clone();
                    candidate.insert(key.clone(), toml::Value::Table(candidate_nested.clone()));
                    if fits(&candidate) {
                        nested = candidate_nested;
                        base = candidate;
                    } else {
                        rejected.push(format!("{key}.{field}"));
                    }
                }
            }
            (_, value) => {
                let mut candidate = base.clone();
                candidate.insert(key.clone(), value);
                if fits(&candidate) {
                    base = candidate;
                } else {
                    rejected.push(key);
                }
            }
        }
    }
    let settings = parse(&base).unwrap_or_default();
    let note = format!(
        "invalid values ignored (defaults used): {}",
        rejected.join(", ")
    );
    (settings, vec![note])
}

impl Settings {
    /// Parses TOML. Invalid files yield defaults plus the error, so a broken settings file
    /// never stops the app from starting.
    ///
    /// A file that is valid TOML but has a bad value (a typo, a value from a newer
    /// version, a hand edit) keeps every *other* setting: only the keys that don't parse
    /// fall back to their defaults (CORE-07). Out-of-range numbers are pulled back into the
    /// range the Settings page allows (CORE-08). The message names what was dropped or
    /// changed.
    #[must_use]
    pub fn from_toml(text: &str) -> (Self, Option<String>) {
        let (mut settings, mut problems) = match toml::from_str::<Self>(text) {
            Ok(settings) => (settings, Vec::new()),
            Err(err) => match text.parse::<toml::Table>() {
                Ok(user) => salvage(user),
                // Not even TOML: nothing to salvage.
                Err(_) => (Self::default(), vec![err.to_string()]),
            },
        };
        problems.extend(settings.sanitize());
        let message = (!problems.is_empty()).then(|| problems.join("; "));
        (settings, message)
    }

    /// Pulls every value into its valid range (the same ranges the Settings page offers)
    /// and returns a note for each change. Hostile or hand-edited files otherwise reach the
    /// slideshow timer, the encoders, mpv and the cache size unchecked.
    pub fn sanitize(&mut self) -> Vec<String> {
        let mut notes = Vec::new();
        let mut clamp_u32 = |name: &str, value: &mut u32, min: u32, max: u32| {
            let fixed = (*value).clamp(min, max);
            if fixed != *value {
                notes.push(format!("{name} {value} out of range, using {fixed}"));
                *value = fixed;
            }
        };
        clamp_u32(
            "slideshow.interval-seconds",
            &mut self.slideshow.interval_seconds,
            1,
            60,
        );
        clamp_u32("jpeg-quality", &mut self.jpeg_quality, 50, 100);
        clamp_u32("video.skip-seconds", &mut self.video.skip_seconds, 1, 120);
        let volume = self.video.volume;
        let fixed = if volume.is_nan() {
            100.0
        } else {
            volume.clamp(0.0, 100.0)
        };
        if fixed.to_bits() != volume.to_bits() {
            notes.push(format!("video.volume {volume} out of range, using {fixed}"));
            self.video.volume = fixed;
        }
        if let Some(mb) = self.cache_mb {
            let fixed = mb.clamp(CACHE_MB_RANGE.0, CACHE_MB_RANGE.1);
            if fixed != mb {
                notes.push(format!("cache-mb {mb} out of range, using {fixed}"));
                self.cache_mb = Some(fixed);
            }
        }
        if self.recent.len() > MAX_RECENT {
            self.recent.truncate(MAX_RECENT);
            notes.push(format!("recent list cut to {MAX_RECENT} entries"));
        }
        if self.open_with.trim() {
            notes.push("open-with history trimmed".to_owned());
        }
        notes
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
    use crate::video::BackendChoice;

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
    fn one_bad_value_keeps_every_other_setting() {
        let text = "wrap-around = true\ntheme = \"purple\"\nfilmstrip = true\n\
                    [video]\nvolume = 40.0\nbackend = \"from-the-future\"\nmuted = true\n\
                    [slideshow]\nshuffle = \"yes\"\ninterval-seconds = 9\n";
        let (s, err) = Settings::from_toml(text);
        let err = err.unwrap_or_default();
        assert!(s.wrap_around && s.filmstrip, "{s:?}");
        assert_eq!(s.theme, ThemeChoice::System);
        assert!((s.video.volume - 40.0).abs() < 1e-9 && s.video.muted);
        assert_eq!(s.video.backend, BackendChoice::Auto);
        assert_eq!(s.slideshow.interval_seconds, 9);
        assert!(!s.slideshow.shuffle);
        for key in ["theme", "video.backend", "slideshow.shuffle"] {
            assert!(err.contains(key), "{key} missing from {err}");
        }
    }

    #[test]
    fn hostile_numbers_are_pulled_into_range() {
        let text = "jpeg-quality = 1\ncache-mb = 18446744073709551615\n\
                    [video]\nvolume = nan\nskip-seconds = 0\n\
                    [slideshow]\ninterval-seconds = 4294967295\n";
        let (s, err) = Settings::from_toml(text);
        assert!(err.is_some());
        assert_eq!(s.jpeg_quality, 50);
        assert_eq!(s.cache_mb, Some(4096));
        assert!((s.video.volume - 100.0).abs() < 1e-9);
        assert_eq!(s.video.skip_seconds, 1);
        assert_eq!(s.slideshow.interval_seconds, 60);
        let (s, _) = Settings::from_toml("[video]\nvolume = -inf\n");
        assert!(s.video.volume.abs() < 1e-9);
        // Values the Settings page itself writes stay untouched.
        assert_eq!(Settings::default().sanitize(), Vec::<String>::new());
    }

    #[test]
    fn huge_lists_are_cut() {
        let recent: Vec<String> = (0..10_000).map(|i| format!("\"/p/{i}.jpg\"")).collect();
        let apps: Vec<String> = (0..50).map(|i| format!("\"app{i}\"")).collect();
        let text = format!(
            "recent = [{}]\n[open-with]\n\"image/png\" = [{}]\n\"image/jpeg\" = 7\n",
            recent.join(","),
            apps.join(",")
        );
        let (s, _) = Settings::from_toml(&text);
        assert_eq!(s.recent.len(), MAX_RECENT);
        assert_eq!(s.open_with.recent("image/png").len(), 3);
        assert_eq!(s.open_with.recent("image/jpeg").len(), 0);
    }

    #[test]
    fn garbage_never_panics() {
        for text in [
            "",
            "\u{0}",
            "[[[",
            "a = ",
            "[video]\nvolume = \"loud\"",
            "video = 3",
            "sort = { key = \"size\", descending = \"x\" }",
            "window = { width = -1 }",
            "last-gpu = { hardware = 5 }",
            "recent = [1, 2, 3]",
            "\u{FEFF}wrap-around = true",
        ] {
            let _ = Settings::from_toml(text);
        }
        let (s, _) = Settings::from_toml("video = 3\nwrap-around = true");
        assert!(s.wrap_around);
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
