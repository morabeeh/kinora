//! Basic image editing for Kinora (brief §5.7, Phase 6): a non-destructive edit stack
//! with undo/redo, crop / rotate / straighten / flip, tone and colour adjustments as pure
//! CPU functions (with a screen-sized proxy for the live preview), JPEG/PNG/WebP
//! encoders, lossless JPEG rotation, and metadata-preserving **atomic** saves
//! (temp file → fsync → rename) that never damage the original.
//!
//! No UI and no threads of its own beyond scoped workers inside a render.

pub mod adjust;
mod cancel;
mod error;
pub mod geometry;
mod orient;
pub mod render;
mod stack;

pub use adjust::{Adjustment, Adjustments};
pub use cancel::CancelToken;
pub use error::EditError;
pub use geometry::{AspectPreset, CropRect, PixelRect};
pub use orient::Orient;
pub use render::{RenderOptions, output_size, proxy, render, render_with};
pub use stack::{EditStack, EditState, Op};
