//! Data for the UI chrome (`UI_SPEC.md` §3): the shortcut table, Settings page values, the
//! Performance card, recent files and the info panel. Pure functions from our state to the
//! Slint structs (C#: mapping view-models from the domain model).
//!
//! User-visible strings built here go through [`tr`], so a later extraction step can find
//! them (Slint's `@tr` only covers `.slint` files).

use std::path::Path;
use std::time::SystemTime;

use kinora_core::folder::MediaItem;
use kinora_core::hardware::{HardwareInfo, Tier};
use kinora_core::settings::Settings;
use kinora_core::settings_ui;
use kinora_decode::{Decoded, ExifDetails};
use slint::{ModelRc, VecModel};

use crate::ui::{
    Choice, InfoRow, InfoSection, PerformanceCard, RecentItem, SettingRow, ShortcutGroup,
    ShortcutRow,
};

/// Marks a user-visible string for translation. Identity for now (English only); the
/// extraction tool looks for `tr("…")` calls.
#[must_use]
pub const fn tr(text: &'static str) -> &'static str {
    text
}

/// The keyboard shortcut table (`UI_SPEC.md` §4). One source for the overlay and the docs.
pub const SHORTCUTS: &[(&str, &[(&str, &str)])] = &[
    (
        "Browse",
        &[
            ("← / →", "Previous / next item"),
            ("PageUp / PageDown", "Previous / next item"),
            ("Home / End", "First / last item"),
            ("F", "Filmstrip on/off"),
            ("I, Alt+Enter", "Info panel"),
            ("F11", "Full screen"),
            ("F5", "Slideshow"),
            ("Space", "Pause / continue the slideshow"),
            ("Esc", "Close / leave full screen"),
            ("Ctrl+O", "Open a file"),
            ("Ctrl+,", "Settings"),
            ("?, F1", "Keyboard shortcuts"),
            ("Tab", "Move keyboard focus"),
            ("Ctrl+Q, Ctrl+W", "Quit"),
        ],
    ),
    (
        "Files",
        &[
            ("Del", "Move to Trash"),
            ("Ctrl+Z", "Undo the last move to Trash"),
            ("F2", "Rename"),
            ("Ctrl+C", "Copy the image"),
            ("Ctrl+Shift+C", "Copy the file path"),
            ("Ctrl+S", "Save as / Convert (JPEG, PNG, WebP)"),
        ],
    ),
    (
        "Photos",
        &[
            ("+ / −", "Zoom in / out"),
            ("Ctrl + wheel", "Zoom at the pointer"),
            ("Ctrl+0", "Fit to window"),
            ("Ctrl+1", "100 % (actual pixels)"),
            ("Double-click", "Fit ↔ 100 %"),
            ("↑ ↓, Ctrl+← →", "Pan when zoomed in"),
            ("R, Ctrl+R", "Rotate clockwise"),
            ("Shift+R", "Rotate counter-clockwise"),
            ("Space", "Play / pause animation"),
            (", / .", "Animation frame back / forward"),
        ],
    ),
    (
        "Edit (photos)",
        &[
            ("E, Ctrl+E", "Edit the photo"),
            ("C / A", "Crop / Adjust"),
            ("Arrows (Shift: ×10)", "Move the crop frame"),
            ("Enter", "Apply the crop"),
            ("\\ (hold)", "Compare with the original"),
            ("Ctrl+Z / Ctrl+Y", "Undo / redo"),
            ("Ctrl+S", "Save a copy"),
            ("Esc", "Back to the viewer"),
        ],
    ),
    (
        "Videos",
        &[
            ("Space, K", "Play / pause"),
            ("J / L", "Back / forward (skip interval)"),
            ("Shift+← / →", "Back / forward (skip interval)"),
            ("↑ / ↓", "Volume"),
            ("M", "Mute"),
            (", / .", "Frame back / forward (paused)"),
            ("[ / ]", "Slower / faster"),
            ("Backspace", "Normal speed"),
            ("V", "Next subtitle track"),
            ("A", "Next audio track"),
            ("S", "Save current frame as image"),
            ("Double-click", "Full screen"),
        ],
    ),
];

/// The shortcut table as Slint rows.
#[must_use]
pub fn shortcut_groups() -> ModelRc<ShortcutGroup> {
    let groups: Vec<ShortcutGroup> = SHORTCUTS
        .iter()
        .map(|(title, rows)| ShortcutGroup {
            title: (*title).into(),
            rows: ModelRc::new(VecModel::from(
                rows.iter()
                    .map(|(keys, action)| ShortcutRow {
                        keys: (*keys).into(),
                        action: (*action).into(),
                    })
                    .collect::<Vec<_>>(),
            )),
        })
        .collect();
    ModelRc::new(VecModel::from(groups))
}

/// How a Settings row is edited.
#[derive(Debug, Clone, Copy)]
enum Kind {
    Toggle,
    Choice(&'static [(&'static str, &'static str)]),
}

/// The Settings page (`UI_SPEC.md` §3.10): section, key, label, help, control. Keys are those of
/// `kinora_core::settings_ui`, which a test checks.
const SETTING_ROWS: &[(i32, &str, &str, &str, Kind)] = &[
    (
        0,
        "theme",
        "Theme",
        "The photo area always stays dark.",
        Kind::Choice(&[("System", "system"), ("Light", "light"), ("Dark", "dark")]),
    ),
    (
        0,
        "single-instance",
        "Open new files in the same window",
        "Takes effect the next time Kinora starts.",
        Kind::Toggle,
    ),
    (
        0,
        "confirm-delete",
        "Confirm before moving a file to the Trash",
        "",
        Kind::Toggle,
    ),
    (
        1,
        "sort-key",
        "Sort by",
        "",
        Kind::Choice(&[
            ("Name", "name"),
            ("Date modified", "modified"),
            ("Date taken", "taken"),
            ("Size", "size"),
            ("Type", "type"),
        ]),
    ),
    (1, "sort-descending", "Descending order", "", Kind::Toggle),
    (
        1,
        "wrap-around",
        "Wrap around at the ends of the folder",
        "",
        Kind::Toggle,
    ),
    (
        1,
        "wheel",
        "Mouse wheel",
        "Ctrl + wheel always zooms.",
        Kind::Choice(&[("Zoom", "zoom"), ("Previous / next", "navigate")]),
    ),
    (
        1,
        "enlarge-small",
        "Enlarge small images to fit the window",
        "",
        Kind::Toggle,
    ),
    (
        1,
        "transparency",
        "Background of transparent images",
        "",
        Kind::Choice(&[
            ("Checkerboard", "checkerboard"),
            ("Dark", "dark"),
            ("Light", "light"),
        ]),
    ),
    (
        1,
        "slideshow-interval",
        "Slideshow: seconds per photo",
        "",
        Kind::Choice(&[
            ("2", "2"),
            ("4", "4"),
            ("8", "8"),
            ("15", "15"),
            ("30", "30"),
        ]),
    ),
    (
        1,
        "slideshow-shuffle",
        "Slideshow: random order",
        "",
        Kind::Toggle,
    ),
    (
        1,
        "slideshow-videos-to-end",
        "Slideshow: play videos to the end",
        "",
        Kind::Toggle,
    ),
    (
        1,
        "jpeg-quality",
        "JPEG quality when saving",
        "Save as and edited copies. WebP is always saved without loss.",
        Kind::Choice(&[("75", "75"), ("85", "85"), ("92", "92"), ("100", "100")]),
    ),
    (
        2,
        "video-autoplay",
        "Play videos automatically",
        "",
        Kind::Toggle,
    ),
    (
        2,
        "video-skip-seconds",
        "Skip back / forward by",
        "",
        Kind::Choice(&[("5 s", "5"), ("10 s", "10"), ("15 s", "15"), ("30 s", "30")]),
    ),
    (
        2,
        "video-arrow-keys-seek",
        "Arrow keys seek inside videos",
        "Off: Left/Right go to the previous/next file, as for photos.",
        Kind::Toggle,
    ),
    (
        3,
        "lite-mode",
        "Lite mode",
        "Fewer effects and smaller memory budgets for older PCs.",
        Kind::Choice(&[("Automatic", "auto"), ("On", "on"), ("Off", "off")]),
    ),
    (
        3,
        "animations",
        "Animations",
        "System follows your desktop's \u{201c}reduce motion\u{201d} setting. Always off in Lite mode.",
        Kind::Choice(&[("System", "system"), ("On", "on"), ("Off", "off")]),
    ),
    (
        3,
        "renderer",
        "Renderer",
        "Takes effect the next time Kinora starts.",
        Kind::Choice(&[
            ("Automatic", "auto"),
            ("Hardware", "hardware"),
            ("Software", "software"),
        ]),
    ),
    (
        3,
        "video-backend",
        "Video output",
        "Takes effect the next time Kinora starts.",
        Kind::Choice(&[
            ("Automatic", "auto"),
            ("Texture", "texture"),
            ("Window", "window"),
            ("Software", "software"),
        ]),
    ),
    (
        3,
        "video-hardware-decoding",
        "Hardware video decoding",
        "Takes effect the next time Kinora starts.",
        Kind::Toggle,
    ),
    (
        3,
        "cache-mb",
        "Image cache",
        "Takes effect the next time Kinora starts.",
        Kind::Choice(&[
            ("Automatic", "auto"),
            ("128 MB", "128"),
            ("256 MB", "256"),
            ("512 MB", "512"),
            ("1 GB", "1024"),
        ]),
    ),
];

/// The Settings page rows with their current values.
#[must_use]
pub fn setting_rows(s: &Settings) -> ModelRc<SettingRow> {
    let rows: Vec<SettingRow> = SETTING_ROWS
        .iter()
        .map(|(section, key, label, help, kind)| {
            let (kind_name, choices): (&str, Vec<Choice>) = match kind {
                Kind::Toggle => ("toggle", Vec::new()),
                Kind::Choice(list) => (
                    "choice",
                    list.iter()
                        .map(|(label, value)| Choice {
                            label: tr(label).into(),
                            value: (*value).into(),
                        })
                        .collect(),
                ),
            };
            SettingRow {
                section: *section,
                key: (*key).into(),
                label: tr(label).into(),
                help: tr(help).into(),
                kind: kind_name.into(),
                value: settings_ui::get(s, key).unwrap_or_default().into(),
                choices: ModelRc::new(VecModel::from(choices)),
            }
        })
        .collect();
    ModelRc::new(VecModel::from(rows))
}

/// Puts fresh Settings rows into the model the page already shows, changing only the rows
/// that differ and keeping each row's `choices` model when its choices are the same.
/// Replacing the model (as before) rebuilt every row, so the focused toggle or choice was
/// destroyed and keyboard focus was lost after each change (QA UX-02). Returns the fresh
/// model when the shown one can't be updated in place (first fill, different row count).
#[must_use]
pub fn update_setting_rows(
    shown: &ModelRc<SettingRow>,
    fresh: ModelRc<SettingRow>,
) -> Option<ModelRc<SettingRow>> {
    use slint::Model as _;
    if shown.row_count() != fresh.row_count() || shown.row_count() == 0 {
        return Some(fresh);
    }
    for (index, mut row) in fresh.iter().enumerate() {
        let Some(old) = shown.row_data(index) else {
            return Some(fresh);
        };
        if old.key != row.key {
            return Some(fresh);
        }
        if old.choices.iter().eq(row.choices.iter()) {
            row.choices = old.choices.clone();
        }
        if old != row {
            shown.set_row_data(index, row);
        }
    }
    None
}

/// What the renderer and video output are, in plain words.
#[derive(Debug, Clone, Copy)]
pub struct RenderFacts<'a> {
    /// The CPU renderer is in use.
    pub software_renderer: bool,
    /// Video backend label, if a video was played this session.
    pub video_backend: Option<&'a str>,
}

/// Settings → Performance card (brief §7.6 point 5).
#[must_use]
pub fn performance_card(
    hardware: &HardwareInfo,
    lite: bool,
    lite_forced: Option<bool>,
    facts: RenderFacts<'_>,
) -> PerformanceCard {
    let tier = hardware.tier();
    let title = match tier {
        Tier::Lite => tr("Your PC: basic graphics"),
        Tier::Typical => tr("Your PC: standard graphics"),
        Tier::High => tr("Your PC: fast graphics"),
    };
    let detail = match (lite, lite_forced) {
        _ if lite && facts.software_renderer => tr(
            "Lite mode is on: the software renderer is in use (no usable graphics driver, or you chose it).",
        ),
        (true, Some(true)) => tr("Lite mode is on (you turned it on)."),
        (true, _) => tr("Lite mode is on to keep things smooth."),
        (false, Some(false)) if tier == Tier::Lite => {
            tr("Lite mode is off (you turned it off). Things may feel slower.")
        }
        (false, _) => tr("All effects are on."),
    };
    let gpu = match &hardware.gpu {
        kinora_core::hardware::GpuStatus::Hardware(name) => name.clone(),
        kinora_core::hardware::GpuStatus::Software(name) => format!("{name} (software)"),
        kinora_core::hardware::GpuStatus::Unavailable => "no OpenGL".to_owned(),
        kinora_core::hardware::GpuStatus::Unknown => "not checked".to_owned(),
    };
    let ram_gb =
        f64::from(u32::try_from(hardware.total_ram / 1_048_576).unwrap_or(u32::MAX)) / 1024.0;
    let mut facts_line = format!(
        "{} cores · {ram_gb:.1} GB RAM · Graphics: {gpu} · Renderer: {}",
        hardware.cores(),
        if facts.software_renderer {
            "software"
        } else {
            "hardware"
        }
    );
    if let Some(backend) = facts.video_backend {
        facts_line.push_str(" · Video: ");
        facts_line.push_str(backend);
    }
    PerformanceCard {
        title: title.into(),
        detail: detail.into(),
        facts: facts_line.into(),
    }
}

/// Recent files that still exist, for the start screen (at most 5).
#[must_use]
pub fn recent_items(s: &Settings) -> ModelRc<RecentItem> {
    let items: Vec<RecentItem> = s
        .recent
        .iter()
        .map(Path::new)
        .filter(|p| p.is_file())
        .take(5)
        .map(|p| RecentItem {
            name: p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
                .into(),
            folder: p.parent().map(display_folder).unwrap_or_default().into(),
            path: p.to_string_lossy().into_owned().into(),
            video: p
                .extension()
                .and_then(|e| e.to_str())
                .and_then(kinora_core::media::classify_extension)
                == Some(kinora_core::media::MediaKind::Video),
        })
        .collect();
    ModelRc::new(VecModel::from(items))
}

/// A folder for display, with the home folder shortened to `~`.
#[must_use]
pub fn display_folder(dir: &Path) -> String {
    let text = dir.display().to_string();
    if let Some(home) = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        && let Some(rest) = text.strip_prefix(&*home.to_string_lossy())
        && !home.is_empty()
    {
        return format!("~{rest}");
    }
    text
}

/// `4.8 MB`, `812 KB`.
#[must_use]
pub fn human_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * 1024;
    const GB: u64 = 1024 * 1024 * 1024;
    let tenths = |unit: u64| {
        let whole = bytes / unit;
        let tenth = (bytes % unit) * 10 / unit;
        format!("{whole}.{tenth}")
    };
    match bytes {
        b if b >= GB => format!("{} GB", tenths(GB)),
        b if b >= MB => format!("{} MB", tenths(MB)),
        b if b >= KB => format!("{} KB", bytes / KB),
        b => format!("{b} B"),
    }
}

fn date_text(time: SystemTime) -> Option<String> {
    let secs = i64::try_from(time.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs()).ok()?;
    let (y, m, d, hh, mm) = civil_from_unix(secs);
    Some(format!("{y:04}-{m:02}-{d:02} {hh:02}:{mm:02}"))
}

/// Unix seconds → (year, month, day, hour, minute) in UTC (Howard Hinnant's algorithm).
fn civil_from_unix(secs: i64) -> (i64, i64, i64, i64, i64) {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d, rem / 3600, (rem % 3600) / 60)
}

fn section(title: &str, rows: Vec<(&str, String)>) -> Option<InfoSection> {
    let rows: Vec<InfoRow> = rows
        .into_iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(label, value)| InfoRow {
            label: label.into(),
            value: value.into(),
        })
        .collect();
    (!rows.is_empty()).then(|| InfoSection {
        title: title.into(),
        rows: ModelRc::new(VecModel::from(rows)),
    })
}

/// The "File" section, shared by photos and videos.
fn file_section(item: &MediaItem) -> Option<InfoSection> {
    section(
        tr("File"),
        vec![
            ("", item.name.clone()),
            (
                "",
                item.path.parent().map(display_folder).unwrap_or_default(),
            ),
            (
                tr("Size"),
                if item.size > 0 {
                    human_size(item.size)
                } else {
                    String::new()
                },
            ),
            (
                tr("Modified"),
                item.modified.and_then(date_text).unwrap_or_default(),
            ),
        ],
    )
}

/// Info panel for a photo. Returns the sections and the GPS text (empty when none).
#[must_use]
pub fn photo_info(
    item: &MediaItem,
    decoded: Option<&Decoded>,
    exif: &ExifDetails,
) -> (Vec<InfoSection>, String) {
    let mut sections: Vec<InfoSection> = Vec::new();
    sections.extend(file_section(item));
    if let Some(d) = decoded {
        let (w, h) = d.full_size;
        let megapixels = u64::from(w) * u64::from(h) / 100_000;
        sections.extend(section(
            tr("Image"),
            vec![
                (
                    "",
                    format!("{w} × {h} · {}.{} MP", megapixels / 10, megapixels % 10),
                ),
                (tr("Format"), d.format.name().to_owned()),
                (
                    tr("Frames"),
                    d.frames
                        .as_ref()
                        .filter(|f| f.len() > 1)
                        .map(|f| f.len().to_string())
                        .unwrap_or_default(),
                ),
                (
                    tr("Transparency"),
                    if d.has_alpha { tr("yes") } else { "" }.to_owned(),
                ),
            ],
        ));
    }
    let opt = |o: &Option<String>| o.clone().unwrap_or_default();
    sections.extend(section(
        tr("Camera"),
        vec![
            (tr("Taken"), opt(&exif.date_taken)),
            ("", opt(&exif.camera)),
            (tr("Lens"), opt(&exif.lens)),
            (tr("Focal length"), opt(&exif.focal_length)),
            (tr("Aperture"), opt(&exif.aperture)),
            (tr("Exposure"), opt(&exif.shutter)),
            ("ISO", exif.iso.map(|i| i.to_string()).unwrap_or_default()),
            (
                tr("Flash"),
                exif.flash
                    .map(|f| if f { tr("fired") } else { tr("off") }.to_owned())
                    .unwrap_or_default(),
            ),
        ],
    ));
    let gps = exif
        .gps
        .map(|(lat, lon)| kinora_decode::format_gps(lat, lon))
        .unwrap_or_default();
    (sections, gps)
}

/// What mpv reports about the current video (strings as mpv gives them).
#[derive(Debug, Clone, Default)]
pub struct VideoFacts {
    /// Container, e.g. `mp4`.
    pub container: Option<String>,
    /// Video codec description.
    pub video_codec: Option<String>,
    /// Width × height.
    pub size: Option<(i64, i64)>,
    /// Frames per second.
    pub fps: Option<f64>,
    /// Audio codec description.
    pub audio_codec: Option<String>,
    /// Audio channels, e.g. `stereo`.
    pub channels: Option<String>,
    /// Duration in seconds.
    pub duration: Option<f64>,
    /// Total bitrate in bit/s.
    pub bitrate: Option<f64>,
}

/// Info panel for a video.
#[must_use]
pub fn video_info(item: &MediaItem, facts: &VideoFacts) -> Vec<InfoSection> {
    let mut sections: Vec<InfoSection> = Vec::new();
    sections.extend(file_section(item));
    let opt = |o: &Option<String>| o.clone().unwrap_or_default();
    sections.extend(section(
        tr("Video"),
        vec![
            (
                "",
                facts
                    .size
                    .map(|(w, h)| format!("{w} × {h}"))
                    .unwrap_or_default(),
            ),
            (
                tr("Frame rate"),
                facts
                    .fps
                    .filter(|f| *f > 0.0)
                    .map(|f| format!("{f:.2} fps"))
                    .unwrap_or_default(),
            ),
            (tr("Codec"), opt(&facts.video_codec)),
            (tr("Container"), opt(&facts.container)),
            (
                tr("Duration"),
                facts.duration.map(clock).unwrap_or_default(),
            ),
            (
                tr("Bitrate"),
                facts
                    .bitrate
                    .filter(|b| *b > 0.0)
                    .map(|b| format!("{:.1} Mbit/s", b / 1_000_000.0))
                    .unwrap_or_default(),
            ),
        ],
    ));
    sections.extend(section(
        tr("Audio"),
        vec![
            (tr("Codec"), opt(&facts.audio_codec)),
            (tr("Channels"), opt(&facts.channels)),
        ],
    ));
    sections
}

fn clock(seconds: f64) -> String {
    let total = kinora_core::geometry::to_px(seconds.max(0.0));
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_rows_cover_every_key_and_their_values_parse() {
        let mut settings = Settings::default();
        let keys: Vec<&str> = SETTING_ROWS.iter().map(|r| r.1).collect();
        assert_eq!(keys, settings_ui::KEYS);
        for (_, key, _, _, kind) in SETTING_ROWS {
            if let Kind::Choice(list) = kind {
                for (_, value) in *list {
                    settings_ui::set(&mut settings, key, value)
                        .unwrap_or_else(|e| panic!("{key}={value}: {e}"));
                }
            }
        }
    }

    #[test]
    fn settings_update_in_place_keeps_unchanged_rows_and_choice_models() {
        use slint::Model as _;
        let shown = setting_rows(&Settings::default());
        let theme_row = (0..shown.row_count())
            .find(|&i| shown.row_data(i).is_some_and(|r| r.key == "theme"))
            .unwrap();
        let theme_choices = shown.row_data(theme_row).unwrap().choices;
        let mut changed = Settings::default();
        settings_ui::set(&mut changed, "theme", "light").unwrap();
        assert!(update_setting_rows(&shown, setting_rows(&changed)).is_none());
        let row = shown.row_data(theme_row).unwrap();
        assert_eq!(row.value, "light");
        // Same model object: the choice buttons (and the keyboard focus) stay.
        assert_eq!(row.choices, theme_choices);
        // A different row set replaces the model.
        let empty = ModelRc::new(VecModel::from(Vec::<SettingRow>::new()));
        assert!(update_setting_rows(&empty, setting_rows(&changed)).is_some());
    }

    #[test]
    fn sizes() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(2048), "2 KB");
        assert_eq!(human_size(5 * 1024 * 1024 + 512 * 1024), "5.5 MB");
    }

    #[test]
    fn dates() {
        assert_eq!(civil_from_unix(0), (1970, 1, 1, 0, 0));
        assert_eq!(civil_from_unix(1_700_000_000), (2023, 11, 14, 22, 13));
    }

    #[test]
    fn clocks() {
        assert_eq!(clock(75.0), "1:15");
        assert_eq!(clock(3_725.0), "1:02:05");
    }
}
