//! Safe wrapper around one libmpv instance (`mpv_handle`).
//!
//! Ownership (see `docs/learning/17-ffi.md`): [`Player`] owns the event thread. The raw
//! handle sits in an `Arc<Handle>` that render contexts also hold, so libmpv is destroyed
//! only after the event thread has stopped **and** every render context is freed, the
//! order `render.h` requires.
#![allow(
    unsafe_code,
    reason = "wraps the libmpv C API; every block has a SAFETY comment"
)]

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use crate::VideoError;
use crate::ffi;

/// The raw handle. libmpv's client API is thread-safe (`client.h`, "Thread safety"),
/// except `mpv_wait_event`, which only our event thread calls.
pub(crate) struct Handle(NonNull<ffi::MpvHandle>);

// SAFETY: `client.h` documents all functions as thread-safe for one handle, apart from
// `mpv_wait_event` (only called by the single event thread).
unsafe impl Send for Handle {}
// SAFETY: as above: concurrent calls on one handle are allowed.
unsafe impl Sync for Handle {}

impl Handle {
    pub(crate) fn raw(&self) -> *mut ffi::MpvHandle {
        self.0.as_ptr()
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: last owner (Arc dropped to zero): the event thread was joined and all
        // render contexts were freed, so nothing else uses the handle.
        unsafe { ffi::mpv_terminate_destroy(self.raw()) };
    }
}

/// How mpv shows the picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VideoOutput {
    /// Through the render API (backends A and C): `vo=libmpv`.
    RenderApi,
    /// Into a native child window (backend B), given as a window id.
    Window {
        /// X11 window id or Win32 HWND as an integer.
        wid: i64,
    },
    /// No video output and no audio output (tests, benchmarks).
    Null,
}

/// Everything fixed when the player is created.
#[derive(Debug, Clone)]
pub struct PlayerOptions {
    /// Where the picture goes.
    pub output: VideoOutput,
    /// Hardware decoding (`hwdec=auto-safe`) or CPU only.
    pub hardware_decoding: bool,
    /// Lite tier: mpv's `fast` profile, bilinear scaling, frame dropping.
    pub lite: bool,
    /// Initial volume, 0–100.
    pub volume: f64,
    /// Backend C (mpv's software renderer): a cheap swscale, and rotation done by
    /// [`crate::SoftwareOutput`] instead of mpv, because libmpv 0.37's software renderer
    /// aborts the process on videos rotated by 90° or 270° (QA VID-ROTATE-ABORT).
    pub software_scaler: bool,
}

/// Why a file stopped playing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EndReason {
    /// Played to the end (with `keep-open` the last frame stays visible).
    Eof,
    /// Stopped or replaced by another file.
    Stopped,
    /// The player is shutting down.
    Quit,
    /// The file could not be played.
    Error(String),
}

/// A property value that changed. `None` means "not available right now".
#[derive(Debug, Clone, PartialEq)]
pub enum Property {
    /// Playback position in seconds.
    TimePos(Option<f64>),
    /// Length in seconds.
    Duration(Option<f64>),
    /// Paused.
    Pause(bool),
    /// Volume, 0–100.
    Volume(f64),
    /// Muted.
    Mute(bool),
    /// Playback speed (1.0 = normal).
    Speed(f64),
    /// Position up to which the file is buffered, in seconds.
    CacheTime(Option<f64>),
    /// Reached the end (the last frame is shown, `keep-open`).
    EofReached(bool),
    /// Number of tracks (video + audio + subtitles); re-read [`Player::tracks`].
    TrackCount(i64),
    /// Loop the current file.
    Loop(bool),
    /// Frames dropped by the video output.
    FrameDrops(i64),
    /// Frames dropped by the decoder (it can't keep up).
    DecoderDrops(i64),
    /// Hardware decoder in use (`None` = CPU decoding).
    HwDec(Option<String>),
    /// Displayed video width in pixels (after rotation).
    Width(Option<i64>),
    /// Displayed video height in pixels (after rotation).
    Height(Option<i64>),
    /// Selected audio track id.
    Audio(Option<String>),
    /// Selected subtitle track id.
    Subtitle(Option<String>),
}

/// The file an [`Event`] belongs to: which player, and which `loadfile` of it.
///
/// Events reach the UI thread later than mpv sends them, so after a quick switch to the
/// next file (or to another player after a backend fallback) events of the previous one
/// still arrive. Compare with the id [`Player::load`] returned and drop the others
/// (QA VID-STALE).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FileId {
    player: u64,
    entry: i64,
}

/// Something happened in the player. Delivered on the event thread.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// A file starts loading.
    StartFile,
    /// The file is open and its tracks are known.
    FileLoaded,
    /// The first frame after loading or seeking is ready.
    PlaybackRestart,
    /// Video size or format changed.
    VideoReconfig,
    /// A file stopped.
    EndFile(EndReason),
    /// A watched property changed.
    Property(Property),
    /// libmpv shut down.
    Shutdown,
}

/// Kind of a media track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackKind {
    /// Video track.
    Video,
    /// Audio track.
    Audio,
    /// Subtitle track.
    Subtitle,
}

/// One entry of mpv's `track-list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    /// Kind.
    pub kind: TrackKind,
    /// mpv's track id (per kind).
    pub id: i64,
    /// Title from the file, if any.
    pub title: Option<String>,
    /// Language code, if any.
    pub lang: Option<String>,
    /// Currently selected.
    pub selected: bool,
    /// Loaded from a separate file (`.srt` next to the video).
    pub external: bool,
}

impl Track {
    /// Human-readable label for a menu.
    #[must_use]
    pub fn label(&self) -> String {
        match (&self.title, &self.lang) {
            (Some(t), Some(l)) => format!("{t} ({l})"),
            (Some(t), None) => t.clone(),
            (None, Some(l)) => l.clone(),
            (None, None) => format!("Track {}", self.id),
        }
    }
}

const OBSERVED: &[(&str, c_int)] = &[
    ("time-pos", ffi::FORMAT_DOUBLE),
    ("duration", ffi::FORMAT_DOUBLE),
    ("pause", ffi::FORMAT_FLAG),
    ("volume", ffi::FORMAT_DOUBLE),
    ("mute", ffi::FORMAT_FLAG),
    ("speed", ffi::FORMAT_DOUBLE),
    ("demuxer-cache-time", ffi::FORMAT_DOUBLE),
    ("eof-reached", ffi::FORMAT_FLAG),
    ("track-list/count", ffi::FORMAT_INT64),
    ("loop-file", ffi::FORMAT_STRING),
    ("frame-drop-count", ffi::FORMAT_INT64),
    ("decoder-frame-drop-count", ffi::FORMAT_INT64),
    ("hwdec-current", ffi::FORMAT_STRING),
    ("dwidth", ffi::FORMAT_INT64),
    ("dheight", ffi::FORMAT_INT64),
    ("aid", ffi::FORMAT_STRING),
    ("sid", ffi::FORMAT_STRING),
    // Only used inside this crate (backend C rotates the picture itself).
    (ROTATION, ffi::FORMAT_INT64),
];

/// The rotation the file asks for (clockwise degrees), independent of `video-rotate`.
const ROTATION: &str = "current-tracks/video/demux-rotation";

/// Gives every player its own number for [`FileId`].
static NEXT_PLAYER: AtomicU64 = AtomicU64::new(1);

const OPTIONAL_SCRIPT_SWITCHES: &[&str] = &[
    "load-osd-console",
    "load-console",
    "load-select",
    "load-positioning",
    "load-commands",
    "load-context-menu",
];

/// One libmpv instance plus the thread that turns its events into [`Event`]s.
pub struct Player {
    handle: Arc<Handle>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    serial: u64,
    /// Backend C: the clockwise rotation [`crate::SoftwareOutput`] applies (0 otherwise).
    rotation: Arc<AtomicU32>,
}

impl std::fmt::Debug for Player {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Player").finish_non_exhaustive()
    }
}

fn error_text(code: c_int) -> String {
    // SAFETY: mpv_error_string returns a static string for every code, never NULL.
    unsafe { CStr::from_ptr(ffi::mpv_error_string(code)) }
        .to_string_lossy()
        .into_owned()
}

/// Copies a C string owned by libmpv into a Rust `String`.
///
/// # Safety
/// `ptr` must be NULL or a valid NUL-terminated string that lives for this call.
unsafe fn owned(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: non-null and valid per the caller's contract.
    Some(
        unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned(),
    )
}

impl Player {
    /// Creates and initializes libmpv with Kinora's hardening options, then starts the
    /// event thread that calls `on_event` with each event and the file it belongs to.
    ///
    /// # Errors
    /// When libmpv can't be created, is too old, or rejects an option.
    pub fn new(
        options: &PlayerOptions,
        on_event: impl Fn(FileId, Event) + Send + 'static,
    ) -> Result<Self, VideoError> {
        // SAFETY: no preconditions.
        let api = unsafe { ffi::mpv_client_api_version() };
        let major = api >> 16;
        if major != 2 {
            return Err(VideoError::TooOld {
                found: format!("{major}.{}", api & 0xffff),
                need: "2.x".into(),
            });
        }
        // SAFETY: no preconditions; returns NULL on failure.
        let raw = NonNull::new(unsafe { ffi::mpv_create() }).ok_or(VideoError::Unavailable)?;
        let handle = Arc::new(Handle(raw));
        for (name, value) in startup_options(options) {
            set_option(&handle, name, &value)?;
        }
        // Built-in scripts whose option names differ between mpv versions (0.37 has
        // `load-osd-console`, newer builds `load-console`, `load-select`, …): turn off
        // whichever exist.
        for name in OPTIONAL_SCRIPT_SWITCHES {
            if let Err(err) = set_option(&handle, name, "no") {
                tracing::debug!(%err, "optional mpv option skipped");
            }
        }
        // SAFETY: valid handle, called once before any other use.
        let code = unsafe { ffi::mpv_initialize(handle.raw()) };
        if code < 0 {
            return Err(VideoError::Init(error_text(code)));
        }
        let level = c"warn";
        // SAFETY: valid handle and a static C string.
        unsafe { ffi::mpv_request_log_messages(handle.raw(), level.as_ptr()) };
        observe_all(&handle, false);

        let stop = Arc::new(AtomicBool::new(false));
        let serial = NEXT_PLAYER.fetch_add(1, Ordering::Relaxed);
        let rotation = Arc::new(AtomicU32::new(0));
        let thread = {
            let handle = Arc::clone(&handle);
            let stop = Arc::clone(&stop);
            let state = EventState {
                serial,
                software: options.software_scaler,
                rotation: Arc::clone(&rotation),
                entry: 0,
                fresh: true,
                size: (None, None),
                degrees: 0,
            };
            std::thread::Builder::new()
                .name("mpv-events".into())
                .spawn(move || event_loop(&handle, &stop, state, &on_event))
                .map_err(|e| VideoError::Init(e.to_string()))?
        };
        Ok(Self {
            handle,
            stop,
            thread: Some(thread),
            serial,
            rotation,
        })
    }

    pub(crate) fn handle(&self) -> Arc<Handle> {
        Arc::clone(&self.handle)
    }

    /// Backend C: the clockwise rotation of the current video, kept up to date by the
    /// event thread.
    pub(crate) fn rotation(&self) -> Arc<AtomicU32> {
        Arc::clone(&self.rotation)
    }

    /// Runs an mpv command such as `["seek", "10", "relative"]`.
    ///
    /// # Errors
    /// When mpv rejects the command.
    pub fn command(&self, args: &[&str]) -> Result<(), VideoError> {
        let owned: Vec<CString> = args
            .iter()
            .map(|a| CString::new(*a))
            .collect::<Result<_, _>>()?;
        self.command_c(&owned)
    }

    fn command_c(&self, args: &[CString]) -> Result<(), VideoError> {
        let mut pointers: Vec<*const c_char> = args.iter().map(|a| a.as_ptr()).collect();
        pointers.push(std::ptr::null());
        // SAFETY: NULL-terminated array of valid C strings that outlive the call.
        let code = unsafe { ffi::mpv_command(self.handle.raw(), pointers.as_mut_ptr()) };
        if code < 0 {
            return Err(VideoError::Command {
                command: args
                    .first()
                    .map(|a| a.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                message: error_text(code),
            });
        }
        Ok(())
    }

    /// Opens a local file (replacing the current one), paused or playing. Returns the id
    /// its events carry.
    ///
    /// `pause` is set before the file is loaded (a paused file never makes a sound) and
    /// again after: with `keep-open`, a file that has just ended pauses itself once more
    /// while it is being replaced, so a playing load sometimes started paused (QA
    /// VID-AUTOPLAY, 1 run in 3).
    ///
    /// # Errors
    /// When the path can't be given to mpv (on Windows: not Unicode) or mpv rejects it.
    pub fn load(&self, path: &Path, paused: bool) -> Result<FileId, VideoError> {
        let pause = if paused { "yes" } else { "no" };
        self.set("pause", pause)?;
        self.command_c(&[
            c"loadfile".to_owned(),
            path_arg(path)?,
            c"replace".to_owned(),
        ])?;
        // `replace` leaves exactly this file in the playlist.
        let entry = self
            .get_i64("playlist/0/id")
            .ok_or_else(|| VideoError::Property {
                name: "playlist/0/id".into(),
                message: "missing after loadfile".into(),
            })?;
        self.set("pause", pause)?;
        Ok(FileId {
            player: self.serial,
            entry,
        })
    }

    /// Saves the current video frame (without subtitles) to `path` as PNG.
    ///
    /// # Errors
    /// When the path can't be given to mpv or mpv can't write the file.
    pub fn screenshot_to(&self, path: &Path) -> Result<(), VideoError> {
        self.command_c(&[
            c"screenshot-to-file".to_owned(),
            path_arg(path)?,
            c"video".to_owned(),
        ])
    }

    /// Stops playback and unloads the file.
    ///
    /// # Errors
    /// When mpv rejects the command.
    pub fn stop(&self) -> Result<(), VideoError> {
        self.command(&["stop"])
    }

    /// Sets a property from its string form, e.g. `("pause", "yes")`.
    ///
    /// # Errors
    /// When mpv rejects the value.
    pub fn set(&self, name: &str, value: &str) -> Result<(), VideoError> {
        let c_name = CString::new(name)?;
        let c_value = CString::new(value)?;
        // SAFETY: valid handle and C strings.
        let code = unsafe {
            ffi::mpv_set_property_string(self.handle.raw(), c_name.as_ptr(), c_value.as_ptr())
        };
        if code < 0 {
            return Err(VideoError::Property {
                name: name.into(),
                message: error_text(code),
            });
        }
        Ok(())
    }

    /// Reads a property as a string (`None` when unavailable).
    #[must_use]
    pub fn get_string(&self, name: &str) -> Option<String> {
        let c_name = CString::new(name).ok()?;
        // SAFETY: valid handle and name; the result is NULL or an mpv-allocated string.
        let ptr = unsafe { ffi::mpv_get_property_string(self.handle.raw(), c_name.as_ptr()) };
        // SAFETY: NULL or a valid string from mpv.
        let text = unsafe { owned(ptr) };
        if !ptr.is_null() {
            // SAFETY: allocated by mpv, freed exactly once.
            unsafe { ffi::mpv_free(ptr.cast::<c_void>()) };
        }
        text
    }

    /// Reads a numeric property (`None` when unavailable).
    #[must_use]
    pub fn get_f64(&self, name: &str) -> Option<f64> {
        let c_name = CString::new(name).ok()?;
        let mut value = 0.0_f64;
        // SAFETY: valid handle; `value` is a valid f64 slot for FORMAT_DOUBLE.
        let code = unsafe {
            ffi::mpv_get_property(
                self.handle.raw(),
                c_name.as_ptr(),
                ffi::FORMAT_DOUBLE,
                std::ptr::from_mut(&mut value).cast::<c_void>(),
            )
        };
        (code >= 0).then_some(value)
    }

    /// Reads an integer property (`None` when unavailable).
    #[must_use]
    pub fn get_i64(&self, name: &str) -> Option<i64> {
        let c_name = CString::new(name).ok()?;
        let mut value = 0_i64;
        // SAFETY: valid handle; `value` is a valid i64 slot for FORMAT_INT64.
        let code = unsafe {
            ffi::mpv_get_property(
                self.handle.raw(),
                c_name.as_ptr(),
                ffi::FORMAT_INT64,
                std::ptr::from_mut(&mut value).cast::<c_void>(),
            )
        };
        (code >= 0).then_some(value)
    }

    /// The file's tracks (video, audio, subtitles).
    #[must_use]
    pub fn tracks(&self) -> Vec<Track> {
        let count = self.get_i64("track-list/count").unwrap_or(0).clamp(0, 256);
        (0..count)
            .filter_map(|i| {
                let get = |field: &str| self.get_string(&format!("track-list/{i}/{field}"));
                let kind = match get("type")?.as_str() {
                    "video" => TrackKind::Video,
                    "audio" => TrackKind::Audio,
                    "sub" => TrackKind::Subtitle,
                    _ => return None,
                };
                Some(Track {
                    kind,
                    id: get("id")?.parse().ok()?,
                    title: get("title").filter(|t| !t.is_empty()),
                    lang: get("lang").filter(|t| !t.is_empty()),
                    selected: get("selected").as_deref() == Some("yes"),
                    external: get("external").as_deref() == Some("yes"),
                })
            })
            .collect()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // SAFETY: valid handle; makes the blocked mpv_wait_event return.
        unsafe { ffi::mpv_wakeup(self.handle.raw()) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A path as mpv's command argument: absolute (a relative name like `http:x.mp4` must not
/// look like a URL). Unix file names are bytes and need not be UTF-8 (QA VID-NONUTF8: such
/// a video could not be played); mpv takes them as they are. Windows names must be Unicode.
fn path_arg(path: &Path) -> Result<CString, VideoError> {
    let path = std::path::absolute(path).map_err(|e| VideoError::Path(e.to_string()))?;
    #[cfg(unix)]
    let bytes = {
        use std::os::unix::ffi::OsStrExt as _;
        path.as_os_str().as_bytes().to_vec()
    };
    #[cfg(not(unix))]
    let bytes = path
        .to_str()
        .ok_or_else(|| VideoError::Path(format!("{} is not Unicode", path.display())))?
        .as_bytes()
        .to_vec();
    Ok(CString::new(bytes)?)
}

/// Registers every property in [`OBSERVED`] (again, with `again`). Observing a property
/// anew makes mpv send its current value, which each file needs once it plays: mpv only
/// reports changes, so a value equal to the previous file's (same size, both at the end)
/// was never sent for the new file (QA VID-PROPS).
fn observe_all(handle: &Handle, again: bool) {
    for (id, (name, format)) in (1_u64..).zip(OBSERVED) {
        let Ok(name) = CString::new(*name) else {
            continue;
        };
        if again {
            // SAFETY: valid handle; removes the observer registered with this id.
            unsafe { ffi::mpv_unobserve_property(handle.raw(), id) };
        }
        // SAFETY: valid handle; mpv copies the name.
        unsafe { ffi::mpv_observe_property(handle.raw(), id, name.as_ptr(), *format) };
    }
}

fn set_option(handle: &Handle, name: &str, value: &str) -> Result<(), VideoError> {
    let c_name = CString::new(name)?;
    let c_value = CString::new(value)?;
    // SAFETY: valid handle before mpv_initialize; mpv copies both strings.
    let code =
        unsafe { ffi::mpv_set_option_string(handle.raw(), c_name.as_ptr(), c_value.as_ptr()) };
    if code < 0 {
        return Err(VideoError::Option {
            name: name.into(),
            message: error_text(code),
        });
    }
    Ok(())
}

/// The options set before `mpv_initialize`: hardening (brief §11) first, then output,
/// decoding and Lite settings (§7.6).
fn startup_options(options: &PlayerOptions) -> Vec<(&'static str, String)> {
    let mut list: Vec<(&'static str, String)> = [
        // Hardening: no user config, scripts, OSC, youtube-dl or default key bindings.
        ("config", "no"),
        ("load-scripts", "no"),
        ("ytdl", "no"),
        ("osc", "no"),
        ("load-stats-overlay", "no"),
        ("load-auto-profiles", "no"),
        ("input-default-bindings", "no"),
        ("input-vo-keyboard", "no"),
        ("input-cursor", "no"),
        ("terminal", "no"),
        ("osd-level", "0"),
        ("load-unsafe-playlists", "no"),
        // Never follow references inside a file: a local file that is really a playlist,
        // an EDL, an HLS/DASH manifest or an ffconcat list (whatever its extension) made
        // mpv fetch the URLs in it, a network call from opening a "video" (brief §3; QA
        // VID-NET). Kinora only plays the file it was given.
        ("access-references", "no"),
        // Behaviour: stay alive between files, keep the last frame at the end.
        ("idle", "yes"),
        ("keep-open", "yes"),
        ("force-window", "no"),
        ("cursor-autohide", "no"),
        ("audio-display", "no"),
        ("sub-auto", "exact"),
        ("volume-max", "100"),
        ("screenshot-format", "png"),
    ]
    .into_iter()
    .map(|(k, v)| (k, v.to_owned()))
    .collect();
    list.push(("volume", format!("{}", options.volume.clamp(0.0, 100.0))));
    list.push((
        "hwdec",
        if options.hardware_decoding {
            "auto-safe"
        } else {
            "no"
        }
        .into(),
    ));
    match &options.output {
        VideoOutput::RenderApi => list.push(("vo", "libmpv".into())),
        VideoOutput::Window { wid } => {
            list.push(("wid", wid.to_string()));
            // Keep the video output alive between files (overrides "no" above): creating
            // and destroying mpv's X11 output for every video crashed Xlib after a few
            // rounds in testing ("XIO fatal IO error 88").
            list.push(("force-window", "yes".into()));
            if cfg!(windows) && !options.lite {
                list.push(("vo", "gpu-next".into()));
                list.push(("gpu-api", "d3d11".into()));
            } else {
                list.push(("vo", "gpu,x11,null".into()));
            }
        }
        VideoOutput::Null => {
            list.push(("vo", "null".into()));
            list.push(("ao", "null".into()));
        }
    }
    if options.lite {
        // §7.6 "video on weak CPUs" (Phase 1: vo=gpu + profile=fast on no-GPU PCs).
        list.extend(
            [
                ("profile", "fast"),
                ("framedrop", "vo"),
                ("scale", "bilinear"),
                ("dscale", "bilinear"),
                ("vd-lavc-threads", "0"),
                ("demuxer-max-bytes", "32MiB"),
            ]
            .map(|(k, v)| (k, v.to_owned())),
        );
    }
    if options.software_scaler {
        list.push(("sws-fast", "yes".into()));
        list.push(("sws-scaler", "fast-bilinear".into()));
        // libmpv 0.37's software renderer fails an assertion (`mp_image_crop`) and aborts
        // the whole process on a video rotated by 90° or 270° (QA VID-ROTATE-ABORT);
        // `SoftwareOutput` rotates while it copies the frame instead.
        list.push(("video-rotate", "no".into()));
    }
    list
}

/// What the event thread keeps between events.
struct EventState {
    serial: u64,
    software: bool,
    rotation: Arc<AtomicU32>,
    /// Playlist entry of the file that started last.
    entry: i64,
    /// The properties were observed anew since that file's first playback restart.
    fresh: bool,
    /// Backend C: mpv's (unrotated) size and the file's rotation.
    size: (Option<i64>, Option<i64>),
    degrees: u32,
}

impl EventState {
    fn id(&self, entry: i64) -> FileId {
        FileId {
            player: self.serial,
            entry,
        }
    }

    /// mpv's width (`horizontal`) or height changed. Reported only once the file has
    /// restarted (before, it can still be the previous file's size), and for backend C as
    /// the displayed dimension after rotation. Only that one: the other may be older.
    fn size_changed(&mut self, horizontal: bool, value: Option<i64>, emit: &dyn Fn(FileId, Event)) {
        if horizontal {
            self.size.0 = value;
        } else {
            self.size.1 = value;
        }
        if !self.fresh {
            return;
        }
        let turned = self.software && self.degrees % 180 == 90;
        let shown_horizontal = horizontal != turned;
        let property = if shown_horizontal {
            Property::Width(value)
        } else {
            Property::Height(value)
        };
        emit(self.id(self.entry), Event::Property(property));
    }

    /// Backend C: mpv doesn't rotate, so report the size the picture is shown at.
    fn displayed_size(&self, on_event: &dyn Fn(FileId, Event)) {
        let (width, height) = displayed(self.size, self.degrees);
        let id = self.id(self.entry);
        on_event(id, Event::Property(Property::Width(width)));
        on_event(id, Event::Property(Property::Height(height)));
    }
}

/// The displayed size of a picture of `size` rotated clockwise by `degrees`.
fn displayed(size: (Option<i64>, Option<i64>), degrees: u32) -> (Option<i64>, Option<i64>) {
    if degrees % 180 == 90 {
        (size.1, size.0)
    } else {
        size
    }
}

/// Normalises mpv's rotation to 0, 90, 180 or 270 (other angles: none).
fn quarter_turns(degrees: Option<i64>) -> u32 {
    match degrees.map(|d| d.rem_euclid(360)) {
        Some(90) => 90,
        Some(180) => 180,
        Some(270) => 270,
        _ => 0,
    }
}

fn event_loop(
    handle: &Handle,
    stop: &AtomicBool,
    mut state: EventState,
    on_event: &dyn Fn(FileId, Event),
) {
    loop {
        // SAFETY: only this thread waits on the handle; the returned event stays valid
        // until the next mpv_wait_event call, and we copy everything out before that.
        let event = unsafe { &*ffi::mpv_wait_event(handle.raw(), -1.0) };
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let converted = match event.event_id {
            ffi::EVENT_SHUTDOWN => {
                on_event(state.id(state.entry), Event::Shutdown);
                return;
            }
            ffi::EVENT_LOG_MESSAGE => {
                log_message(event);
                None
            }
            ffi::EVENT_START_FILE => {
                if let Some(entry) = start_entry(event) {
                    state.entry = entry;
                }
                state.fresh = false;
                Some(Event::StartFile)
            }
            ffi::EVENT_FILE_LOADED => Some(Event::FileLoaded),
            ffi::EVENT_PLAYBACK_RESTART => {
                // Not at START_FILE: then mpv still reports the previous file's size
                // (a 16×4096 strip's height on the next video showed its stutter hint).
                if !state.fresh {
                    state.fresh = true;
                    observe_all(handle, true);
                }
                Some(Event::PlaybackRestart)
            }
            ffi::EVENT_VIDEO_RECONFIG => Some(Event::VideoReconfig),
            ffi::EVENT_END_FILE => {
                // Tagged with the file that ended, which may not be the last one started.
                let (reason, entry) = end_reason(event);
                on_event(
                    state.id(entry.unwrap_or(state.entry)),
                    Event::EndFile(reason),
                );
                None
            }
            ffi::EVENT_PROPERTY_CHANGE => match property(event) {
                Some(Observed::Rotation(degrees)) => {
                    if state.software {
                        state.degrees = quarter_turns(degrees);
                        state.rotation.store(state.degrees, Ordering::SeqCst);
                        if state.fresh {
                            state.displayed_size(on_event);
                        }
                    }
                    None
                }
                Some(Observed::Plain(Property::Width(w))) => {
                    state.size_changed(true, w, on_event);
                    None
                }
                Some(Observed::Plain(Property::Height(h))) => {
                    state.size_changed(false, h, on_event);
                    None
                }
                Some(Observed::Plain(p)) => Some(Event::Property(p)),
                None => None,
            },
            _ => None,
        };
        if let Some(e) = converted {
            on_event(state.id(state.entry), e);
        }
    }
}

fn start_entry(event: &ffi::MpvEvent) -> Option<i64> {
    if event.data.is_null() {
        return None;
    }
    // SAFETY: for EVENT_START_FILE, data points to an mpv_event_start_file.
    Some(unsafe { &*event.data.cast::<ffi::MpvEventStartFile>() }.playlist_entry_id)
}

fn log_message(event: &ffi::MpvEvent) {
    if event.data.is_null() {
        return;
    }
    // SAFETY: for EVENT_LOG_MESSAGE, data points to an mpv_event_log_message.
    let message = unsafe { &*event.data.cast::<ffi::MpvEventLogMessage>() };
    // SAFETY: the strings are valid until the next mpv_wait_event.
    let (prefix, text) = unsafe { (owned(message.prefix), owned(message.text)) };
    tracing::warn!(target: "mpv", prefix = prefix.unwrap_or_default(), "{}", text.unwrap_or_default().trim_end());
}

/// Why the file ended, and its playlist entry.
fn end_reason(event: &ffi::MpvEvent) -> (EndReason, Option<i64>) {
    if event.data.is_null() {
        return (EndReason::Stopped, None);
    }
    // SAFETY: for EVENT_END_FILE, data points to an mpv_event_end_file.
    let end = unsafe { &*event.data.cast::<ffi::MpvEventEndFile>() };
    let reason = match end.reason {
        ffi::END_FILE_REASON_EOF => EndReason::Eof,
        ffi::END_FILE_REASON_QUIT => EndReason::Quit,
        ffi::END_FILE_REASON_ERROR => EndReason::Error(error_text(end.error)),
        _ => EndReason::Stopped, // END_FILE_REASON_STOP, REDIRECT, future reasons
    };
    (reason, Some(end.playlist_entry_id))
}

/// A watched property: one for the app, or one this crate uses itself.
enum Observed {
    Plain(Property),
    Rotation(Option<i64>),
}

fn property(event: &ffi::MpvEvent) -> Option<Observed> {
    if event.data.is_null() {
        return None;
    }
    // SAFETY: for EVENT_PROPERTY_CHANGE, data points to an mpv_event_property.
    let prop = unsafe { &*event.data.cast::<ffi::MpvEventProperty>() };
    let present = prop.format != ffi::FORMAT_NONE && !prop.data.is_null();
    // SAFETY (all reads below): `data` points to a value of the type `format` names,
    // valid until the next mpv_wait_event.
    let double = || present.then(|| unsafe { *prop.data.cast::<f64>() });
    let int = || present.then(|| unsafe { *prop.data.cast::<i64>() });
    let flag = || present && unsafe { *prop.data.cast::<c_int>() } != 0;
    let string = || {
        present
            .then(|| unsafe { owned(*prop.data.cast::<*const c_char>()) })
            .flatten()
    };
    // `reply_userdata` is the 1-based index into OBSERVED.
    let index = usize::try_from(event.reply_userdata.checked_sub(1)?).ok()?;
    let (name, _) = OBSERVED.get(index)?;
    if *name == ROTATION {
        return Some(Observed::Rotation(int()));
    }
    Some(Observed::Plain(match *name {
        "time-pos" => Property::TimePos(double()),
        "duration" => Property::Duration(double()),
        "pause" => Property::Pause(flag()),
        "volume" => Property::Volume(double().unwrap_or(100.0)),
        "mute" => Property::Mute(flag()),
        "speed" => Property::Speed(double().unwrap_or(1.0)),
        "demuxer-cache-time" => Property::CacheTime(double()),
        "eof-reached" => Property::EofReached(flag()),
        "track-list/count" => Property::TrackCount(int().unwrap_or(0)),
        "loop-file" => Property::Loop(string().is_some_and(|s| s != "no")),
        "frame-drop-count" => Property::FrameDrops(int().unwrap_or(0)),
        "decoder-frame-drop-count" => Property::DecoderDrops(int().unwrap_or(0)),
        "hwdec-current" => Property::HwDec(string().filter(|s| s != "no" && !s.is_empty())),
        "dwidth" => Property::Width(int()),
        "dheight" => Property::Height(int()),
        "aid" => Property::Audio(string().filter(|s| s != "no")),
        "sid" => Property::Subtitle(string().filter(|s| s != "no")),
        _ => return None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_is_normalised_to_quarter_turns() {
        assert_eq!(quarter_turns(None), 0);
        assert_eq!(quarter_turns(Some(90)), 90);
        assert_eq!(quarter_turns(Some(-90)), 270);
        assert_eq!(quarter_turns(Some(450)), 90);
        assert_eq!(quarter_turns(Some(45)), 0);
    }

    #[test]
    fn quarter_turns_swap_the_displayed_size() {
        let size = (Some(640), Some(360));
        assert_eq!(displayed(size, 0), size);
        assert_eq!(displayed(size, 180), size);
        assert_eq!(displayed(size, 90), (Some(360), Some(640)));
        assert_eq!(displayed(size, 270), (Some(360), Some(640)));
        assert_eq!(displayed((None, Some(3)), 90), (Some(3), None));
    }

    #[test]
    fn software_players_leave_rotation_to_kinora() {
        let options = |software| PlayerOptions {
            output: VideoOutput::RenderApi,
            hardware_decoding: false,
            lite: false,
            volume: 100.0,
            software_scaler: software,
        };
        let rotate = |software| {
            startup_options(&options(software))
                .into_iter()
                .any(|(k, v)| k == "video-rotate" && v == "no")
        };
        assert!(rotate(true));
        assert!(!rotate(false));
    }
}
