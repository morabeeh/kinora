//! The viewer controller: folder navigation, background decoding with preloading, the
//! zoom/pan state and producing the on-screen frame.
//!
//! It lives on the UI thread inside `Rc<RefCell<…>>` (C#: a view-model object only touched
//! from the dispatcher thread). Worker threads never touch it directly: they post results
//! back with `slint::invoke_from_event_loop`, which runs [`with_viewer`] on the UI thread.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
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

use crate::frame;
use crate::ui::{AppWindow, CanvasState, Theme};
use crate::video::{self, Video};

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
    pool: WorkerPool<JobKey, JobOutput>,
    cache: ByteLru<PathBuf, Arc<Decoded>>,
    errors: HashMap<PathBuf, DecodeError>,
    pending: HashSet<JobKey>,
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
        |done: Completed<JobKey, JobOutput>| {
            // Worker thread → UI thread.
            let _ = slint::invoke_from_event_loop(move || with_viewer(move |v| v.on_job(done)));
        },
    )?;
    window.global::<Theme>().set_lite(lite);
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
        pending: HashSet::new(),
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
        settings,
        hardware,
        budgets,
        lite,
    };
    VIEWER.with(|v| *v.borrow_mut() = Some(Rc::new(RefCell::new(viewer))));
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

    /// Physical window size and scale factor.
    fn window_size(&self) -> (Size, f64) {
        self.ui().map_or((Size::new(1280, 800), 1.0), |ui| {
            let size = ui.window().size();
            (
                Size::new(size.width.max(1), size.height.max(1)),
                f64::from(ui.window().scale_factor()),
            )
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
                    with_viewer(move |v| v.on_scanned(generation, result, elapsed));
                });
            });
        if let Err(err) = spawned {
            tracing::error!(%err, "could not start the folder scan");
        }
    }

    fn on_scanned(
        &mut self,
        generation: u64,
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
                    match folder.position_of(&current.path) {
                        Some(index) => {
                            let _ = folder.navigate(Nav::To(index));
                        }
                        // The opened file was filtered out (e.g. unknown extension): keep it.
                        None => folder.insert(current),
                    }
                }
                self.folder = folder;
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
                "This is the first item in the folder"
            } else {
                "End of folder"
            }),
            NavOutcome::Unchanged => {}
        }
    }

    /// Shows the folder's current item: from cache instantly, else a placeholder while the
    /// decode runs.
    fn show_current(&mut self) {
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
    }

    /// Queues the current item and its neighbours (direction-aware) on the decode pool.
    fn preload(&mut self) {
        let Some(current) = self.folder.current_index() else {
            return;
        };
        self.pool.advance_generation();
        self.pending.clear();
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
        if !self.pending.insert(key.clone()) {
            return;
        }
        let (window, _) = self.window_size();
        let max_bytes = self.budgets.max_full_decode_bytes;
        self.pool.submit(key, priority, move || {
            run_job(&path, kind, window, max_bytes)
        });
    }

    fn on_job(&mut self, done: Completed<JobKey, JobOutput>) {
        self.pending.remove(&done.key);
        let JobKey { path, kind } = done.key;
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
                    self.shown = Shown::Image { path, decoded };
                    self.rotated = None;
                    self.start_animation_if_any();
                    self.push_state();
                }
            }
            JobOutput::Decoded(Err(error)) => {
                tracing::info!(path = %path.display(), %error, "decode failed");
                if kind == JobKind::Full {
                    if is_current {
                        self.toast("This image is too large to show at full resolution on this PC");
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
        ui.set_busy(!self.pending.is_empty() && matches!(self.shown, Shown::Loading { .. }));
        match self.shown.clone() {
            Shown::Nothing => {
                ui.set_state(CanvasState::Empty);
                ui.set_frame(slint::Image::default());
                ui.set_zoom_label("".into());
            }
            Shown::Video { .. } => {
                ui.set_state(CanvasState::Video);
                ui.set_zoom_label("".into());
            }
            Shown::Error { error, .. } => {
                ui.set_state(CanvasState::Error);
                ui.set_error_title("Can't open this file".into());
                ui.set_error_message(error.user_message().into());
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
        let frame_index = self.animation.as_ref().map_or(0, |a| a.index);
        let source = self.display_source(path, decoded, frame_index);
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
        self.present(ui, &source, &scaled, decoded.has_alpha);
        ui.set_zoom_label(format!("{} %", geometry::to_px(plan.zoom * 100.0)).into());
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
                self.toast(
                    "Showing a reduced version: this image is too large for this PC's memory",
                );
            }
            return;
        }
        self.submit(path.to_path_buf(), JobKind::Full, 0);
    }

    /// The decoded frame, rotated by the view rotation (cached for the current image).
    fn display_source(
        &mut self,
        path: &Path,
        decoded: &Decoded,
        frame_index: usize,
    ) -> Arc<RgbaImage> {
        let image = decoded
            .frames
            .as_ref()
            .and_then(|f| f.get(frame_index))
            .map_or(&decoded.image, |f| &f.image);
        if self.turns == QuarterTurns::None {
            return Arc::new(image.clone());
        }
        if let Some((p, t, i, img)) = &self.rotated
            && p == path
            && *t == self.turns
            && *i == frame_index
        {
            return Arc::clone(img);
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
        rotated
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
