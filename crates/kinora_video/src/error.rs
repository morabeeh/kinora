/// Everything that can go wrong in video playback.
#[derive(Debug, thiserror::Error)]
pub enum VideoError {
    /// libmpv (or a library it needs, such as `vulkan-1.dll`) can't be loaded on this PC
    /// (Windows, where libmpv is delay-loaded): video is unavailable, photos still work.
    #[error("the video library could not be loaded: {0}")]
    LibraryMissing(String),
    /// `mpv_create` failed (out of memory or a broken libmpv).
    #[error("libmpv could not be created")]
    Unavailable,
    /// libmpv is older than the client API we were built against.
    #[error("libmpv is too old (client API {found}, need {need})")]
    TooOld {
        /// Major.minor of the installed library.
        found: String,
        /// Major.minor we need.
        need: String,
    },
    /// `mpv_initialize` failed.
    #[error("libmpv could not start: {0}")]
    Init(String),
    /// An option was rejected before initialization.
    #[error("mpv option {name} was rejected: {message}")]
    Option {
        /// Option name.
        name: String,
        /// mpv's error text.
        message: String,
    },
    /// A command failed.
    #[error("mpv command {command} failed: {message}")]
    Command {
        /// First word of the command.
        command: String,
        /// mpv's error text.
        message: String,
    },
    /// Reading or writing a property failed.
    #[error("mpv property {name}: {message}")]
    Property {
        /// Property name.
        name: String,
        /// mpv's error text.
        message: String,
    },
    /// A string contained a NUL byte (cannot be passed to C).
    #[error("text contains a NUL byte")]
    Nul,
    /// The render API (backends A and C) failed.
    #[error("video rendering failed: {0}")]
    Render(String),
    /// The native child window (backend B) could not be created.
    #[error("video window: {0}")]
    Window(String),
    /// This backend does not exist on this platform or with this UI renderer.
    #[error("video backend not available: {0}")]
    BackendUnavailable(&'static str),
}

impl From<std::ffi::NulError> for VideoError {
    fn from(_: std::ffi::NulError) -> Self {
        Self::Nul
    }
}
