//! Operating-system integration for Kinora: hardware detection, folder scanning,
//! single-instance messaging, OS directories, atomic file writes and the OpenGL renderer
//! probe.
//!
//! `unsafe` is allowed in this crate only (and in `kinora_video`); every block carries a
//! `// SAFETY:` comment.

pub mod alloc;
pub mod clipboard;
pub mod default_app;
pub mod desktop;
pub mod folder;
pub mod fs;
pub mod gl;
pub mod hardware;
pub mod open_with;
pub mod paths;
pub mod shell;
pub mod single_instance;
pub mod trash;
pub mod watch;
