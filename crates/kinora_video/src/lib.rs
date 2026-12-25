//! Video playback for Kinora — the **only** crate where libmpv FFI lives (ADR 0002).
//!
//! - [`Player`]: one libmpv instance, created lazily by the app and reused across files,
//!   with typed [`Event`]s from its own thread.
//! - Output backends: (A) OpenGL render API into a texture the UI shows, (B) a native
//!   child window (`wid`), (C) the software render API into a CPU buffer.
//!
//! `unsafe` is allowed per module (with a reason) only where C code is called; every
//! `unsafe` block carries a `// SAFETY:` comment. No raw pointer leaves this crate.

mod error;
mod ffi;
mod gl;
mod player;
mod process;
mod render;
mod window;

pub use error::VideoError;
pub use gl::{GlOutput, GlUpdate};
pub use player::{
    EndReason, Event, FileId, Player, PlayerOptions, Property, Track, TrackKind, VideoOutput,
};
pub use process::prepare_environment;
pub use render::{SOFTWARE_MAX, SoftwareOutput, VideoFrame, fit_within};
pub use window::{Area, ChildWindow, ParentWindow};
