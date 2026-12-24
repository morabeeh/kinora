//! Basic image editing for Kinora (brief §5.7, Phase 6): a non-destructive edit stack
//! with undo/redo, crop / rotate / straighten / flip, tone and colour adjustments as pure
//! CPU functions (with a screen-sized proxy for the live preview), JPEG/PNG/WebP
//! encoders, lossless JPEG rotation, and metadata-preserving **atomic** saves
//! (temp file → fsync → rename) that never damage the original.
//!
//! No UI and no threads of its own beyond scoped workers inside a render: the app runs
//! [`save::export`] / [`save::save`] on its worker thread and passes a [`CancelToken`]
//! and a progress callback. See `README.md` in this crate for the API tour.

pub mod adjust;
mod cancel;
mod encode;
mod error;
#[doc(hidden)]
pub mod fuzz_api;
pub mod geometry;
mod jpeg;
mod metadata;
mod orient;
mod png_chunks;
pub mod render;
pub mod save;
#[cfg(test)]
mod save_tests;
mod stack;
mod tiff;

pub use adjust::{Adjustment, Adjustments};
pub use cancel::CancelToken;
pub use encode::{DEFAULT_JPEG_QUALITY, OutputFormat, encode};
pub use error::EditError;
pub use geometry::{AspectPreset, CropRect, PixelRect};
pub use metadata::Metadata;
pub use orient::Orient;
pub use render::{RenderOptions, output_size, proxy, render, render_with};
pub use save::{Export, SaveMethod, Source, copy_path, export, save, write_atomic};
pub use stack::{EditStack, EditState, Op};
