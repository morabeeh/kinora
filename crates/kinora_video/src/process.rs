//! Process-wide settings libmpv's dependencies read from the environment.
//!
//! **SDL signal handlers.** When no audio server answers (no PipeWire/PulseAudio, no sound
//! card: VMs, minimal installs, a crashed audio daemon), mpv falls back through its audio
//! outputs to `ao=sdl`. `SDL_InitSubSystem` then installs handlers for SIGINT and SIGTERM
//! that turn the signal into an SDL quit event nobody reads. A SIGTERM that lands in that
//! window (logout, `systemctl stop`, `kill`, `timeout`) is swallowed and Kinora keeps
//! running. Found by the QA matrix (docs/qa/REPORT.md, VID-SIGTERM): 1 run in 3 survived a
//! SIGTERM sent 0–3 s after opening a video with audio. `SDL_NO_SIGNAL_HANDLERS=1` is
//! SDL's documented switch to leave signal handling to the application.
#![allow(
    unsafe_code,
    reason = "std::env::set_var is unsafe in Rust 2024 (see SAFETY below)"
)]

/// The environment variable SDL reads (`SDL_HINT_NO_SIGNAL_HANDLERS`).
pub const SDL_NO_SIGNAL_HANDLERS: &str = "SDL_NO_SIGNAL_HANDLERS";

/// Prepares the process environment for libmpv. Call it first thing in `main`, before
/// any thread is started. A value the user set already is kept.
pub fn prepare_environment() {
    if should_set(std::env::var_os(SDL_NO_SIGNAL_HANDLERS).as_deref()) {
        // SAFETY: `set_var` is unsound only when another thread reads or writes the
        // environment at the same time. The caller runs this first in `main`, before
        // logging, the UI or any worker thread exists, so the process is single-threaded.
        unsafe { std::env::set_var(SDL_NO_SIGNAL_HANDLERS, "1") };
    }
}

/// Whether to set the switch, given its current value: only when the user hasn't.
fn should_set(current: Option<&std::ffi::OsStr>) -> bool {
    current.is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_the_sdl_switch_only_when_the_user_has_not() {
        // The real `set_var` is not called here: other tests in this binary run on
        // parallel threads and may read the environment (libmpv does).
        assert!(should_set(None));
        assert!(!should_set(Some(std::ffi::OsStr::new("0"))));
        assert!(!should_set(Some(std::ffi::OsStr::new("1"))));
    }
}
