//! The viewer controller: folder navigation, background decoding with preloading, the
//! zoom/pan state and producing the on-screen frame.
//!
//! It lives on the UI thread inside `Rc<RefCell<…>>` (C#: a view-model object only touched
//! from the dispatcher thread). Worker threads never touch it directly: they post results
//! back with `slint::invoke_from_event_loop`, which runs [`with_viewer`] on the UI thread.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use kinora_cache::{ByteLru, Completed, WorkerPool};
use kinora_core::folder::{FolderModel, MediaItem, Nav, NavOutcome};
use kinora_core::geometry::{self, FitOptions, Plan, QuarterTurns, Size, View};
use kinora_core::hardware::{Budgets, GpuStatus, HardwareInfo};
use kinora_core::media::MediaKind;
use kinora_core::preload::{self, Priority};
use kinora_core::settings::{Settings, WheelAction};
use kinora_decode::viewport::Scaler;
use kinora_decode::{DecodeError, Decoded, Request, RgbaImage};
use slint::ComponentHandle as _;

use crate::chrome;
use crate::film::Film;
use crate::frame;
use crate::jobs::{MemoryBudget, Tagged, Tracker};
use crate::ui::{AppWindow, CanvasState, Theme};
use crate::video::{self, Video};

mod actions;
mod crop_drag;
mod edit;
mod save_as;

/// What a background job produces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JobKind {
    /// Screen-sized decode (scaled JPEG / full for other formats).
    Screen,
    /// Full-resolution decode (requested when zooming past the screen-sized version).
    Full,
    /// The embedded EXIF thumbnail, as a placeholder.
    Thumbnail,
}

/// Job identity.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct JobKey {
    path: PathBuf,
    kind: JobKind,
}

/// Job result.
#[derive(Debug)]
pub enum JobOutput {
    /// A decode finished (or failed).
    Decoded(Result<Decoded, DecodeError>),
    /// Embedded thumbnail lookup finished.
    Thumbnail(Option<RgbaImage>),
}

/// What the canvas is showing.
#[derive(Debug, Clone)]
enum Shown {
    Nothing,
    Loading {
        path: PathBuf,
        placeholder: Option<Arc<RgbaImage>>,
        since: Instant,
    },
    Image {
        path: PathBuf,
        decoded: Arc<Decoded>,
    },
    Error {
        path: PathBuf,
        error: DecodeError,
    },
    Video {
        path: PathBuf,
    },
}

impl Shown {
    fn path(&self) -> Option<&Path> {
        match self {
            Self::Nothing => None,
            Self::Loading { path, .. }
            | Self::Image { path, .. }
            | Self::Error { path, .. }
            | Self::Video { path } => Some(path),
        }
    }
}

/// Animation playback state for the current image.
struct Animation {
    index: usize,
    paused: bool,
    timer: slint::Timer,
}

/// The viewer.
pub struct Viewer {
    window: slint::Weak<AppWindow>,
    settings: Settings,
    hardware: HardwareInfo,
    budgets: Budgets,
    lite: bool,
    folder: FolderModel,
    pool: WorkerPool<Tagged<JobKey>, JobOutput>,
    cache: ByteLru<PathBuf, Arc<Decoded>>,
    errors: HashMap<PathBuf, DecodeError>,
    pending: Tracker<JobKey>,
    /// Memory shared by all decodes running at the same time (DEC-26).
    memory: MemoryBudget,
    shown: Shown,
    view: View,
    turns: QuarterTurns,
    rotated: Option<(PathBuf, QuarterTurns, usize, Arc<RgbaImage>)>,
    scaler: Scaler,
    animation: Option<Animation>,
    drag_last: Option<(f64, f64)>,
    swipe: f64,
    last_swipe: Instant,
    toast_timer: slint::Timer,
    loading_timer: slint::Timer,
    reduced_note_shown: bool,
    scan_generation: u64,
    bench: Option<Instant>,
    /// When the last navigation started (for the `kinora_bench` timing log).
    nav_started: Option<(Instant, bool)>,
    /// Video playback (Phase 3).
    video: Video,
    /// Filmstrip thumbnails (Phase 4).
    film: Film,
    /// Bumped whenever the info panel's item changes (drops stale EXIF reads).
    info_generation: u64,
    /// Running slideshow, if any.
    slideshow: Option<Slideshow>,
    /// The OS animation preference (`None` until read, or unknown).
    os_animations: Option<bool>,
    /// The CPU renderer is in use (for the Performance card).
    software_renderer: bool,
    /// Phase 5 file actions (Open with, Trash + Undo, rename, folder watching).
    actions: actions::FileActions,
    /// The open in-window dialog, if any.
    dialog: Option<edit::Dialog>,
    /// Edit mode (Phase 6).
    edit: Option<edit::EditSession>,
}

/// A running slideshow (F5).
struct Slideshow {
    timer: slint::Timer,
    /// xorshift state for shuffle (no `rand` dependency needed for this).
    seed: u64,
}

impl std::fmt::Debug for Viewer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Viewer")
            .field("items", &self.folder.len())
            .finish_non_exhaustive()
    }
}

thread_local! {
    static VIEWER: RefCell<Option<Rc<RefCell<Viewer>>>> = const { RefCell::new(None) };
}

/// Runs `f` with the viewer (UI thread only). If the viewer is busy (re-entrant call), the
/// call is retried on the next event-loop turn instead of panicking.
pub fn with_viewer(f: impl FnOnce(&mut Viewer) + 'static) {
    let viewer = VIEWER.with(|v| v.borrow().clone());
    let Some(viewer) = viewer else { return };
    match viewer.try_borrow_mut() {
        Ok(mut v) => f(&mut v),
        Err(_) => slint::Timer::single_shot(Duration::ZERO, move || with_viewer(f)),
    }
}

/// Runs `f` with the viewer only if it is free right now (no retry). For callers that need
/// an answer, such as key handlers.
pub fn with_viewer_now(f: impl FnOnce(&mut Viewer)) {
    let viewer = VIEWER.with(|v| v.borrow().clone());
    if let Some(viewer) = viewer
        && let Ok(mut v) = viewer.try_borrow_mut()
    {
        f(&mut v);
    }
}

/// Options from the command line.
#[derive(Debug, Clone, Copy, Default)]
pub struct StartOptions {
    /// Log the time to first pixel and quit (performance measurements).
    pub bench_startup: Option<Instant>,
    /// Force Lite mode on.
    pub force_lite: bool,
    /// The software renderer is in use.
    pub software_renderer: bool,
    /// The UI renders with OpenGL (backend A possible if the GPU is real).
    pub opengl_renderer: bool,
}

/// Creates the viewer and installs it for [`with_viewer`].
///
/// # Errors
/// If the worker threads can't be started.
pub fn install(
    window: &AppWindow,
    settings: Settings,
    hardware: HardwareInfo,
    options: StartOptions,
) -> anyhow::Result<()> {
    let lite = options.force_lite
        || options.software_renderer
        || settings
            .lite_mode
            .unwrap_or(hardware.tier() == kinora_core::hardware::Tier::Lite);
    let mut budgets = Budgets::for_hardware(&hardware, lite);
    if let Some(mb) = settings.cache_mb {
        budgets.image_cache_bytes = mb.saturating_mul(1024 * 1024);
    }
    tracing::info!(tier = ?hardware.tier(), lite, ?budgets, cores = hardware.cores(), ram_mb = hardware.total_ram / 1_048_576, "hardware profile");
    let pool = WorkerPool::new(
        budgets.decode_workers,
        "decode",
        |done: Completed<Tagged<JobKey>, JobOutput>| {
            // Worker thread → UI thread.
            let _ = slint::invoke_from_event_loop(move || with_viewer(move |v| v.on_job(done)));
        },
    )?;
    window.global::<Theme>().set_lite(lite);
    // Every decode running at once shares this (DEC-26): RAM/2 with the usual RAM/3 cap.
    let memory = MemoryBudget::new(budgets.max_full_decode_bytes.saturating_mul(3) / 2);
    let film = Film::new(lite, if lite { 32 << 20 } else { 64 << 20 }, memory.clone())?;
    window.set_film_items(film.model());
    window.set_shortcut_groups(chrome::shortcut_groups());
    window.set_filmstrip_on(settings.filmstrip);
    window.set_version(env!("CARGO_PKG_VERSION").into());
    window.set_default_helper(kinora_platform::default_app::helper_available());
    let video = Video::new(
        window.as_weak(),
        settings.video.clone(),
        video::UiFacts {
            hardware_gl: options.opengl_renderer && !lite,
            lite,
            cores: hardware.cores(),
        },
    );
    let viewer = Viewer {
        video,
        window: window.as_weak(),
        folder: FolderModel::default(),
        pool,
        cache: ByteLru::new(budgets.image_cache_bytes),
        errors: HashMap::new(),
        pending: Tracker::default(),
        memory,
        shown: Shown::Nothing,
        view: View::Fit,
        turns: QuarterTurns::None,
        rotated: None,
        scaler: Scaler::new(),
        animation: None,
        drag_last: None,
        swipe: 0.0,
        last_swipe: Instant::now(),
        toast_timer: slint::Timer::default(),
        loading_timer: slint::Timer::default(),
        reduced_note_shown: false,
        scan_generation: 0,
        bench: options.bench_startup,
        nav_started: None,
        film,
        info_generation: 0,
        slideshow: None,
        os_animations: None,
        software_renderer: options.software_renderer,
        actions: actions::FileActions::default(),
        dialog: None,
        edit: None,
        settings,
        hardware,
        budgets,
        lite,
    };
    VIEWER.with(|v| *v.borrow_mut() = Some(Rc::new(RefCell::new(viewer))));
    with_viewer(|v| {
        v.apply_appearance();
        v.push_settings_page();
        v.push_state();
    });
    Ok(())
}

/// Returns the settings for saving at exit.
#[must_use]
pub fn settings_snapshot() -> Option<Settings> {
    VIEWER.with(|v| {
        v.borrow().as_ref().and_then(|v| {
            v.try_borrow().ok().map(|v| {
                let mut settings = v.settings.clone();
                settings.video = v.video.settings.clone();
                settings
            })
        })
    })
}

/// Drops the viewer (joins worker threads) before the window goes away.
pub fn uninstall() {
    VIEWER.with(|v| {
        if let Some(viewer) = v.borrow_mut().take()
            && let Ok(mut viewer) = viewer.try_borrow_mut()
        {
            // mpv and its outputs go first, while the window still exists.
            viewer.video.shutdown();
        }
    });
}

impl Viewer {
    /// The video controller.
    pub fn video_mut(&mut self) -> &mut Video {
        &mut self.video
    }

    /// The current video can't be played: show the error card instead.
    pub fn show_video_error(&mut self, message: &str) {
        let Shown::Video { path } = self.shown.clone() else {
            return;
        };
        self.video.leave();
        self.shown = Shown::Error {
            path,
            error: DecodeError::Corrupt(message.to_owned()),
        };
        self.push_state();
    }

    fn ui(&self) -> Option<AppWindow> {
        self.window.upgrade()
    }

    fn fit_options(&self) -> FitOptions {
        FitOptions {
            enlarge_small: self.settings.enlarge_small,
        }
    }

    /// Physical size of the canvas the image is fitted into (the window minus the info
    /// panel and the filmstrip), and the scale factor.
    fn window_size(&self) -> (Size, f64) {
        self.ui().map_or((Size::new(1280, 800), 1.0), |ui| {
            let size = ui.window().size();
            let scale = f64::from(ui.window().scale_factor());
            let px = |l: f32| geometry::to_px(f64::from(l) * scale);
            (
                Size::new(
                    size.width.saturating_sub(px(ui.get_reserve_right())).max(1),
                    size.height
                        .saturating_sub(px(ui.get_reserve_bottom()))
                        .max(1),
                ),
                scale,
            )
        })
    }

    /// Physical size of the whole window (decode targets: they must not change when a
    /// panel opens, or the image would be decoded again).
    fn full_window_size(&self) -> Size {
        self.ui().map_or(Size::new(1280, 800), |ui| {
            let size = ui.window().size();
            Size::new(size.width.max(1), size.height.max(1))
        })
    }

    // ----------------------------------------------------------------- opening

    /// Opens a file (or the first media file of a folder).
    pub fn open(&mut self, path: &Path) {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        if path.is_dir() {
            self.open_folder(&path, None);
            return;
        }
        let item = kinora_platform::folder::item_for(&path).unwrap_or_else(|| MediaItem {
            // Unknown extension given explicitly: try to decode it anyway (content sniffing).
            name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            path: path.clone(),
            kind: MediaKind::Image,
            size: 0,
            modified: None,
            taken: None,
        });
        tracing::info!(path = %path.display(), "open");
        if let Some(text) = path.to_str() {
            self.settings.push_recent(text);
        }
        self.errors.clear();
        let mut folder = FolderModel::single(item);
        folder.set_wrap(self.settings.wrap_around);
        self.folder = folder;
        self.sync_film();
        self.show_current();
        self.scan_folder(kinora_platform::folder::parent_dir(&path), Some(path));
    }

    fn open_folder(&mut self, dir: &Path, opened: Option<PathBuf>) {
        self.folder = FolderModel::default();
        self.shown = Shown::Nothing;
        self.push_state();
        self.scan_folder(dir.to_path_buf(), opened);
    }

    /// Scans the folder on a background thread; the opened file is already on screen.
    fn scan_folder(&mut self, dir: PathBuf, opened: Option<PathBuf>) {
        self.scan_generation += 1;
        let generation = self.scan_generation;
        let with_metadata = self.settings.sort.key != kinora_core::folder::SortKey::Name;
        let spawned = std::thread::Builder::new()
            .name("folder-scan".into())
            .spawn(move || {
                let started = Instant::now();
                let result = kinora_platform::folder::scan(&dir, opened.as_deref(), with_metadata);
                let elapsed = started.elapsed();
                let _ = slint::invoke_from_event_loop(move || {
                    with_viewer(move |v| v.on_scanned(generation, &dir, result, elapsed));
                });
            });
        if let Err(err) = spawned {
            tracing::error!(%err, "could not start the folder scan");
        }
    }

    fn on_scanned(
        &mut self,
        generation: u64,
        dir: &Path,
        result: std::io::Result<Vec<MediaItem>>,
        elapsed: Duration,
    ) {
        if generation != self.scan_generation {
            return;
        }
        match result {
            Ok(items) => {
                tracing::info!(
                    count = items.len(),
                    ms = elapsed.as_millis(),
                    "folder scanned"
                );
                let was_empty = self.folder.is_empty();
                let mut folder = FolderModel::new(Vec::new(), self.settings.sort, None);
                folder.set_wrap(self.settings.wrap_around);
                let current = self.folder.current().cloned();
                folder.replace_items(items);
                if let Some(current) = current {
                    match find_listed(&folder, &current.path, cfg!(windows)) {
                        Some(index) => {
                            let _ = folder.navigate(Nav::To(index));
                        }
                        // The opened file was filtered out (e.g. unknown extension): keep it.
                        None => folder.insert(current),
                    }
                }
                self.folder = folder;
                self.sync_film();
                self.watch_folder(dir);
                if was_empty {
                    self.show_current();
                } else {
                    self.push_state();
                    self.preload();
                }
            }
            Err(err) => tracing::warn!(%err, "could not list the folder"),
        }
    }

    // -------------------------------------------------------------- navigation

    /// Moves through the folder.
    /// Brings the window to the front (a file arrived from another launch). Window
    /// managers may only flash the taskbar entry instead: focus stealing prevention.
    pub fn raise(&self) {
        use slint::winit_030::WinitWindowAccessor as _;
        if let Some(window) = self.window.upgrade() {
            window.window().with_winit_window(|w| {
                w.set_minimized(false);
                w.focus_window();
            });
        }
    }

    pub fn navigate(&mut self, nav: Nav) {
        match self.folder.navigate(nav) {
            NavOutcome::Moved => {
                let cached = self
                    .folder
                    .current()
                    .is_some_and(|i| self.cache.contains(&i.path));
                self.nav_started = Some((Instant::now(), cached));
                self.show_current();
            }
            NavOutcome::AtEnd => self.toast(if matches!(nav, Nav::Previous) {
                chrome::tr("This is the first item in the folder")
            } else {
                chrome::tr("End of folder")
            }),
            NavOutcome::Unchanged => {}
        }
    }

    /// Shows the folder's current item: from cache instantly, else a placeholder while the
    /// decode runs.
    fn show_current(&mut self) {
        if let Some(index) = self.folder.current_index() {
            self.film.navigated(index);
        }
        self.info_generation += 1;
        self.view = View::Fit;
        self.turns = QuarterTurns::None;
        self.animation = None;
        self.drag_last = None;
        let Some(item) = self.folder.current().cloned() else {
            self.shown = Shown::Nothing;
            self.push_state();
            return;
        };
        if item.kind == MediaKind::Video {
            self.shown = Shown::Video {
                path: item.path.clone(),
            };
            self.push_state();
            self.video.enter(&item.path);
            self.preload();
            self.refresh_info();
            return;
        }
        self.video.leave();
        self.shown = if let Some(decoded) = self.cache.get(&item.path).cloned() {
            Shown::Image {
                path: item.path.clone(),
                decoded,
            }
        } else if let Some(error) = self.errors.get(&item.path).cloned() {
            Shown::Error {
                path: item.path.clone(),
                error,
            }
        } else {
            self.arm_loading_timer();
            Shown::Loading {
                path: item.path.clone(),
                placeholder: None,
                since: Instant::now(),
            }
        };
        self.start_animation_if_any();
        self.preload();
        self.push_state();
        self.refresh_info();
    }

    /// Queues the current item and its neighbours (direction-aware) on the decode pool.
    fn preload(&mut self) {
        let Some(current) = self.folder.current_index() else {
            return;
        };
        self.pool.advance_generation();
        // Running jobs stay pending: their result is still used (CACHE-03).
        self.pending.generation_advanced();
        let plan = preload::plan(
            current,
            self.folder.len(),
            self.folder.direction(),
            self.budgets.preload_ahead,
            self.budgets.preload_behind,
            self.settings.wrap_around,
        );
        for (index, priority) in plan {
            let Some(item) = self.folder.items().get(index).cloned() else {
                continue;
            };
            if item.kind != MediaKind::Image
                || self.cache.contains(&item.path)
                || self.errors.contains_key(&item.path)
            {
                continue;
            }
            if priority == Priority::Current && wants_thumbnail(&item.path) {
                self.submit(item.path.clone(), JobKind::Thumbnail, 0);
            }
            #[allow(
                clippy::as_conversions,
                reason = "fieldless enum discriminant → u8 is exact"
            )]
            let level = priority as u8;
            self.submit(item.path.clone(), JobKind::Screen, level);
        }
    }

    fn protected(&self) -> Vec<PathBuf> {
        self.folder
            .current()
            .map(|i| vec![i.path.clone()])
            .unwrap_or_default()
    }

    fn submit(&mut self, path: PathBuf, kind: JobKind, priority: u8) {
        let key = JobKey {
            path: path.clone(),
            kind,
        };
        let Some((tagged, started)) = self.pending.begin(&key) else {
            return;
        };
        let window = self.full_window_size();
        // The item on screen may use the whole per-decode cap; neighbours half of it.
        let cap = self.budgets.max_full_decode_bytes;
        let want = if priority == 0 { cap } else { cap / 2 };
        let memory = self.memory.clone();
        self.pool.submit(tagged, priority, move || {
            started.mark();
            if kind == JobKind::Thumbnail {
                // Reads 256 KB and decodes a small embedded JPEG: no reservation needed.
                return run_job(&path, kind, window, cap);
            }
            let reserved = memory.reserve(want, DECODE_FLOOR_BYTES);
            let output = run_job(&path, kind, window, reserved.bytes());
            // Too large only because other decodes held part of the budget: wait until
            // this one fits, then try again (header parsing made the first try cheap).
            if let JobOutput::Decoded(Err(DecodeError::TooLarge { width, height })) = &output {
                let needed = u64::from(*width) * u64::from(*height) * 4;
                if reserved.bytes() < want && needed <= want {
                    drop(reserved);
                    let reserved = memory.reserve(want, needed);
                    return run_job(&path, kind, window, reserved.bytes());
                }
            }
            output
        });
    }

    fn on_job(&mut self, done: Completed<Tagged<JobKey>, JobOutput>) {
        // A result of a job we stopped waiting for (the file changed or went away since).
        if !self.pending.finish(&done.key) {
            return;
        }
        let JobKey { path, kind } = done.key.key;
        let is_current = self.shown.path() == Some(path.as_path());
        let output = match done.result {
            Ok(output) => output,
            Err(_) => JobOutput::Decoded(Err(DecodeError::Panicked)),
        };
        match output {
            JobOutput::Thumbnail(Some(thumb)) => {
                if let Shown::Loading { placeholder, .. } = &mut self.shown
                    && is_current
                {
                    *placeholder = Some(Arc::new(thumb));
                    self.push_state();
                }
            }
            JobOutput::Thumbnail(None) => {}
            JobOutput::Decoded(Ok(decoded)) => {
                let decoded = Arc::new(decoded);
                // Keep the better of an existing full decode and this one.
                let keep_existing = self
                    .cache
                    .get(&path)
                    .is_some_and(|old| !old.is_reduced() && decoded.is_reduced());
                if !keep_existing {
                    let bytes = decoded.byte_size();
                    self.cache
                        .insert(path.clone(), Arc::clone(&decoded), bytes, &self.protected());
                }
                if is_current
                    && (kind == JobKind::Full || !matches!(self.shown, Shown::Image { .. }))
                {
                    let first = !matches!(self.shown, Shown::Image { .. });
                    self.shown = Shown::Image { path, decoded };
                    self.rotated = None;
                    self.start_animation_if_any();
                    self.push_state();
                    if first {
                        self.refresh_info();
                    }
                }
            }
            JobOutput::Decoded(Err(error)) => {
                tracing::info!(path = %path.display(), %error, "decode failed");
                if kind == JobKind::Full {
                    if is_current {
                        self.toast(chrome::tr(
                            "This image is too large to show at full resolution on this PC",
                        ));
                    }
                    return;
                }
                self.errors.insert(path.clone(), error.clone());
                if is_current {
                    self.shown = Shown::Error { path, error };
                    self.push_state();
                }
            }
        }
    }

    // ----------------------------------------------------------------- zoom / pan

    fn current_image(&self) -> Option<(Arc<Decoded>, Size)> {
        match &self.shown {
            Shown::Image { decoded, .. } => {
                let full = Size::new(decoded.full_size.0, decoded.full_size.1);
                Some((Arc::clone(decoded), self.turns.rotated(full)))
            }
            _ => None,
        }
    }

    /// Zooms by `steps` preset steps around a window point (physical px; `None` = centre).
    pub fn zoom_steps(&mut self, steps: i32, anchor: Option<(f64, f64)>) {
        let Some((_, full)) = self.current_image() else {
            return;
        };
        let (window, _) = self.window_size();
        let current = geometry::plan(full, window, self.view, self.fit_options()).zoom;
        self.zoom_to(geometry::step_zoom(current, steps), anchor);
    }

    fn zoom_to(&mut self, zoom: f64, anchor: Option<(f64, f64)>) {
        let Some((_, full)) = self.current_image() else {
            return;
        };
        let (window, _) = self.window_size();
        let anchor = anchor.unwrap_or((
            f64::from(window.width) / 2.0,
            f64::from(window.height) / 2.0,
        ));
        self.view = geometry::zoom_at(full, window, self.view, self.fit_options(), zoom, anchor);
        self.push_state();
    }

    /// Fit to window.
    pub fn fit(&mut self) {
        self.view = View::Fit;
        self.push_state();
    }

    /// 100 % (one image pixel per physical screen pixel).
    pub fn actual_size(&mut self) {
        self.zoom_to(1.0, None);
    }

    /// Toggles fit ↔ 100 % at a logical point (double-click / toolbar).
    pub fn toggle_fit(&mut self, at_logical: Option<(f64, f64)>) {
        let Some((_, full)) = self.current_image() else {
            return;
        };
        let (window, scale) = self.window_size();
        let at = at_logical.map_or(
            (
                f64::from(window.width) / 2.0,
                f64::from(window.height) / 2.0,
            ),
            |(x, y)| (x * scale, y * scale),
        );
        self.view = geometry::toggle_fit_actual(full, window, self.view, self.fit_options(), at);
        self.push_state();
    }

    /// Rotates the view by 90°.
    pub fn rotate(&mut self, clockwise: bool) {
        if self.current_image().is_none() {
            return;
        }
        self.turns = self.turns.turned(clockwise);
        self.view = View::Fit;
        self.push_state();
    }

    /// Pans by a physical-pixel delta if the image is larger than the window.
    pub fn pan(&mut self, delta: (f64, f64)) {
        let Some((_, full)) = self.current_image() else {
            return;
        };
        let (window, _) = self.window_size();
        if !geometry::can_pan(full, window, self.view, self.fit_options()) {
            return;
        }
        self.view = geometry::pan(full, window, self.view, self.fit_options(), delta);
        self.push_state();
    }

    /// Pans by a fraction of the window (keyboard).
    pub fn pan_step(&mut self, dx: f64, dy: f64) {
        let (window, _) = self.window_size();
        self.pan((
            -dx * f64::from(window.width) * 0.15,
            -dy * f64::from(window.height) * 0.15,
        ));
    }

    /// Mouse wheel / touchpad scroll (logical px).
    pub fn wheel(&mut self, dx: f64, dy: f64, at_logical: (f64, f64), ctrl: bool) {
        let (_, scale) = self.window_size();
        // Horizontal touchpad swipe → previous/next.
        if dx.abs() > dy.abs() && !ctrl {
            if self.last_swipe.elapsed() > Duration::from_millis(400) {
                self.swipe += dx;
                if self.swipe.abs() > 120.0 {
                    let nav = if self.swipe < 0.0 {
                        Nav::Next
                    } else {
                        Nav::Previous
                    };
                    self.swipe = 0.0;
                    self.last_swipe = Instant::now();
                    self.navigate(nav);
                }
            }
            return;
        }
        self.swipe = 0.0;
        if ctrl || self.settings.wheel == WheelAction::Zoom {
            let Some((_, full)) = self.current_image() else {
                return;
            };
            let (window, _) = self.window_size();
            let current = geometry::plan(full, window, self.view, self.fit_options()).zoom;
            let factor = 1.25_f64.powf(dy / 60.0);
            self.zoom_to(
                current * factor,
                Some((at_logical.0 * scale, at_logical.1 * scale)),
            );
        } else if dy.abs() >= 1.0 {
            self.navigate(if dy > 0.0 { Nav::Previous } else { Nav::Next });
        }
    }

    /// Starts a drag (logical px).
    pub fn drag_start(&mut self, at: (f64, f64)) {
        self.drag_last = Some(at);
    }

    /// Continues a drag (logical px).
    pub fn drag_move(&mut self, at: (f64, f64)) {
        let Some(last) = self.drag_last.replace(at) else {
            return;
        };
        let (_, scale) = self.window_size();
        self.pan(((at.0 - last.0) * scale, (at.1 - last.1) * scale));
    }

    /// The window was resized.
    pub fn resized(&mut self) {
        self.push_state();
        self.video.layout();
    }

    // ----------------------------------------------------------------- animation

    fn start_animation_if_any(&mut self) {
        self.animation = None;
        let Shown::Image { decoded, .. } = &self.shown else {
            return;
        };
        let Some(frames) = &decoded.frames else {
            return;
        };
        if frames.len() < 2 {
            return;
        }
        let animation = Animation {
            index: 0,
            paused: false,
            timer: slint::Timer::default(),
        };
        self.animation = Some(animation);
        self.schedule_next_frame();
    }

    fn schedule_next_frame(&mut self) {
        let delay = match (&self.shown, &self.animation) {
            (Shown::Image { decoded, .. }, Some(anim)) if !anim.paused => decoded
                .frames
                .as_ref()
                .and_then(|f| f.get(anim.index))
                .map(|f| f.delay_ms),
            _ => None,
        };
        let (Some(delay), Some(anim)) = (delay, &self.animation) else {
            return;
        };
        anim.timer.start(
            slint::TimerMode::SingleShot,
            Duration::from_millis(u64::from(delay)),
            || {
                with_viewer(|v| v.step_animation(1));
            },
        );
    }

    /// Advances the animation by `delta` frames (wrapping).
    fn step_animation(&mut self, delta: isize) {
        let count = match &self.shown {
            Shown::Image { decoded, .. } => decoded.frames.as_ref().map_or(0, Vec::len),
            _ => 0,
        };
        let Some(anim) = &mut self.animation else {
            return;
        };
        if count == 0 {
            return;
        }
        anim.index = anim
            .index
            .checked_add_signed(delta)
            .map_or(count - 1, |i| i % count);
        self.push_state();
        self.schedule_next_frame();
    }

    /// Space: play/pause animations.
    pub fn toggle_animation(&mut self) -> bool {
        let Some(anim) = &mut self.animation else {
            return false;
        };
        anim.paused = !anim.paused;
        if anim.paused {
            anim.timer.stop();
        } else {
            self.schedule_next_frame();
        }
        true
    }

    /// `,` / `.`: step frames while paused.
    pub fn frame_step(&mut self, forward: bool) -> bool {
        if !self.animation.as_ref().is_some_and(|a| a.paused) {
            return false;
        }
        self.step_animation(if forward { 1 } else { -1 });
        if let Some(anim) = &self.animation {
            anim.timer.stop();
        }
        true
    }

    // ----------------------------------------------------------------- GPU probe

    /// The rendering notifier found out what the GPU really is.
    pub fn on_gpu_probed(&mut self, status: GpuStatus) {
        tracing::info!(?status, "GPU probe");
        let changed = self.settings.last_gpu != status;
        self.settings.last_gpu = status.clone();
        env!("CARGO_PKG_VERSION").clone_into(&mut self.settings.last_gpu_version);
        self.hardware.gpu = status;
        if changed {
            crate::settings_store::save(&self.settings);
        }
        if !self.lite && !self.hardware.gpu.is_hardware() && self.settings.lite_mode.is_none() {
            // Software OpenGL (e.g. llvmpipe): switch to Lite budgets now; the next start
            // uses the CPU renderer directly.
            self.lite = true;
            self.budgets = Budgets::for_hardware(&self.hardware, true);
            self.cache
                .set_budget(self.budgets.image_cache_bytes, &self.protected());
            if let Some(ui) = self.ui() {
                ui.global::<Theme>().set_lite(true);
            }
            self.video.software_gl_detected();
            tracing::info!("software OpenGL detected: Lite mode on");
        }
    }

    // ----------------------------------------------------------------- toasts

    /// Shows a short message at the bottom.
    pub fn toast(&mut self, text: &str) {
        let Some(ui) = self.ui() else { return };
        ui.set_toast(text.into());
        ui.set_toast_action(slint::SharedString::new());
        let weak = self.window.clone();
        self.toast_timer.start(
            slint::TimerMode::SingleShot,
            Duration::from_millis(1800),
            move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_toast(slint::SharedString::new());
                }
            },
        );
    }

    fn arm_loading_timer(&mut self) {
        // Keep the previous frame for a moment (no black flash on quick decodes); after
        // 120 ms with nothing to show, clear it.
        self.loading_timer.start(
            slint::TimerMode::SingleShot,
            Duration::from_millis(120),
            || {
                with_viewer(|v| {
                    if matches!(v.shown, Shown::Loading { .. }) {
                        v.push_state();
                    }
                });
            },
        );
    }

    // ----------------------------------------------------------------- output

    /// Pushes the whole visible state to the UI (cheap except for the viewport render).
    fn push_state(&mut self) {
        let Some(ui) = self.ui() else { return };
        let name = self
            .folder
            .current()
            .map(|i| i.name.clone())
            .unwrap_or_default();
        ui.set_file_name(name.into());
        ui.set_position(self.folder.position_label().unwrap_or_default().into());
        ui.set_can_navigate(self.folder.len() > 1);
        ui.set_file_actions(
            self.folder.current().is_some() && !matches!(self.shown, Shown::Nothing),
        );
        ui.set_film_current(
            self.folder
                .current_index()
                .and_then(|i| i32::try_from(i).ok())
                .unwrap_or(0),
        );
        ui.set_busy(!self.pending.is_empty() && matches!(self.shown, Shown::Loading { .. }));
        match self.shown.clone() {
            Shown::Nothing => {
                ui.set_state(CanvasState::Empty);
                ui.set_frame(slint::Image::default());
                ui.set_zoom_label("".into());
                ui.set_recent(chrome::recent_items(&self.settings));
            }
            Shown::Video { .. } => {
                ui.set_state(CanvasState::Video);
                ui.set_zoom_label("".into());
            }
            Shown::Error { error, path } => {
                ui.set_state(CanvasState::Error);
                ui.set_error_title(chrome::tr("Can't open this file").into());
                ui.set_error_message(error.user_message().into());
                let size = self
                    .folder
                    .current()
                    .filter(|i| i.size > 0)
                    .map(|i| chrome::human_size(i.size));
                let folder = path.parent().map(chrome::display_folder);
                let detail: Vec<String> = [
                    path.file_name().map(|n| n.to_string_lossy().into_owned()),
                    size,
                    folder,
                ]
                .into_iter()
                .flatten()
                .collect();
                ui.set_error_detail(detail.join(" · ").into());
                ui.set_error_actions(path.is_file());
                ui.set_zoom_label("".into());
            }
            Shown::Loading {
                placeholder, since, ..
            } => {
                ui.set_state(CanvasState::Loading);
                match placeholder {
                    Some(thumb) => {
                        let (window, _) = self.window_size();
                        let size = Size::new(thumb.width, thumb.height);
                        let plan = geometry::plan(
                            size,
                            window,
                            View::Fit,
                            FitOptions {
                                enlarge_small: true,
                            },
                        );
                        self.present(&ui, &thumb, &plan, false);
                    }
                    None if since.elapsed() >= Duration::from_millis(110) => {
                        ui.set_frame(slint::Image::default());
                    }
                    None => {}
                }
            }
            Shown::Image { path, decoded } => {
                ui.set_state(CanvasState::Image);
                self.render_image(&ui, &path, &decoded);
            }
        }
    }

    fn render_image(&mut self, ui: &AppWindow, path: &Path, decoded: &Arc<Decoded>) {
        let render_started = Instant::now();
        let frame_index = self.animation.as_ref().map_or(0, |a| a.index);
        let rotated = self.rotated_source(path, decoded, frame_index);
        let source = rotated
            .as_deref()
            .unwrap_or_else(|| frame_of(decoded, frame_index));
        let (window, _) = self.window_size();
        let full = self
            .turns
            .rotated(Size::new(decoded.full_size.0, decoded.full_size.1));
        let plan = geometry::plan(full, window, self.view, self.fit_options());
        // The view is computed in full-size coordinates; map it onto the (maybe reduced)
        // decoded pixels.
        let scale = f64::from(source.width) / f64::from(full.width.max(1));
        let mut scaled = plan;
        scaled.crop = (
            plan.crop.0 * scale,
            plan.crop.1 * scale,
            plan.crop.2 * scale,
            plan.crop.3 * scale,
        );
        scaled.zoom = plan.zoom / scale.max(1e-9);
        if decoded.is_reduced() && scaled.zoom > 1.01 {
            self.request_full(path, decoded);
        }
        self.present(ui, source, &scaled, decoded.has_alpha);
        ui.set_zoom_label(format!("{} %", geometry::to_px(plan.zoom * 100.0)).into());
        // f64 → f32 for the UI: a 0..=1 slider position.
        ui.set_zoom_fraction(kinora_core::video::fraction(
            Some(geometry::zoom_to_slider(plan.zoom)),
            Some(1.0),
        ));
        tracing::debug!(target: "kinora_bench", us = render_started.elapsed().as_micros(), "render");
        if let Some((started, cached)) = self.nav_started.take() {
            tracing::debug!(target: "kinora_bench", us = started.elapsed().as_micros(), cached, "navigation → pixel");
        }
        if let Some(started) = self.bench.take() {
            tracing::info!(ms = started.elapsed().as_millis(), "BENCH first pixel");
            let _ = slint::quit_event_loop();
        }
    }

    fn request_full(&mut self, path: &Path, decoded: &Decoded) {
        let bytes = u64::from(decoded.full_size.0) * u64::from(decoded.full_size.1) * 4;
        if bytes > self.budgets.max_full_decode_bytes {
            if !self.reduced_note_shown {
                self.reduced_note_shown = true;
                self.toast(chrome::tr(
                    "Showing a reduced version: this image is too large for this PC's memory",
                ));
            }
            return;
        }
        self.submit(path.to_path_buf(), JobKind::Full, 0);
    }

    /// The decoded frame rotated by the view rotation (cached for the current image);
    /// `None` when not rotated: then the decoded pixels are used as they are. (This used to
    /// copy the whole image on every repaint — every pan or zoom step — QA APP-01.)
    fn rotated_source(
        &mut self,
        path: &Path,
        decoded: &Decoded,
        frame_index: usize,
    ) -> Option<Arc<RgbaImage>> {
        if self.turns == QuarterTurns::None {
            return None;
        }
        let image = frame_of(decoded, frame_index);
        if let Some((p, t, i, img)) = &self.rotated
            && p == path
            && *t == self.turns
            && *i == frame_index
        {
            return Some(Arc::clone(img));
        }
        let quarters = match self.turns {
            QuarterTurns::None => 0,
            QuarterTurns::Cw90 => 1,
            QuarterTurns::Half => 2,
            QuarterTurns::Cw270 => 3,
        };
        let rotated = Arc::new(image.clone().rotated_quarters(quarters));
        self.rotated = Some((
            path.to_path_buf(),
            self.turns,
            frame_index,
            Arc::clone(&rotated),
        ));
        Some(rotated)
    }

    fn present(&mut self, ui: &AppWindow, source: &RgbaImage, plan: &Plan, alpha: bool) {
        match self.scaler.render(source, plan) {
            Ok(mut out) => {
                if alpha {
                    frame::flatten(&mut out, self.settings.transparency, plan.offset);
                }
                ui.set_frame(frame::to_slint(&out));
                ui.set_frame_x(i32::try_from(plan.offset.0).unwrap_or(0));
                ui.set_frame_y(i32::try_from(plan.offset.1).unwrap_or(0));
                ui.set_frame_width(i32::try_from(out.width).unwrap_or(0));
                ui.set_frame_height(i32::try_from(out.height).unwrap_or(0));
            }
            Err(err) => tracing::error!(%err, "viewport render failed"),
        }
    }
}

/// Phase 4: chrome, panels, settings page, slideshow.
impl Viewer {
    /// The filmstrip thumbnails.
    pub fn film_mut(&mut self) -> &mut Film {
        &mut self.film
    }

    /// Hands the current folder list to the filmstrip.
    fn sync_film(&mut self) {
        let current = self.folder.current_index().unwrap_or(0);
        self.film.set_items(self.folder.items(), current);
        if let Some(ui) = self.ui() {
            let scale = f64::from(ui.window().scale_factor());
            self.film.set_thumb_px(geometry::to_px(72.0 * scale));
            self.film.set_active(ui.get_filmstrip_on());
        }
    }

    /// Filmstrip cell clicked.
    pub fn film_select(&mut self, index: usize) {
        if index < self.folder.len() {
            self.navigate(Nav::To(index));
        }
    }

    /// F: filmstrip on/off (remembered).
    pub fn toggle_filmstrip(&mut self) {
        let Some(ui) = self.ui() else { return };
        let on = !ui.get_filmstrip_on();
        ui.set_filmstrip_on(on);
        self.settings.filmstrip = on;
        self.sync_film();
    }

    /// I / Alt+Enter: info panel on/off.
    pub fn toggle_info(&mut self) {
        let Some(ui) = self.ui() else { return };
        ui.set_info_on(!ui.get_info_on());
        self.refresh_info();
    }

    /// Fills the info panel for the current item (EXIF is read on a helper thread).
    pub fn refresh_info(&mut self) {
        let Some(ui) = self.ui() else { return };
        if !ui.get_info_on() {
            return;
        }
        let Some(mut item) = self.folder.current().cloned() else {
            ui.set_info_sections(slint::ModelRc::default());
            ui.set_info_gps("".into());
            return;
        };
        // The folder scan only reads names (cheap on slow disks); stat this one file.
        if item.size == 0
            && let Ok(meta) = std::fs::metadata(&item.path)
        {
            item.size = meta.len();
            item.modified = meta.modified().ok();
        }
        if item.kind == MediaKind::Video {
            let sections = chrome::video_info(&item, &self.video.facts());
            ui.set_info_sections(slint::ModelRc::new(slint::VecModel::from(sections)));
            ui.set_info_gps("".into());
            return;
        }
        let decoded = match &self.shown {
            Shown::Image { decoded, .. } => Some(Arc::clone(decoded)),
            _ => None,
        };
        // Show what we know now; EXIF follows.
        let (sections, _) = chrome::photo_info(
            &item,
            decoded.as_deref(),
            &kinora_decode::ExifDetails::default(),
        );
        ui.set_info_sections(slint::ModelRc::new(slint::VecModel::from(sections)));
        ui.set_info_gps("".into());
        let generation = self.info_generation;
        let path = item.path.clone();
        let spawned = std::thread::Builder::new()
            .name("exif".into())
            .spawn(move || {
                // EXIF sits near the start of JPEG/TIFF/HEIF/PNG/WebP files.
                let details = read_head(&path, 1024 * 1024)
                    .map(|bytes| kinora_decode::read_exif_details(&bytes))
                    .unwrap_or_default();
                let _ = slint::invoke_from_event_loop(move || {
                    with_viewer(move |v| v.on_exif(generation, &details));
                });
            });
        if let Err(err) = spawned {
            tracing::warn!(%err, "could not read EXIF");
        }
    }

    fn on_exif(&mut self, generation: u64, details: &kinora_decode::ExifDetails) {
        if generation != self.info_generation {
            return;
        }
        let (Some(ui), Some(mut item)) = (self.ui(), self.folder.current().cloned()) else {
            return;
        };
        if item.size == 0
            && let Ok(meta) = std::fs::metadata(&item.path)
        {
            item.size = meta.len();
            item.modified = meta.modified().ok();
        }
        let decoded = match &self.shown {
            Shown::Image { decoded, .. } => Some(Arc::clone(decoded)),
            _ => None,
        };
        let (sections, gps) = chrome::photo_info(&item, decoded.as_deref(), details);
        ui.set_info_sections(slint::ModelRc::new(slint::VecModel::from(sections)));
        ui.set_info_gps(gps.into());
    }

    /// Zoom slider moved (0..=1).
    pub fn zoom_slider(&mut self, position: f64) {
        self.zoom_to(geometry::slider_to_zoom(position), None);
    }

    // ----------------------------------------------------------------- appearance

    /// The desktop's accessibility preferences arrived (read on a helper thread).
    pub fn set_desktop_prefs(&mut self, prefs: kinora_platform::desktop::DesktopPrefs) {
        tracing::info!(?prefs, "desktop preferences");
        self.os_animations = prefs.animations;
        if let Some(ui) = self.ui() {
            ui.global::<Theme>().set_high_contrast(prefs.high_contrast);
        }
        self.apply_appearance();
    }

    /// Theme, Lite look and motion from the settings, tier and OS preference.
    fn apply_appearance(&mut self) {
        let Some(ui) = self.ui() else { return };
        let theme = ui.global::<Theme>();
        theme.set_mode(match self.settings.theme {
            kinora_core::settings::ThemeChoice::System => 0,
            kinora_core::settings::ThemeChoice::Light => 1,
            kinora_core::settings::ThemeChoice::Dark => 2,
        });
        // A forced Lite setting applies to the look at once (budgets: next start).
        let lite = match self.settings.lite_mode {
            Some(on) => on || self.software_renderer,
            None => self.lite,
        };
        theme.set_lite(lite);
        self.film.set_lite(lite);
        let animate = self.settings.animations.animate(self.os_animations, lite);
        theme.set_reduce_motion(!animate);
    }

    // ----------------------------------------------------------------- settings page

    /// Opens or closes the Settings page.
    pub fn set_settings_open(&mut self, open: bool) {
        let Some(ui) = self.ui() else { return };
        if open {
            self.stop_slideshow();
            self.push_settings_page();
        } else {
            ui.set_restart_note("".into());
        }
        ui.set_settings_open(open);
        ui.set_more_open(false);
        if open && self.video.is_playing() {
            let _ = self.video.command("play-pause");
        }
    }

    fn push_settings_page(&self) {
        let Some(ui) = self.ui() else { return };
        let fresh = chrome::setting_rows(&self.settings_with_video());
        if let Some(rows) = chrome::update_setting_rows(&ui.get_setting_rows(), fresh) {
            ui.set_setting_rows(rows);
        }
        ui.set_performance(chrome::performance_card(
            &self.hardware,
            self.lite,
            self.settings.lite_mode,
            chrome::RenderFacts {
                software_renderer: self.software_renderer,
                video_backend: self.video.backend_label(),
            },
        ));
        ui.set_diagnostics(self.diagnostics().into());
    }

    fn diagnostics(&self) -> String {
        format!(
            "Kinora {} · {} {} · tier {:?} · lite {} · renderer {} · GPU {:?} · video {} · cores {} · RAM {} MB",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            self.hardware.tier(),
            self.lite,
            if self.software_renderer {
                "software"
            } else {
                crate::renderer::HARDWARE
            },
            self.hardware.gpu,
            self.video.backend_label().unwrap_or("not started"),
            self.hardware.cores(),
            self.hardware.total_ram / 1_048_576,
        )
    }

    /// A control on the Settings page changed.
    pub fn setting_changed(&mut self, key: &str, value: &str) {
        let mut settings = self.settings.clone();
        settings.video = self.video.settings.clone();
        match kinora_core::settings_ui::set(&mut settings, key, value) {
            Ok(effect) => {
                self.video.settings = settings.video.clone();
                self.settings = settings;
                crate::settings_store::save(&self.settings_with_video());
                self.apply_effect(effect);
            }
            Err(err) => tracing::warn!(%err, "setting refused"),
        }
        self.push_settings_page();
    }

    fn settings_with_video(&self) -> Settings {
        let mut settings = self.settings.clone();
        settings.video = self.video.settings.clone();
        settings
    }

    fn apply_effect(&mut self, effect: kinora_core::settings_ui::Effect) {
        if effect.resort {
            let current = self.folder.current().map(|i| i.path.clone());
            let items = self.folder.items().to_vec();
            let mut folder = FolderModel::new(items, self.settings.sort, current.as_deref());
            folder.set_wrap(self.settings.wrap_around);
            self.folder = folder;
            self.sync_film();
        }
        if effect.redraw {
            self.push_state();
        }
        if effect.appearance {
            self.apply_appearance();
        }
        if effect.restart
            && let Some(ui) = self.ui()
        {
            ui.set_restart_note(chrome::tr("Restart Kinora to apply this change.").into());
        }
    }

    /// Buttons on the Settings page.
    pub fn settings_action(&mut self, action: &str) {
        if action == "default-viewer" {
            Self::make_default_viewer();
            return;
        }
        if action == "reset" {
            let keep = Settings {
                recent: std::mem::take(&mut self.settings.recent),
                window: self.settings.window,
                last_gpu: self.settings.last_gpu.clone(),
                last_gpu_version: self.settings.last_gpu_version.clone(),
                ..Settings::default()
            };
            self.settings = keep;
            self.video.settings = self.settings.video.clone();
            crate::settings_store::save(&self.settings);
            self.apply_effect(kinora_core::settings_ui::Effect {
                resort: true,
                redraw: true,
                appearance: true,
                restart: true,
            });
            if let Some(ui) = self.ui() {
                ui.set_filmstrip_on(false);
            }
            self.push_settings_page();
        }
    }

    // ----------------------------------------------------------------- slideshow

    /// F5: start or stop the slideshow.
    pub fn toggle_slideshow(&mut self) -> bool {
        if self.slideshow.is_some() {
            self.stop_slideshow();
            return false;
        }
        if self.folder.len() < 2 {
            self.toast(chrome::tr("A slideshow needs more than one item"));
            return false;
        }
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0x9E37_79B9_7F4A_7C15, |d| {
                u64::try_from(d.as_nanos() & u128::from(u64::MAX)).unwrap_or(1)
            })
            | 1;
        let timer = slint::Timer::default();
        let interval =
            Duration::from_secs(u64::from(self.settings.slideshow.interval_seconds.max(1)));
        timer.start(slint::TimerMode::Repeated, interval, || {
            with_viewer(Viewer::slideshow_tick);
        });
        self.slideshow = Some(Slideshow { timer, seed });
        if let Some(ui) = self.ui() {
            ui.set_chrome_shown(false);
        }
        self.toast(chrome::tr("Slideshow · Space to pause · Esc to stop"));
        true
    }

    /// Space during a slideshow pauses / continues it (`UI_SPEC.md` §3.13; it only paused an
    /// animated image before — UX-05). `false` when no slideshow runs.
    pub fn toggle_slideshow_pause(&mut self) -> bool {
        let Some(show) = &self.slideshow else {
            return false;
        };
        if show.timer.running() {
            show.timer.stop();
            self.toast(chrome::tr("Slideshow paused · Space to continue"));
        } else {
            show.timer.restart();
            self.toast(chrome::tr("Slideshow · Space to pause · Esc to stop"));
        }
        true
    }

    /// Stops a running slideshow.
    pub fn stop_slideshow(&mut self) {
        if let Some(show) = self.slideshow.take() {
            show.timer.stop();
        }
    }

    fn slideshow_tick(&mut self) {
        let wait_for_video = self.settings.slideshow.videos_to_end
            && matches!(self.shown, Shown::Video { .. })
            && !self.video.is_finished();
        if wait_for_video {
            return;
        }
        let len = self.folder.len();
        let current = self.folder.current_index().unwrap_or(0);
        let next = if self.settings.slideshow.shuffle {
            let Some(show) = self.slideshow.as_mut() else {
                return;
            };
            // xorshift64: plenty for picking the next photo.
            show.seed ^= show.seed << 13;
            show.seed ^= show.seed >> 7;
            show.seed ^= show.seed << 17;
            let pick =
                usize::try_from(show.seed % u64::try_from(len.max(1)).unwrap_or(1)).unwrap_or(0);
            if pick == current {
                (pick + 1) % len.max(1)
            } else {
                pick
            }
        } else {
            (current + 1) % len.max(1)
        };
        self.navigate(Nav::To(next));
    }

    // ----------------------------------------------------------------- Esc

    /// Esc closes the innermost thing (`UI_SPEC.md` §4): dialog / Open with / rename → menu →
    /// overlay → settings → edit mode (asks if unsaved) → slideshow → info panel → full
    /// screen. Returns `true` when something was closed.
    pub fn escape(&mut self) -> bool {
        if self.escape_actions() {
            return true;
        }
        let Some(ui) = self.ui() else { return false };
        if ui.get_more_open() {
            ui.set_more_open(false);
        } else if ui.get_video_menu() != "" {
            ui.set_video_menu("".into());
        } else if ui.get_shortcuts_open() {
            ui.set_shortcuts_open(false);
        } else if ui.get_settings_open() {
            self.set_settings_open(false);
        } else if self.edit.is_some() {
            // After the overlays: ? and Ctrl+, also open over the edit view, and Esc used to
            // ask "Save your changes?" behind them (QA UX-03).
            let _ = self.request_leave_edit(false);
        } else if self.slideshow.is_some() {
            self.stop_slideshow();
            return false; // also leave full screen
        } else if ui.get_info_on() {
            ui.set_info_on(false);
        } else {
            return false;
        }
        true
    }
}

/// Where `path` is in the list. With `case_insensitive` (Windows) a name that differs only
/// in case is the same file: a file opened as `c:\photos\img.jpg` while the scan lists
/// `C:\Photos\IMG.JPG` was inserted a second time (QA, suspected by CORE design note 5).
fn find_listed(folder: &FolderModel, path: &Path, case_insensitive: bool) -> Option<usize> {
    folder.position_of(path).or_else(|| {
        if !case_insensitive {
            return None;
        }
        let key = path.to_string_lossy().to_lowercase();
        folder
            .items()
            .iter()
            .position(|i| i.path.to_string_lossy().to_lowercase() == key)
    })
}

/// The pixels of animation frame `index` (the still image when there are no frames).
fn frame_of(decoded: &Decoded, index: usize) -> &RgbaImage {
    decoded
        .frames
        .as_ref()
        .and_then(|f| f.get(index))
        .map_or(&decoded.image, |f| &f.image)
}

/// A decode waits for the shared budget while less than this is free (16 MP of RGBA).
pub const DECODE_FLOOR_BYTES: u64 = 64 << 20;

/// Only formats that usually carry an EXIF thumbnail are worth a thumbnail job.
fn wants_thumbnail(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(
            e.to_ascii_lowercase().as_str(),
            "jpg" | "jpeg" | "jpe" | "jfif" | "tif" | "tiff"
        )
    })
}

/// Runs on a worker thread.
fn run_job(path: &Path, kind: JobKind, window: Size, max_bytes: u64) -> JobOutput {
    let started = Instant::now();
    if kind == JobKind::Thumbnail {
        // EXIF lives near the start of the file: read at most 256 KB (cheap on slow disks).
        let head = read_head(path, 256 * 1024);
        return JobOutput::Thumbnail(
            head.and_then(|bytes| kinora_decode::embedded_thumbnail(&bytes)),
        );
    }
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) => {
            return JobOutput::Decoded(Err(DecodeError::Corrupt(format!(
                "could not read the file: {err}"
            ))));
        }
    };
    let extension = path.extension().and_then(|e| e.to_str());
    let target = (kind == JobKind::Screen).then_some((window.width, window.height));
    let result = kinora_decode::decode(
        &Request::new(&bytes)
            .extension(extension)
            .target(target)
            .max_bytes(max_bytes),
    );
    if let Ok(decoded) = &result {
        tracing::debug!(
            path = %path.display(),
            ?kind,
            w = decoded.image.width,
            h = decoded.image.height,
            ms = started.elapsed().as_millis(),
            "decoded"
        );
    }
    JobOutput::Decoded(result)
}

fn read_head(path: &Path, limit: u64) -> Option<Vec<u8>> {
    use std::io::Read as _;
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(limit).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(path: &str) -> MediaItem {
        MediaItem {
            name: Path::new(path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            path: PathBuf::from(path),
            kind: MediaKind::Image,
            size: 0,
            modified: None,
            taken: None,
        }
    }

    #[test]
    fn opened_path_matching_the_scan_only_by_case_is_found_on_windows_rules() {
        let folder = FolderModel::new(
            vec![item("C:/Photos/A.jpg"), item("C:/Photos/IMG.JPG")],
            kinora_core::folder::SortOrder::default(),
            None,
        );
        let opened = Path::new("c:/photos/img.jpg");
        assert_eq!(find_listed(&folder, opened, true), Some(1));
        // Case-sensitive file systems: a different file.
        assert_eq!(find_listed(&folder, opened, false), None);
        assert_eq!(
            find_listed(&folder, Path::new("C:/Photos/A.jpg"), false),
            Some(0)
        );
    }
}
