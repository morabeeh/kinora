//! Pure logic for Kinora — no UI, no I/O side effects.
//!
//! Folder model and navigation, natural sorting, preloading plans, zoom/pan geometry,
//! hardware tier rules and the settings model. Everything here is heavily unit-tested.
//!
//! Dependency rule: this crate depends on **no other Kinora crate**.

pub mod file_actions;
pub mod folder;
pub mod geometry;
pub mod hardware;
pub mod media;
pub mod natural_sort;
pub mod preload;
pub mod settings;
pub mod settings_ui;
pub mod video;
