//! Pure video logic (no libmpv here): which output backend to try in which order
//! (ADR 0002, brief §7.6), when to warn that a file may stutter, and time formatting.

use serde::{Deserialize, Serialize};

/// The three ways to show video (ADR 0002).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Backend {
    /// (A) mpv's OpenGL render API into a texture inside our UI (controls overlay).
    Texture,
    /// (B) mpv's own output in a native child window (controls below the video).
    Window,
    /// (C) mpv's software renderer into a CPU buffer at reduced size.
    Software,
}

impl Backend {
    /// Whether our controls can be drawn on top of the video.
    #[must_use]
    pub fn overlays(self) -> bool {
        !matches!(self, Self::Window)
    }

    /// Short name for logs and the Settings page.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Texture => "texture (A)",
            Self::Window => "window (B)",
            Self::Software => "software (C)",
        }
    }
}

/// User choice in Settings → Performance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BackendChoice {
    /// By platform and hardware (default).
    #[default]
    Auto,
    /// Prefer (A).
    Texture,
    /// Prefer (B).
    Window,
    /// Prefer (C).
    Software,
}

/// What the session offers, for [`backend_order`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Session {
    /// The UI renders with OpenGL on a real GPU (backend A possible).
    pub hardware_gl_ui: bool,
    /// A native window handle exists for `wid` (X11 or Win32, not Wayland/macOS).
    pub native_window: bool,
    /// Running on Windows (ADR 0002: B is the default there).
    pub windows: bool,
}

/// Backends to try, best first; the app falls back down the list when one fails.
///
/// Auto (ADR 0002, accepted for Windows; Linux provisional until the Mint PC run):
/// - Windows: B → C (the UI is Skia/D3D or software, never GL).
/// - Linux X11 / Wayland, macOS: A when the UI renders with hardware OpenGL; else B where a
///   native window exists (X11); C always last.
#[must_use]
pub fn backend_order(session: Session, choice: BackendChoice) -> Vec<Backend> {
    let mut order = Vec::with_capacity(3);
    let preferred = match choice {
        BackendChoice::Auto => None,
        BackendChoice::Texture => Some(Backend::Texture),
        BackendChoice::Window => Some(Backend::Window),
        BackendChoice::Software => Some(Backend::Software),
    };
    order.extend(preferred);
    if session.windows {
        order.extend([Backend::Window, Backend::Texture]);
    } else {
        order.extend([Backend::Texture, Backend::Window]);
    }
    order.push(Backend::Software);
    let possible = |b: &Backend| match b {
        Backend::Texture => session.hardware_gl_ui,
        Backend::Window => session.native_window,
        Backend::Software => true,
    };
    let mut seen = Vec::with_capacity(3);
    order.retain(|b| {
        let keep = possible(b) && !seen.contains(b);
        seen.push(*b);
        keep
    });
    order
}

/// Facts about a loaded video, for [`may_stutter`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoFacts {
    /// Codec name as mpv reports it (`h264`, `hevc`, `av1`, `vp9`…).
    pub codec: String,
    /// Height in pixels.
    pub height: u32,
    /// A hardware decoder is in use.
    pub hardware_decoding: bool,
}

/// Brief §7.6: before playing, warn (never refuse) when a file is clearly beyond the
/// machine, e.g. 4K HEVC on a 2-core CPU without hardware decoding.
#[must_use]
pub fn may_stutter(facts: &VideoFacts, cores: usize, lite: bool) -> bool {
    if facts.hardware_decoding {
        return false;
    }
    let heavy_codec = matches!(facts.codec.as_str(), "hevc" | "av1" | "vp9");
    let weak = lite || cores <= 2;
    let very_weak = cores <= 2;
    (weak && heavy_codec && facts.height > 720)
        || (weak && facts.height > 1080)
        || (very_weak && heavy_codec)
}

/// Dropped decoder frames that, during the first seconds, mean "can't keep up".
pub const STUTTER_DROPS: i64 = 30;

/// `m:ss` or `h:mm:ss`; negative or invalid input shows `0:00`.
#[must_use]
pub fn clock(seconds: f64) -> String {
    let total = if seconds.is_finite() && seconds > 0.0 {
        crate::geometry::to_px(seconds.floor())
    } else {
        0
    };
    let (h, m, s) = (total / 3600, total / 60 % 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Fraction 0..=1 of `part` in `whole`, 0 when unknown.
#[must_use]
pub fn fraction(part: Option<f64>, whole: Option<f64>) -> f32 {
    match (part, whole) {
        (Some(p), Some(w)) if w > 0.0 && p.is_finite() => {
            let f = (p / w).clamp(0.0, 1.0);
            // In 0..=1, so the narrowing is harmless.
            #[allow(
                clippy::cast_possible_truncation,
                clippy::as_conversions,
                reason = "value clamped to 0..=1; f32 precision is plenty for a seek bar"
            )]
            let narrow = f as f32;
            narrow
        }
        _ => 0.0,
    }
}

/// Playback speeds offered in the speed menu (brief §5.5: 0.25×–2×).
pub const SPEEDS: [f64; 7] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0];

/// The next speed in [`SPEEDS`] up or down from `current` (`[` / `]` keys), clamped at the
/// ends. A speed between two steps moves to the neighbouring step.
#[must_use]
pub fn step_speed(current: f64, up: bool) -> f64 {
    let current = if current > 0.0 { current } else { 1.0 };
    let next = if up {
        SPEEDS.iter().copied().find(|s| *s > current + 1e-6)
    } else {
        SPEEDS.iter().rev().copied().find(|s| *s < current - 1e-6)
    };
    next.unwrap_or(if up { 2.0 } else { 0.25 })
}

/// `1.5×`-style label.
#[must_use]
pub fn speed_label(speed: f64) -> String {
    // mpv only reports sane speeds, but never show "NaN×" or "inf×".
    let speed = if speed.is_finite() && speed > 0.0 {
        speed
    } else {
        1.0
    };
    let text = format!("{speed:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text}×")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_steps() {
        assert!((step_speed(1.0, true) - 1.25).abs() < 1e-9);
        assert!((step_speed(1.0, false) - 0.75).abs() < 1e-9);
        assert!((step_speed(2.0, true) - 2.0).abs() < 1e-9);
        assert!((step_speed(0.25, false) - 0.25).abs() < 1e-9);
        assert!((step_speed(1.1, true) - 1.25).abs() < 1e-9);
        assert!((step_speed(0.0, true) - 1.25).abs() < 1e-9);
    }

    const X11_GPU: Session = Session {
        hardware_gl_ui: true,
        native_window: true,
        windows: false,
    };

    #[test]
    fn auto_order_follows_adr_0002() {
        use Backend::{Software, Texture, Window};
        assert_eq!(
            backend_order(X11_GPU, BackendChoice::Auto),
            vec![Texture, Window, Software]
        );
        let x11_no_gpu = Session {
            hardware_gl_ui: false,
            ..X11_GPU
        };
        assert_eq!(
            backend_order(x11_no_gpu, BackendChoice::Auto),
            vec![Window, Software]
        );
        let wayland = Session {
            native_window: false,
            ..X11_GPU
        };
        assert_eq!(
            backend_order(wayland, BackendChoice::Auto),
            vec![Texture, Software]
        );
        let wayland_no_gpu = Session {
            hardware_gl_ui: false,
            native_window: false,
            windows: false,
        };
        assert_eq!(
            backend_order(wayland_no_gpu, BackendChoice::Auto),
            vec![Software]
        );
        let windows = Session {
            hardware_gl_ui: false,
            native_window: true,
            windows: true,
        };
        assert_eq!(
            backend_order(windows, BackendChoice::Auto),
            vec![Window, Software]
        );
    }

    #[test]
    fn a_preference_goes_first_but_impossible_ones_are_dropped() {
        use Backend::{Software, Texture, Window};
        assert_eq!(
            backend_order(X11_GPU, BackendChoice::Software),
            vec![Software, Texture, Window]
        );
        assert_eq!(
            backend_order(X11_GPU, BackendChoice::Window),
            vec![Window, Texture, Software]
        );
        let wayland = Session {
            native_window: false,
            ..X11_GPU
        };
        assert_eq!(
            backend_order(wayland, BackendChoice::Window),
            vec![Texture, Software]
        );
    }

    #[test]
    fn stutter_hint_only_for_clearly_heavy_files() {
        let facts = |codec: &str, height| VideoFacts {
            codec: codec.into(),
            height,
            hardware_decoding: false,
        };
        assert!(may_stutter(&facts("hevc", 2160), 2, true));
        assert!(may_stutter(&facts("h264", 2160), 4, true));
        assert!(may_stutter(&facts("hevc", 1080), 4, true));
        assert!(
            !may_stutter(&facts("h264", 1080), 2, true),
            "Lite must play 1080p H.264"
        );
        assert!(!may_stutter(&facts("hevc", 2160), 8, false));
        let hw = VideoFacts {
            hardware_decoding: true,
            ..facts("hevc", 2160)
        };
        assert!(!may_stutter(&hw, 2, true));
    }

    #[test]
    fn clock_and_fraction_formatting() {
        assert_eq!(clock(0.0), "0:00");
        assert_eq!(clock(9.9), "0:09");
        assert_eq!(clock(75.0), "1:15");
        assert_eq!(clock(3725.0), "1:02:05");
        assert_eq!(clock(f64::NAN), "0:00");
        assert_eq!(clock(-3.0), "0:00");
        assert!((fraction(Some(1.0), Some(4.0)) - 0.25).abs() < 1e-6);
        assert!((fraction(Some(9.0), Some(4.0)) - 1.0).abs() < 1e-6);
        assert!(fraction(None, Some(4.0)).abs() < 1e-6);
        assert!(fraction(Some(1.0), Some(0.0)).abs() < 1e-6);
        assert_eq!(speed_label(1.0), "1×");
        assert_eq!(speed_label(0.25), "0.25×");
        assert_eq!(speed_label(1.5), "1.5×");
        assert_eq!(speed_label(f64::NAN), "1×");
        assert_eq!(speed_label(f64::INFINITY), "1×");
        assert_eq!(clock(f64::MAX), clock(1e12));
        assert_eq!(clock(f64::INFINITY), "0:00");
    }
}
