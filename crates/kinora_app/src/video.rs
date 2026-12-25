//! Video playback in the viewer (brief §5.5, ADR 0002): lazily creates one libmpv player
//! for the first video, picks an output backend (A texture, B child window, C software),
//! falls back down the list when one fails, and drives the transport bar.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use kinora_core::settings::VideoSettings;
use kinora_core::video::{
    self as logic, Backend, BackendChoice, Session, VideoFacts, backend_order, clock, fraction,
    speed_label,
};
use kinora_video::{
    Area, ChildWindow, EndReason, Event, FileId, GlOutput, ParentWindow, Player, PlayerOptions,
    Property, SoftwareOutput, Track, TrackKind, VideoError, VideoFrame, VideoOutput,
};
use slint::{ComponentHandle as _, Model as _, ModelRc, SharedPixelBuffer, VecModel};

use crate::ui::{AppWindow, MenuItem};
use crate::viewer::with_viewer;

thread_local! {
    /// True while a video is the current item (keyboard routing in `main.rs`).
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    /// Backend A lives inside Slint's rendering notifier; this is its state.
    static GL: RefCell<GlSlot> = RefCell::new(GlSlot::default());
}

/// Whether the current item is a video.
pub fn is_active() -> bool {
    ACTIVE.get()
}

#[derive(Default)]
struct GlSlot {
    player: Option<Rc<Player>>,
    output: Option<GlOutput>,
    size: (u32, u32),
    window: Option<slint::Weak<AppWindow>>,
    failed: bool,
    /// A new texture image was set and the first frame is in it.
    has_frame: bool,
}

fn gl_output_ready() -> bool {
    GL.with(|cell| cell.try_borrow().is_ok_and(|s| s.output.is_some()))
}

/// Called from the window's rendering notifier (all states).
pub fn on_rendering(state: &slint::RenderingState, api: &slint::GraphicsAPI<'_>) {
    let failure = GL.with(|cell| {
        let Ok(mut slot) = cell.try_borrow_mut() else {
            return None;
        };
        match state {
            slint::RenderingState::BeforeRendering => before_rendering(&mut slot, api),
            slint::RenderingState::AfterRendering => {
                if let Some(output) = slot.output.as_ref() {
                    output.after_rendering();
                }
                None
            }
            slint::RenderingState::RenderingTeardown => {
                slot.output = None;
                None
            }
            _ => None,
        }
    });
    if let Some(err) = failure {
        slint::Timer::single_shot(Duration::ZERO, move || {
            with_viewer(move |v| v.video_mut().backend_failed(Backend::Texture, &err));
        });
    }
}

fn before_rendering(slot: &mut GlSlot, api: &slint::GraphicsAPI<'_>) -> Option<String> {
    let player = slot.player.clone()?;
    if slot.output.is_none() && !slot.failed {
        let weak = slot.window.clone()?;
        let redraw = move || {
            let _ = weak.upgrade_in_event_loop(|ui| ui.window().request_redraw());
        };
        match GlOutput::new(&player, api, redraw) {
            Ok(output) => slot.output = Some(output),
            Err(err) => {
                slot.failed = true;
                return Some(err.to_string());
            }
        }
    }
    let size = slot.size;
    let output = slot.output.as_mut()?;
    let update = output.before_rendering(api, size);
    if let Some(image) = update.image
        && let Some(ui) = slot.window.as_ref().and_then(slint::Weak::upgrade)
    {
        ui.set_video_frame(image);
        slot.has_frame = true;
    }
    if update.settling
        && let Some(weak) = slot.window.clone()
    {
        slint::Timer::single_shot(Duration::from_millis(160), move || {
            if let Some(ui) = weak.upgrade() {
                ui.window().request_redraw();
            }
        });
    }
    None
}

enum Output {
    Texture,
    Window(Box<ChildWindow>),
    Software(SoftwareOutput),
}

struct Active {
    backend: Backend,
    player: Rc<Player>,
    output: Output,
}

/// The "may stutter" hint for the current file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hint {
    None,
    Shown,
    Dismissed,
}

/// What mpv last told us about the current file.
#[derive(Debug, Default, Clone)]
struct Playback {
    time: Option<f64>,
    duration: Option<f64>,
    paused: bool,
    speed: f64,
    cache: Option<f64>,
    eof: bool,
    looping: bool,
    decoder_drops: i64,
    frame_drops: i64,
    hwdec: Option<String>,
    width: Option<i64>,
    height: Option<i64>,
    tracks: Vec<Track>,
}

/// Video state of the viewer.
pub struct Video {
    window: slint::Weak<AppWindow>,
    /// Remembered across files and sessions (saved with the other settings).
    pub settings: VideoSettings,
    order: Vec<Backend>,
    active: Option<Active>,
    current: Option<PathBuf>,
    playback: Playback,
    ready: bool,
    opened_at: Option<Instant>,
    loaded_at: Option<Instant>,
    /// mpv restarted playback for the current file: its frames are now this file's.
    restarted: bool,
    hint: Hint,
    lite: bool,
    cores: usize,
    /// Counts files shown, so late timers for an earlier file do nothing.
    generation: u64,
    /// The file mpv is playing for us: events of any other file (the previous one, or a
    /// player dropped by a backend fallback) arrive late and are ignored (QA VID-STALE).
    file: Option<FileId>,
    /// Waits for the native window (B) or the GL context (A) before the first load.
    parent_retries: u32,
    /// Last `sub-margin-y` sent to mpv (`UI_SPEC.md` D5), to avoid repeating it.
    sub_margin: Option<i64>,
}

impl std::fmt::Debug for Video {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Video")
            .field("backend", &self.active.as_ref().map(|a| a.backend))
            .finish_non_exhaustive()
    }
}

/// How the UI renders, for the backend choice.
#[derive(Debug, Clone, Copy)]
pub struct UiFacts {
    /// UI renders with OpenGL on a real GPU.
    pub hardware_gl: bool,
    /// Lite mode is on.
    pub lite: bool,
    /// Logical CPU cores.
    pub cores: usize,
}

/// `KINORA_VIDEO_BACKEND=texture|window|software` overrides the setting (testing).
fn backend_choice(settings: &VideoSettings) -> BackendChoice {
    match std::env::var("KINORA_VIDEO_BACKEND").as_deref() {
        Ok("texture" | "a" | "A") => BackendChoice::Texture,
        Ok("window" | "b" | "B") => BackendChoice::Window,
        Ok("software" | "c" | "C") => BackendChoice::Software,
        _ => settings.backend,
    }
}

impl Video {
    /// Sets up the controller; nothing is created until the first video opens.
    pub fn new(window: slint::Weak<AppWindow>, settings: VideoSettings, ui: UiFacts) -> Self {
        let session = Session {
            hardware_gl_ui: ui.hardware_gl,
            // Wayland is detected when backend B starts (its handle is not X11/Win32).
            native_window: !cfg!(target_os = "macos"),
            windows: cfg!(windows),
        };
        let order = backend_order(session, backend_choice(&settings));
        tracing::info!(
            ?order,
            "video backends (tried in this order on the first video)"
        );
        GL.with(|cell| {
            if let Ok(mut slot) = cell.try_borrow_mut() {
                slot.window = Some(window.clone());
            }
        });
        Self {
            window,
            settings,
            order,
            active: None,
            current: None,
            playback: Playback::default(),
            ready: false,
            opened_at: None,
            loaded_at: None,
            restarted: false,
            hint: Hint::None,
            lite: ui.lite,
            cores: ui.cores,
            generation: 0,
            file: None,
            parent_retries: 0,
            sub_margin: None,
        }
    }

    /// The running backend's name, for diagnostics and Settings → Performance.
    #[must_use]
    pub fn backend_label(&self) -> Option<&'static str> {
        self.active.as_ref().map(|a| a.backend.label())
    }

    /// A video is playing (not paused, not at the end).
    #[must_use]
    pub fn is_playing(&self) -> bool {
        self.active.is_some() && !self.playback.paused && !self.playback.eof
    }

    /// The current video reached its end (and doesn't loop).
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.playback.eof && !self.playback.looping
    }

    /// What mpv knows about the current file, for the info panel.
    #[must_use]
    pub fn facts(&self) -> crate::chrome::VideoFacts {
        let Some(player) = self.player() else {
            return crate::chrome::VideoFacts::default();
        };
        crate::chrome::VideoFacts {
            container: player.get_string("file-format"),
            video_codec: player.get_string("video-codec"),
            size: self.playback.width.zip(self.playback.height),
            fps: player.get_f64("container-fps"),
            audio_codec: player.get_string("audio-codec"),
            channels: player.get_string("audio-params/hr-channels"),
            duration: self.playback.duration,
            bitrate: player
                .get_f64("video-bitrate")
                .map(|v| v + player.get_f64("audio-bitrate").unwrap_or(0.0)),
        }
    }

    /// The GPU probe found a software rasteriser: Lite mpv settings, and backend A only
    /// if it was asked for explicitly.
    pub fn software_gl_detected(&mut self) {
        self.lite = true;
        if self.active.is_none() && backend_choice(&self.settings) != BackendChoice::Texture {
            self.order.retain(|b| *b != Backend::Texture);
            tracing::info!(order = ?self.order, "video backends after GPU probe");
        }
    }

    /// Shows `path` (the current item became a video).
    pub fn enter(&mut self, path: &Path) {
        if ACTIVE.get() {
            self.log_stats(); // video → video
        }
        ACTIVE.set(true);
        self.generation = self.generation.wrapping_add(1);
        self.file = None;
        self.current = Some(path.to_path_buf());
        self.ready = false;
        self.hint = Hint::None;
        self.playback = Playback {
            speed: 1.0,
            ..Playback::default()
        };
        self.opened_at = Some(Instant::now());
        self.loaded_at = None;
        self.restarted = false;
        GL.with(|cell| {
            if let Ok(mut slot) = cell.try_borrow_mut() {
                slot.has_frame = false;
            }
        });
        if let Some(ui) = self.window.upgrade() {
            ui.set_video_menu("".into());
        }
        self.push_ui();
        // Run inside the event loop: the native window (backend B) exists by then.
        slint::Timer::single_shot(Duration::ZERO, || {
            with_viewer(|v| v.video_mut().start_current());
        });
    }

    /// The current item is no longer a video: stop playback and hide the output.
    pub fn leave(&mut self) {
        if !ACTIVE.get() {
            return;
        }
        self.log_stats();
        ACTIVE.set(false);
        self.current = None;
        self.file = None;
        self.ready = false;
        if let Some(active) = self.active.as_mut() {
            if let Err(err) = active.player.stop() {
                tracing::debug!(%err, "stop");
            }
            if let Output::Window(child) = &mut active.output {
                child.place(Area::default());
            }
        }
        if let Some(ui) = self.window.upgrade() {
            ui.set_video_ready(false);
            ui.set_stutter_hint(false);
        }
    }

    fn start_current(&mut self) {
        let Some(path) = self.current.clone() else {
            return;
        };
        if self.active.is_none() && !self.create_backend() {
            return;
        }
        let Some(active) = self.active.as_ref() else {
            return;
        };
        if active.backend == Backend::Texture && !gl_output_ready() {
            // Backend A's render context is created on the next rendered frame; loading
            // before it exists makes mpv fail the file ("no video output").
            if let Some(ui) = self.window.upgrade() {
                ui.window().request_redraw();
            }
            if self.parent_retries < 100 {
                self.parent_retries += 1;
                slint::Timer::single_shot(Duration::from_millis(20), || {
                    with_viewer(|v| v.video_mut().start_current());
                });
            } else {
                self.backend_failed(Backend::Texture, "the OpenGL video output never started");
            }
            return;
        }
        let autoplay = self.settings.autoplay;
        let player = Rc::clone(&active.player);
        match player.load(&path, !autoplay) {
            Ok(file) => self.file = Some(file),
            Err(err) => {
                tracing::warn!(%err, "video load failed");
                Self::show_error(&err.to_string());
            }
        }
        self.layout();
    }

    /// Creates the first backend that works. False when none does (error card shown) or
    /// when it must be retried shortly (native window not there yet).
    fn create_backend(&mut self) -> bool {
        while let Some(backend) = self.order.first().copied() {
            match self.try_backend(backend) {
                Ok(Some(active)) => {
                    tracing::info!(backend = backend.label(), "video backend started");
                    self.active = Some(active);
                    return true;
                }
                Ok(None) => return false, // retry scheduled
                Err(err) => {
                    tracing::warn!(backend = backend.label(), %err, "video backend unavailable");
                    self.order.remove(0);
                }
            }
        }
        Self::show_error("Video playback isn't available on this PC (no working video output).");
        false
    }

    fn player_options(&self, output: VideoOutput, software: bool) -> PlayerOptions {
        PlayerOptions {
            output,
            hardware_decoding: self.settings.hardware_decoding,
            lite: self.lite,
            volume: if self.settings.muted {
                0.0
            } else {
                self.settings.volume
            },
            software_scaler: software,
        }
    }

    fn try_backend(&mut self, backend: Backend) -> Result<Option<Active>, VideoError> {
        let events = |file: FileId, e: Event| {
            let _ = slint::invoke_from_event_loop(move || {
                with_viewer(move |v| v.video_mut().on_event(file, e));
            });
        };
        match backend {
            Backend::Texture => {
                let player = Rc::new(Player::new(
                    &self.player_options(VideoOutput::RenderApi, false),
                    events,
                )?);
                GL.with(|cell| {
                    if let Ok(mut slot) = cell.try_borrow_mut() {
                        slot.player = Some(Rc::clone(&player));
                        slot.failed = false;
                    }
                });
                if let Some(ui) = self.window.upgrade() {
                    ui.window().request_redraw();
                }
                Ok(Some(Active {
                    backend,
                    player,
                    output: Output::Texture,
                }))
            }
            Backend::Window => {
                let Some(parent) = self.parent_window()? else {
                    if self.parent_retries < 20 {
                        self.parent_retries += 1;
                        slint::Timer::single_shot(Duration::from_millis(50), || {
                            with_viewer(|v| v.video_mut().start_current());
                        });
                        return Ok(None);
                    }
                    return Err(VideoError::BackendUnavailable("no native window handle"));
                };
                let child = ChildWindow::create(parent)?;
                let player = Rc::new(Player::new(
                    &self.player_options(VideoOutput::Window { wid: child.id() }, false),
                    events,
                )?);
                Ok(Some(Active {
                    backend,
                    player,
                    output: Output::Window(Box::new(child)),
                }))
            }
            Backend::Software => {
                let player =
                    Player::new(&self.player_options(VideoOutput::RenderApi, true), events)?;
                let output = SoftwareOutput::start(&player, |frame| {
                    let _ = slint::invoke_from_event_loop(move || {
                        with_viewer(move |v| v.video_mut().on_software_frame(&frame));
                    });
                })?;
                Ok(Some(Active {
                    backend,
                    player: Rc::new(player),
                    output: Output::Software(output),
                }))
            }
        }
    }

    /// `Ok(None)`: the native window doesn't exist yet (retry). `Err`: it never will
    /// support backend B (Wayland, macOS).
    fn parent_window(&self) -> Result<Option<ParentWindow>, VideoError> {
        use slint::winit_030::WinitWindowAccessor as _;
        use slint::winit_030::winit::raw_window_handle::{HasWindowHandle as _, RawWindowHandle};
        let Some(ui) = self.window.upgrade() else {
            return Ok(None);
        };
        let raw = ui
            .window()
            .with_winit_window(|w| w.window_handle().ok().map(|h| h.as_raw()))
            .flatten();
        match raw {
            None => Ok(None),
            // `h.window` is a C `unsigned long`: 64-bit on Linux, so it is narrowed to an X11
            // XID. Xlib handles never occur on Windows, where the type is already 32-bit.
            #[cfg(not(windows))]
            Some(RawWindowHandle::Xlib(h)) => {
                Ok(u32::try_from(h.window).ok().map(ParentWindow::X11))
            }
            Some(RawWindowHandle::Xcb(h)) => Ok(Some(ParentWindow::X11(h.window.get()))),
            Some(RawWindowHandle::Win32(h)) => Ok(Some(ParentWindow::Win32(h.hwnd.get()))),
            Some(_) => Err(VideoError::BackendUnavailable(
                "this window system has no child-window video (Wayland?)",
            )),
        }
    }

    /// A backend failed after starting: drop it and try the next one with the same file.
    pub fn backend_failed(&mut self, backend: Backend, reason: &str) {
        if self.active.as_ref().is_none_or(|a| a.backend != backend) {
            return;
        }
        tracing::warn!(
            backend = backend.label(),
            reason,
            "video backend failed, falling back"
        );
        self.drop_backend();
        self.order.retain(|b| *b != backend);
        if self.current.is_some() {
            self.start_current();
        }
    }

    fn drop_backend(&mut self) {
        self.file = None;
        // Order matters: outputs (render contexts, child window) before the player.
        GL.with(|cell| {
            if let Ok(mut slot) = cell.try_borrow_mut() {
                slot.player = None;
                slot.output = None;
            }
        });
        if let Some(active) = self.active.take() {
            let Active { output, player, .. } = active;
            if matches!(output, Output::Window(_)) {
                // mpv draws into the child window: stop mpv first, then destroy it.
                drop(player);
                drop(output);
            } else {
                // Render contexts must be freed before the player.
                drop(output);
                drop(player);
            }
        }
    }

    fn log_stats(&self) {
        if let Some(path) = self.current.as_ref() {
            let p = &self.playback;
            tracing::info!(
                target: "kinora_bench",
                file = ?path.file_name(),
                played_s = p.time.unwrap_or(0.0),
                decoder_drops = p.decoder_drops,
                frame_drops = p.frame_drops,
                hwdec = p.hwdec.as_deref().unwrap_or("no"),
                backend = self.active.as_ref().map(|a| a.backend.label()),
                hint = self.hint == Hint::Shown,
                "video stats"
            );
        }
    }

    /// Stops everything (app exit).
    pub fn shutdown(&mut self) {
        self.log_stats();
        self.drop_backend();
    }

    fn show_error(message: &str) {
        let message = message.to_owned();
        slint::Timer::single_shot(Duration::ZERO, move || {
            with_viewer(move |v| v.show_video_error(&message));
        });
    }

    fn on_software_frame(&mut self, frame: &VideoFrame) {
        // Frames rendered before mpv restarted playback belong to the previous video.
        if self.current.is_none() || !self.restarted {
            return;
        }
        let Some(ui) = self.window.upgrade() else {
            return;
        };
        let buffer = SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
            &frame.rgba,
            frame.width,
            frame.height,
        );
        ui.set_video_frame(slint::Image::from_rgba8(buffer));
        self.mark_ready();
    }

    fn mark_ready(&mut self) {
        if self.ready {
            return;
        }
        self.ready = true;
        if let Some(started) = self.opened_at.take() {
            tracing::info!(
                target: "kinora_bench",
                ms = started.elapsed().as_millis(),
                backend = self.active.as_ref().map(|a| a.backend.label()),
                "video first frame"
            );
        }
        self.layout();
        self.push_ui();
    }

    fn on_event(&mut self, file: FileId, event: Event) {
        if self.file != Some(file) {
            tracing::trace!(?event, "event of an earlier file ignored");
            return;
        }
        match event {
            Event::FileLoaded => {
                self.loaded_at = Some(Instant::now());
                if let Some(active) = self.active.as_ref() {
                    self.playback.tracks = active.player.tracks();
                }
            }
            Event::PlaybackRestart => self.on_playback_restart(),
            Event::EndFile(EndReason::Error(message)) if self.current.is_some() => {
                tracing::info!(path = ?self.current, %message, "video failed");
                Self::show_error(
                    "This video can't be played. The file may be damaged or use an unsupported format.",
                );
            }
            Event::Property(p) => self.on_property(p),
            Event::Shutdown => self.drop_backend(),
            _ => {}
        }
        self.push_ui();
    }

    fn on_playback_restart(&mut self) {
        self.restarted = true;
        let Some(active) = self.active.as_ref() else {
            return;
        };
        let has_video = self
            .playback
            .tracks
            .iter()
            .any(|t| t.kind == TrackKind::Video);
        if active.backend == Backend::Window
            && has_video
            && active.player.get_string("vo-configured").as_deref() == Some("no")
        {
            self.backend_failed(Backend::Window, "mpv's video output did not start");
            return;
        }
        match active.backend {
            Backend::Window => self.mark_ready(),
            Backend::Texture => {
                if GL.with(|cell| cell.try_borrow().is_ok_and(|s| s.has_frame)) {
                    self.mark_ready();
                } else {
                    // The first texture is created on the next frame.
                    let generation = self.generation;
                    slint::Timer::single_shot(Duration::from_millis(30), move || {
                        with_viewer(move |v| {
                            let video = v.video_mut();
                            if video.generation == generation {
                                video.mark_ready();
                            }
                        });
                    });
                }
            }
            Backend::Software => {}
        }
        if !has_video {
            // Audio-only file: nothing to wait for.
            self.mark_ready();
        }
        self.check_stutter();
    }

    fn check_stutter(&mut self) {
        if self.hint != Hint::None {
            return;
        }
        let Some(active) = self.active.as_ref() else {
            return;
        };
        let facts = VideoFacts {
            codec: active.player.get_string("video-format").unwrap_or_default(),
            // The short side is the resolution class: a portrait 1080×1920 phone video is
            // 1080p, not "beyond 1080" (QA VID-STUTTER-PORTRAIT), and a 16×4096 strip
            // is tiny.
            height: self
                .playback
                .width
                .zip(self.playback.height)
                .map(|(w, h)| w.min(h))
                .and_then(|h| u32::try_from(h).ok())
                .unwrap_or(0),
            hardware_decoding: self.playback.hwdec.is_some(),
        };
        let drops = self.playback.decoder_drops >= logic::STUTTER_DROPS
            && self
                .loaded_at
                .is_some_and(|t| t.elapsed() < Duration::from_secs(20));
        tracing::debug!(
            ?facts,
            drops = self.playback.decoder_drops,
            lite = self.lite,
            "stutter check"
        );
        if drops || logic::may_stutter(&facts, self.cores, self.lite) {
            tracing::info!(?facts, drops = self.playback.decoder_drops, "stutter hint");
            self.hint = Hint::Shown;
        }
    }

    fn on_property(&mut self, property: Property) {
        let p = &mut self.playback;
        match property {
            Property::TimePos(t) => p.time = t,
            Property::Duration(d) => p.duration = d,
            Property::Pause(paused) => p.paused = paused,
            Property::Volume(v) => {
                if v > 0.0 {
                    self.settings.volume = v;
                }
            }
            Property::Mute(m) => self.settings.muted = m,
            Property::Speed(s) => p.speed = s,
            Property::CacheTime(c) => p.cache = c,
            Property::EofReached(e) => p.eof = e,
            Property::TrackCount(_) | Property::Audio(_) | Property::Subtitle(_) => {
                if let Some(active) = self.active.as_ref() {
                    p.tracks = active.player.tracks();
                }
            }
            Property::Loop(l) => p.looping = l,
            Property::DecoderDrops(d) => {
                p.decoder_drops = d;
                self.check_stutter();
            }
            Property::FrameDrops(d) => p.frame_drops = d,
            Property::HwDec(h) => {
                if h != p.hwdec {
                    tracing::info!(hwdec = ?h, "video decoder");
                }
                p.hwdec = h;
            }
            Property::Width(w) => {
                p.width = w;
                self.video_size_changed();
                self.check_stutter();
            }
            Property::Height(h) => {
                p.height = h;
                self.video_size_changed();
                // mpv reports the size after the first restart: judge the file now.
                self.check_stutter();
            }
        }
    }

    fn video_size_changed(&mut self) {
        if let (Some(w), Some(h), Some(active)) = (
            self.playback.width,
            self.playback.height,
            self.active.as_ref(),
        ) && let (Ok(w), Ok(h)) = (u32::try_from(w), u32::try_from(h))
            && let Output::Software(output) = &active.output
        {
            output.set_video_size(w, h);
        }
        self.layout();
    }

    /// Places the video for the current window size and chrome (call on resize too).
    ///
    /// - A/C: fitted into the window minus the info panel and filmstrip; the transport bar
    ///   floats over it and mpv lifts the subtitles while it is shown (`UI_SPEC.md` D4, D5).
    /// - B: the native window goes between the top bar and the transport bar, and is
    ///   hidden while the Settings page or an overlay covers it (D9).
    pub fn layout(&mut self) {
        let Some(ui) = self.window.upgrade() else {
            return;
        };
        let Some(active) = self.active.as_mut() else {
            return;
        };
        let scale = f64::from(ui.window().scale_factor());
        let size = ui.window().size();
        let px = |l: f32| kinora_core::geometry::to_px(f64::from(l) * scale);
        let win_w = size.width.saturating_sub(px(ui.get_reserve_right()));
        let win_h = size.height;
        let bottom_reserve = px(ui.get_reserve_bottom());
        let overlay = active.backend.overlays();
        ui.set_video_overlay(overlay);
        if let Output::Window(child) = &mut active.output {
            let top = px(ui.get_top_bar_height());
            let bottom = px(ui.get_transport_height()) + bottom_reserve;
            let visible = ACTIVE.get() && self.ready && !ui.get_video_hidden();
            let area = Area {
                x: 0,
                y: i32::try_from(top).unwrap_or(0),
                width: if visible { win_w } else { 0 },
                height: if visible {
                    win_h.saturating_sub(top + bottom)
                } else {
                    0
                },
            };
            child.place(area);
            return;
        }
        let video = (
            self.playback
                .width
                .and_then(|w| u32::try_from(w).ok())
                .unwrap_or(0),
            self.playback
                .height
                .and_then(|h| u32::try_from(h).ok())
                .unwrap_or(0),
        );
        if video.0 == 0 || video.1 == 0 {
            return;
        }
        // Fit into the whole canvas (the chrome overlays it and auto-hides); small videos
        // are enlarged like "fit" for photos.
        let area_h = win_h.saturating_sub(bottom_reserve);
        let zoom =
            (f64::from(win_w) / f64::from(video.0)).min(f64::from(area_h) / f64::from(video.1));
        let fitted = (
            kinora_core::geometry::to_px(f64::from(video.0) * zoom).max(1),
            kinora_core::geometry::to_px(f64::from(video.1) * zoom).max(1),
        );
        let x = i32::try_from((win_w.saturating_sub(fitted.0)) / 2).unwrap_or(0);
        let y_px = (area_h.saturating_sub(fitted.1)) / 2;
        let y = i32::try_from(y_px).unwrap_or(0);
        ui.set_video_x(x);
        ui.set_video_y(y);
        ui.set_video_width(i32::try_from(fitted.0).unwrap_or(0));
        ui.set_video_height(i32::try_from(fitted.1).unwrap_or(0));
        // Subtitles: lift them above the transport bar while it covers the picture.
        let covered_px = if ui.get_transport_over_video() {
            let transport_top = area_h.saturating_sub(px(ui.get_transport_height()));
            (y_px + fitted.1).saturating_sub(transport_top)
        } else {
            0
        };
        let margin = sub_margin_for(covered_px, fitted.1);
        let player = Rc::clone(&active.player);
        match &active.output {
            Output::Software(output) => output.set_area(fitted.0, fitted.1),
            Output::Texture => GL.with(|cell| {
                if let Ok(mut slot) = cell.try_borrow_mut() {
                    slot.size = fitted;
                }
                ui.window().request_redraw();
            }),
            Output::Window(_) => {}
        }
        if self.sub_margin != Some(margin) {
            self.sub_margin = Some(margin);
            if let Err(err) = player.set("sub-margin-y", &margin.to_string()) {
                tracing::debug!(%err, "sub-margin-y");
            }
        }
    }

    fn push_ui(&self) {
        let Some(ui) = self.window.upgrade() else {
            return;
        };
        let p = &self.playback;
        ui.set_video_ready(self.ready);
        ui.set_video_playing(!p.paused && !p.eof);
        ui.set_video_progress(fraction(p.time, p.duration));
        ui.set_video_buffered(fraction(p.cache, p.duration));
        ui.set_video_elapsed(clock(p.time.unwrap_or(0.0)).into());
        ui.set_video_total(clock(p.duration.unwrap_or(0.0)).into());
        let volume = (self.settings.volume / 100.0).clamp(0.0, 1.0);
        // f64 → f32 for the UI: a 0..=1 value.
        ui.set_video_volume(fraction(Some(volume), Some(1.0)));
        ui.set_video_muted(self.settings.muted);
        ui.set_video_speed(speed_label(if p.speed > 0.0 { p.speed } else { 1.0 }).into());
        ui.set_video_looping(p.looping);
        ui.set_video_skip_seconds(i32::try_from(self.settings.skip_seconds).unwrap_or(10));
        ui.set_stutter_hint(self.hint == Hint::Shown);
        let items = |kind: TrackKind, off: Option<&str>| {
            let mut list: Vec<MenuItem> = Vec::new();
            if let Some(label) = off {
                list.push(MenuItem {
                    label: label.into(),
                    command: "sub:no".into(),
                    selected: !p.tracks.iter().any(|t| t.kind == kind && t.selected),
                });
            }
            let prefix = if kind == TrackKind::Audio {
                "audio"
            } else {
                "sub"
            };
            list.extend(p.tracks.iter().filter(|t| t.kind == kind).map(|t| {
                MenuItem {
                    label: if t.external {
                        format!("{} (file)", t.label())
                    } else {
                        t.label()
                    }
                    .into(),
                    command: format!("{prefix}:{}", t.id).into(),
                    selected: t.selected,
                }
            }));
            ModelRc::new(VecModel::from(list))
        };
        let audio = items(TrackKind::Audio, None);
        if !same_items(&ui.get_video_audio_items(), &audio) {
            ui.set_video_audio_items(audio);
        }
        let subs = items(TrackKind::Subtitle, Some("Off"));
        if !same_items(&ui.get_video_subtitle_items(), &subs) {
            ui.set_video_subtitle_items(subs);
        }
        let speeds: Vec<MenuItem> = logic::SPEEDS
            .iter()
            .map(|s| MenuItem {
                label: speed_label(*s).into(),
                command: format!("speed:{s}").into(),
                selected: (s - p.speed).abs() < 1e-6,
            })
            .collect();
        let speeds = ModelRc::new(VecModel::from(speeds));
        if !same_items(&ui.get_video_speed_items(), &speeds) {
            ui.set_video_speed_items(speeds);
        }
    }

    fn player(&self) -> Option<Rc<Player>> {
        self.active.as_ref().map(|a| Rc::clone(&a.player))
    }

    /// Runs a transport-bar or keyboard command. Returns false if unknown.
    pub fn command(&mut self, command: &str) -> bool {
        let Some(player) = self.player() else {
            return matches!(command, "dismiss-hint");
        };
        tracing::debug!(
            command,
            eof = self.playback.eof,
            paused = self.playback.paused,
            "video command"
        );
        let skip = self.settings.skip_seconds.to_string();
        let result = match command {
            "play-pause" => {
                if self.playback.eof {
                    // Don't wait for mpv to report it: a quick second press must pause.
                    self.playback.eof = false;
                    player
                        .command(&["seek", "0", "absolute"])
                        .and_then(|()| player.set("pause", "no"))
                } else {
                    player.command(&["cycle", "pause"])
                }
            }
            "skip-back" => player.command(&["seek", &format!("-{skip}"), "relative"]),
            "skip-forward" => player.command(&["seek", &skip, "relative"]),
            "mute" => player.command(&["cycle", "mute"]),
            "volume-up" => self.change_volume(5.0),
            "volume-down" => self.change_volume(-5.0),
            "loop" => player.set(
                "loop-file",
                if self.playback.looping { "no" } else { "inf" },
            ),
            "frame-step" => player.command(&["frame-step"]),
            "speed-up" | "speed-down" => {
                let speed = logic::step_speed(self.playback.speed, command == "speed-up");
                player.set("speed", &speed.to_string())
            }
            "speed-reset" => player.set("speed", "1"),
            "cycle-sub" => player.command(&["cycle", "sub"]),
            "cycle-audio" => player.command(&["cycle", "audio"]),
            "frame-back-step" => player.command(&["frame-back-step"]),
            "screenshot" => {
                self.screenshot();
                Ok(())
            }
            "open-vlc" => {
                // Through "Open with" (Phase 5), which finds VLC wherever it is installed.
                slint::Timer::single_shot(Duration::ZERO, || {
                    with_viewer(crate::viewer::Viewer::open_with_vlc);
                });
                Ok(())
            }
            "dismiss-hint" => {
                self.hint = Hint::Dismissed;
                Ok(())
            }
            _ => {
                if let Some(speed) = command.strip_prefix("speed:") {
                    player.set("speed", speed)
                } else if let Some(id) = command.strip_prefix("audio:") {
                    player.set("aid", id)
                } else if let Some(id) = command.strip_prefix("sub:") {
                    player.set("sid", id)
                } else {
                    return false;
                }
            }
        };
        if let Err(err) = result {
            tracing::warn!(command, %err, "video command failed");
        }
        self.push_ui();
        true
    }

    fn change_volume(&mut self, delta: f64) -> Result<(), VideoError> {
        let volume = (self.settings.volume + delta).clamp(0.0, 100.0);
        self.set_volume(volume)
    }

    /// Sets the volume (0–100) and unmutes.
    pub fn set_volume(&mut self, volume: f64) -> Result<(), VideoError> {
        let Some(player) = self.player() else {
            return Ok(());
        };
        self.settings.volume = volume.clamp(0.0, 100.0);
        player.set("mute", "no")?;
        player.set("volume", &format!("{:.1}", self.settings.volume))
    }

    /// Click or drag on the seek bar.
    pub fn seek_to(&mut self, fraction: f32) {
        if let Some(player) = self.player() {
            let percent = format!("{:.3}", f64::from(fraction.clamp(0.0, 1.0)) * 100.0);
            // Exact seeks land where clicked; keyframe seeks are cheaper on weak PCs.
            let mode = if self.lite {
                "absolute-percent"
            } else {
                "absolute-percent+exact"
            };
            if let Err(err) = player.command(&["seek", &percent, mode]) {
                tracing::debug!(%err, "seek");
            }
        }
    }

    /// Pointer over the seek bar: show the time there.
    pub fn hover(&self, fraction: f32) {
        if let (Some(ui), Some(duration)) = (self.window.upgrade(), self.playback.duration) {
            ui.set_video_hover_label(clock(f64::from(fraction) * duration).into());
        }
    }

    /// Saves the current frame next to the video (atomic: temp file, then rename).
    fn screenshot(&self) {
        let (Some(player), Some(path)) = (self.player(), self.current.as_ref()) else {
            return;
        };
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("video")
            .to_owned();
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let at = clock(self.playback.time.unwrap_or(0.0)).replace(':', "-");
        let target = unique_path(&dir, &format!("{stem} frame {at}"), "png");
        let temp = dir.join(format!(".{stem}.kinora-frame.tmp.png"));
        let saved = player
            .screenshot_to(&temp)
            .map_err(|e| e.to_string())
            .and_then(|()| std::fs::rename(&temp, &target).map_err(|e| e.to_string()));
        let message = match saved {
            Ok(()) => {
                tracing::info!(path = ?target, "frame saved");
                format!(
                    "Saved {}",
                    target
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("frame")
                )
            }
            Err(err) => {
                let _ = std::fs::remove_file(&temp);
                tracing::warn!(%err, "frame save failed");
                "Couldn't save the frame here (is the folder read-only?)".to_owned()
            }
        };
        slint::Timer::single_shot(Duration::ZERO, move || {
            with_viewer(move |v| v.toast(&message));
        });
    }
}

fn same_items(current: &ModelRc<MenuItem>, new: &ModelRc<MenuItem>) -> bool {
    current.row_count() == new.row_count() && current.iter().zip(new.iter()).all(|(a, b)| a == b)
}

fn unique_path(dir: &Path, stem: &str, extension: &str) -> PathBuf {
    let first = dir.join(format!("{stem}.{extension}"));
    if !first.exists() {
        return first;
    }
    (2..1000)
        .map(|n| dir.join(format!("{stem} ({n}).{extension}")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

/// mpv's `sub-margin-y` (in its 720-line "scaled pixels") that keeps subtitles above
/// `overlap` physical pixels at the bottom of a picture `height` pixels tall. 22 is mpv's
/// default margin.
fn sub_margin_for(overlap: u32, height: u32) -> i64 {
    const DEFAULT: i64 = 22;
    if overlap == 0 || height == 0 {
        return DEFAULT;
    }
    let scaled = u64::from(overlap) * 720 / u64::from(height);
    (DEFAULT + i64::try_from(scaled).unwrap_or(0)).min(600)
}
