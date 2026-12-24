//! Typed errors of the editing library.

use std::path::PathBuf;

use kinora_decode::DecodeError;

/// What can go wrong while editing or saving.
#[derive(Debug, thiserror::Error)]
pub enum EditError {
    /// Reading or writing a file failed. The original is never modified when this happens.
    #[error("{action} {path}: {source}")]
    Io {
        /// What we were doing ("reading", "writing"…).
        action: &'static str,
        /// The file involved.
        path: PathBuf,
        /// The OS error.
        source: std::io::Error,
    },
    /// The source image couldn't be decoded.
    #[error("cannot decode the image: {0}")]
    Decode(#[from] DecodeError),
    /// The encoder failed.
    #[error("cannot encode the image: {0}")]
    Encode(String),
    /// The result would be larger than the memory budget.
    #[error("the edited image ({width}×{height}) is too large")]
    TooLarge {
        /// Output width.
        width: u32,
        /// Output height.
        height: u32,
    },
    /// The user pressed Cancel.
    #[error("cancelled")]
    Cancelled,
    /// The file can't be saved in place in its own format (HEIC, AVIF, …): save a copy.
    #[error("{0} files can't be saved in place; save a copy instead")]
    CannotOverwrite(&'static str),
}

impl EditError {
    pub(crate) fn io(action: &'static str, path: &std::path::Path, source: std::io::Error) -> Self {
        Self::Io {
            action,
            path: path.to_path_buf(),
            source,
        }
    }
}
