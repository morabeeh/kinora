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
use std::sync::atomic::{AtomicBool, Ordering};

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
    /// The software render path (backend C) also wants a cheap swscale.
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
    /// Displayed video width in pixels.
    Width(Option<i64>),
    /// Displayed video height in pixels.
    Height(Option<i64>),
    /// Selected audio track id.
    Audio(Option<String>),
    /// Selected subtitle track id.
    Subtitle(Option<String>),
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
];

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

/// The file name of libmpv on Windows (what the import library `mpv.lib` names).
#[cfg(windows)]
const LIBMPV_DLL: &str = "libmpv-2.dll";

/// Windows: `kinora.exe` delay-loads libmpv (`/DELAYLOAD:libmpv-2.dll` in
/// `kinora_app/build.rs`), so it starts even where libmpv or one of its own imports
/// (`vulkan-1.dll` on PCs without a Vulkan driver) is missing. A failed delay-load would
/// raise a structured exception at the first mpv call and kill the app, so the library is
/// loaded here first, once, and a failure becomes [`VideoError::LibraryMissing`].
/// `LoadLibraryExW` with no flags searches the same places as the delay-load helper.
#[cfg(windows)]
fn ensure_library() -> Result<(), VideoError> {
    use std::sync::OnceLock;
    use windows_sys::Win32::System::LibraryLoader::LoadLibraryExW;
    static PROBE: OnceLock<Result<(), String>> = OnceLock::new();
    PROBE
        .get_or_init(|| {
            let name: Vec<u16> = LIBMPV_DLL
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            // SAFETY: `name` is a NUL-terminated UTF-16 string that outlives the call; no
            // file handle is passed and the flags are 0 (the standard search order). The
            // module stays loaded for the life of the process, as the delay-load helper
            // would keep it.
            let module = unsafe { LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), 0) };
            if module.is_null() {
                let err = std::io::Error::last_os_error();
                tracing::warn!(%err, dll = LIBMPV_DLL, "libmpv can't be loaded; video is off");
                Err(format!("{LIBMPV_DLL}: {err}"))
            } else {
                Ok(())
            }
        })
        .clone()
        .map_err(VideoError::LibraryMissing)
}

impl Player {
    /// Creates and initializes libmpv with Kinora's hardening options, then starts the
    /// event thread that calls `on_event`.
    ///
    /// # Errors
    /// When libmpv can't be created, is too old, or rejects an option.
    pub fn new(
        options: &PlayerOptions,
        on_event: impl Fn(Event) + Send + 'static,
    ) -> Result<Self, VideoError> {
        // Elsewhere libmpv is linked normally (if it's missing, Kinora doesn't start).
        #[cfg(windows)]
        ensure_library()?;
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
        for (id, (name, format)) in (1_u64..).zip(OBSERVED) {
            let name = CString::new(*name)?;
            // SAFETY: valid handle; mpv copies the name.
            unsafe { ffi::mpv_observe_property(handle.raw(), id, name.as_ptr(), *format) };
        }

        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let handle = Arc::clone(&handle);
            let stop = Arc::clone(&stop);
            std::thread::Builder::new()
                .name("mpv-events".into())
                .spawn(move || event_loop(&handle, &stop, &on_event))
                .map_err(|e| VideoError::Init(e.to_string()))?
        };
        Ok(Self {
            handle,
            stop,
            thread: Some(thread),
        })
    }

    pub(crate) fn handle(&self) -> Arc<Handle> {
        Arc::clone(&self.handle)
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
        let mut pointers: Vec<*const c_char> = owned.iter().map(|a| a.as_ptr()).collect();
        pointers.push(std::ptr::null());
        // SAFETY: NULL-terminated array of valid C strings that outlive the call.
        let code = unsafe { ffi::mpv_command(self.handle.raw(), pointers.as_mut_ptr()) };
        if code < 0 {
            return Err(VideoError::Command {
                command: args.first().copied().unwrap_or_default().to_owned(),
                message: error_text(code),
            });
        }
        Ok(())
    }

    /// Opens a local file (replacing the current one).
    ///
    /// # Errors
    /// When the path isn't valid UTF-8 or mpv rejects it.
    pub fn load(&self, path: &Path) -> Result<(), VideoError> {
        let path = std::path::absolute(path).map_err(|e| VideoError::Command {
            command: "loadfile".into(),
            message: e.to_string(),
        })?;
        let text = path.to_str().ok_or(VideoError::Nul)?;
        self.command(&["loadfile", text, "replace"])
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
    }
    list
}

fn event_loop(handle: &Handle, stop: &AtomicBool, on_event: &dyn Fn(Event)) {
    loop {
        // SAFETY: only this thread waits on the handle; the returned event stays valid
        // until the next mpv_wait_event call, and we copy everything out before that.
        let event = unsafe { &*ffi::mpv_wait_event(handle.raw(), -1.0) };
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let converted = match event.event_id {
            ffi::EVENT_SHUTDOWN => {
                on_event(Event::Shutdown);
                return;
            }
            ffi::EVENT_LOG_MESSAGE => {
                log_message(event);
                None
            }
            ffi::EVENT_START_FILE => Some(Event::StartFile),
            ffi::EVENT_FILE_LOADED => Some(Event::FileLoaded),
            ffi::EVENT_PLAYBACK_RESTART => Some(Event::PlaybackRestart),
            ffi::EVENT_VIDEO_RECONFIG => Some(Event::VideoReconfig),
            ffi::EVENT_END_FILE => Some(Event::EndFile(end_reason(event))),
            ffi::EVENT_PROPERTY_CHANGE => property(event).map(Event::Property),
            _ => None,
        };
        if let Some(e) = converted {
            on_event(e);
        }
    }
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

fn end_reason(event: &ffi::MpvEvent) -> EndReason {
    if event.data.is_null() {
        return EndReason::Stopped;
    }
    // SAFETY: for EVENT_END_FILE, data points to an mpv_event_end_file.
    let end = unsafe { &*event.data.cast::<ffi::MpvEventEndFile>() };
    match end.reason {
        ffi::END_FILE_REASON_EOF => EndReason::Eof,
        ffi::END_FILE_REASON_QUIT => EndReason::Quit,
        ffi::END_FILE_REASON_ERROR => EndReason::Error(error_text(end.error)),
        _ => EndReason::Stopped, // END_FILE_REASON_STOP, REDIRECT, future reasons
    }
}

fn property(event: &ffi::MpvEvent) -> Option<Property> {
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
    Some(match *name {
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
    })
}
