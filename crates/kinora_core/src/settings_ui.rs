//! The Settings page's view of [`Settings`]: every control is a string key with a string
//! value, so the Slint page stays declarative (C#: a small binder between a view and a
//! settings record, like `INotifyPropertyChanged` with string property names).
//!
//! [`get`] reads a value for the page, [`set`] parses a value the page sent back and says
//! what else has to happen ([`Effect`]). Values use the same kebab-case words as the TOML.

use crate::settings::{CACHE_MB_RANGE, Settings};

/// Every key the Settings page uses, in page order.
pub const KEYS: &[&str] = &[
    "theme",
    "single-instance",
    "confirm-delete",
    "sort-key",
    "sort-descending",
    "wrap-around",
    "wheel",
    "enlarge-small",
    "transparency",
    "slideshow-interval",
    "slideshow-shuffle",
    "slideshow-videos-to-end",
    "jpeg-quality",
    "video-autoplay",
    "video-skip-seconds",
    "video-arrow-keys-seek",
    "lite-mode",
    "animations",
    "renderer",
    "video-backend",
    "video-hardware-decoding",
    "cache-mb",
];

/// What the app must do after a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent follow-up actions, any combination can be needed"
)]
pub struct Effect {
    /// Re-sort the folder list.
    pub resort: bool,
    /// Re-render the current image (fit, transparency).
    pub redraw: bool,
    /// Re-apply theme, animations or Lite mode to the UI.
    pub appearance: bool,
    /// Only takes effect after a restart (renderer, video output).
    pub restart: bool,
}

/// Why a value was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SettingError {
    /// The key is not one of [`KEYS`].
    #[error("unknown setting `{0}`")]
    UnknownKey(String),
    /// The value doesn't fit the key.
    #[error("invalid value `{value}` for `{key}`")]
    InvalidValue {
        /// The key.
        key: String,
        /// The refused value.
        value: String,
    },
}

fn flag(b: bool) -> String {
    if b { "on" } else { "off" }.to_owned()
}

fn word<T: serde::Serialize>(value: &T) -> String {
    // Unit enum variants serialise to their kebab-case name.
    variant_name(value).unwrap_or_default()
}

/// Serialises a unit enum variant to its name via TOML (`key = "name"`).
fn variant_name<T: serde::Serialize>(value: &T) -> Option<String> {
    #[derive(serde::Serialize)]
    struct Wrap<'a, T: serde::Serialize> {
        v: &'a T,
    }
    let text = toml::to_string(&Wrap { v: value }).ok()?;
    let start = text.find('"')?;
    let rest = text.get(start + 1..)?;
    let end = rest.find('"')?;
    rest.get(..end).map(str::to_owned)
}

fn parse_word<T: serde::de::DeserializeOwned>(value: &str) -> Option<T> {
    #[derive(serde::Deserialize)]
    struct Wrap<T> {
        v: T,
    }
    if !value
        .chars()
        .all(|c| c.is_ascii_lowercase() || c == '-' || c.is_ascii_digit())
    {
        return None;
    }
    toml::from_str::<Wrap<T>>(&format!("v = \"{value}\""))
        .ok()
        .map(|w| w.v)
}

/// The value of `key` as the page shows it (`None` for an unknown key).
#[must_use]
pub fn get(s: &Settings, key: &str) -> Option<String> {
    Some(match key {
        "theme" => word(&s.theme),
        "single-instance" => flag(s.single_instance),
        "confirm-delete" => flag(s.confirm_delete),
        "sort-key" => word(&s.sort.key),
        "sort-descending" => flag(s.sort.descending),
        "wrap-around" => flag(s.wrap_around),
        "wheel" => word(&s.wheel),
        "enlarge-small" => flag(s.enlarge_small),
        "transparency" => word(&s.transparency),
        "slideshow-interval" => s.slideshow.interval_seconds.to_string(),
        "jpeg-quality" => s.jpeg_quality.to_string(),
        "slideshow-shuffle" => flag(s.slideshow.shuffle),
        "slideshow-videos-to-end" => flag(s.slideshow.videos_to_end),
        "video-autoplay" => flag(s.video.autoplay),
        "video-skip-seconds" => s.video.skip_seconds.to_string(),
        "video-arrow-keys-seek" => flag(s.video.arrow_keys_seek),
        "lite-mode" => match s.lite_mode {
            None => "auto".to_owned(),
            Some(on) => flag(on),
        },
        "animations" => word(&s.animations),
        "renderer" => word(&s.renderer),
        "video-backend" => word(&s.video.backend),
        "video-hardware-decoding" => flag(s.video.hardware_decoding),
        "cache-mb" => s
            .cache_mb
            .map_or_else(|| "auto".to_owned(), |mb| mb.to_string()),
        _ => return None,
    })
}

/// Parses an enum word for `key` (a function, not a closure: closures can't be generic).
fn choice<T: serde::de::DeserializeOwned>(key: &str, value: &str) -> Result<T, SettingError> {
    parse_word(value).ok_or_else(|| SettingError::InvalidValue {
        key: key.to_owned(),
        value: value.to_owned(),
    })
}

/// What follows a change of `key`.
fn effect_of(key: &str) -> Effect {
    let mut effect = Effect::default();
    match key {
        "sort-key" | "sort-descending" | "wrap-around" => effect.resort = true,
        "enlarge-small" | "transparency" => effect.redraw = true,
        "theme" | "lite-mode" | "animations" => effect.appearance = true,
        "single-instance"
        | "renderer"
        | "video-backend"
        | "video-hardware-decoding"
        | "cache-mb" => effect.restart = true,
        _ => {}
    }
    effect
}

/// Applies a value from the page.
///
/// # Errors
/// Unknown key or a value that doesn't parse; the settings are then unchanged.
pub fn set(s: &mut Settings, key: &str, value: &str) -> Result<Effect, SettingError> {
    let invalid = || SettingError::InvalidValue {
        key: key.to_owned(),
        value: value.to_owned(),
    };
    let on = || match value {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err(invalid()),
    };
    let number = |min: u32, max: u32| {
        value
            .parse::<u32>()
            .ok()
            .filter(|n| (min..=max).contains(n))
            .ok_or_else(invalid)
    };
    match key {
        "theme" => s.theme = choice(key, value)?,
        "single-instance" => s.single_instance = on()?,
        "confirm-delete" => s.confirm_delete = on()?,
        "sort-key" => s.sort.key = choice(key, value)?,
        "sort-descending" => s.sort.descending = on()?,
        "wrap-around" => s.wrap_around = on()?,
        "wheel" => s.wheel = choice(key, value)?,
        "enlarge-small" => s.enlarge_small = on()?,
        "transparency" => s.transparency = choice(key, value)?,
        "slideshow-interval" => s.slideshow.interval_seconds = number(1, 60)?,
        "jpeg-quality" => s.jpeg_quality = number(50, 100)?,
        "slideshow-shuffle" => s.slideshow.shuffle = on()?,
        "slideshow-videos-to-end" => s.slideshow.videos_to_end = on()?,
        "video-autoplay" => s.video.autoplay = on()?,
        "video-skip-seconds" => s.video.skip_seconds = number(1, 120)?,
        "video-arrow-keys-seek" => s.video.arrow_keys_seek = on()?,
        "lite-mode" => s.lite_mode = if value == "auto" { None } else { Some(on()?) },
        "animations" => s.animations = choice(key, value)?,
        "renderer" => s.renderer = choice(key, value)?,
        "video-backend" => s.video.backend = choice(key, value)?,
        "video-hardware-decoding" => s.video.hardware_decoding = on()?,
        "cache-mb" => {
            s.cache_mb = if value == "auto" {
                None
            } else {
                let (min, max) = CACHE_MB_RANGE;
                let mb = value.parse::<u64>().map_err(|_| invalid())?;
                Some(
                    Some(mb)
                        .filter(|mb| (min..=max).contains(mb))
                        .ok_or_else(invalid)?,
                )
            };
        }
        _ => return Err(SettingError::UnknownKey(key.to_owned())),
    }
    Ok(effect_of(key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folder::SortKey;
    use crate::settings::AnimationChoice;

    #[test]
    fn every_key_round_trips_its_own_value() {
        let mut s = Settings::default();
        for key in KEYS {
            let value = get(&s, key).unwrap();
            set(&mut s, key, &value).unwrap_or_else(|e| panic!("{key}={value}: {e}"));
        }
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn enum_words_are_kebab_case() {
        let mut s = Settings::default();
        assert_eq!(get(&s, "theme").unwrap(), "system");
        set(&mut s, "sort-key", "modified").unwrap();
        assert_eq!(s.sort.key, SortKey::Modified);
        set(&mut s, "video-backend", "window").unwrap();
        assert_eq!(get(&s, "video-backend").unwrap(), "window");
        set(&mut s, "lite-mode", "on").unwrap();
        assert_eq!(s.lite_mode, Some(true));
        set(&mut s, "lite-mode", "auto").unwrap();
        assert_eq!(s.lite_mode, None);
    }

    #[test]
    fn bad_input_changes_nothing() {
        let mut s = Settings::default();
        assert!(set(&mut s, "theme", "purple").is_err());
        assert!(set(&mut s, "theme", "dark\"\nx = \"1").is_err());
        assert!(set(&mut s, "slideshow-interval", "0").is_err());
        assert!(set(&mut s, "wrap-around", "yes").is_err());
        assert!(set(&mut s, "cache-mb", "31").is_err());
        assert!(set(&mut s, "cache-mb", "-1").is_err());
        assert!(set(&mut s, "jpeg-quality", "4294967296").is_err());
        assert!(matches!(
            set(&mut s, "nope", "on"),
            Err(SettingError::UnknownKey(_))
        ));
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn effects() {
        let mut s = Settings::default();
        assert!(set(&mut s, "renderer", "software").unwrap().restart);
        assert!(set(&mut s, "theme", "dark").unwrap().appearance);
        assert!(set(&mut s, "sort-descending", "on").unwrap().resort);
        assert!(set(&mut s, "transparency", "light").unwrap().redraw);
    }

    #[test]
    fn animation_choice() {
        assert!(AnimationChoice::System.animate(None, false));
        assert!(!AnimationChoice::System.animate(Some(false), false));
        assert!(!AnimationChoice::On.animate(Some(true), true));
        assert!(AnimationChoice::On.animate(Some(false), false));
        assert!(!AnimationChoice::Off.animate(Some(true), false));
    }
}
