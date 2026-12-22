//! Decode errors, with plain-language messages for the error card.

/// Why a file could not be shown.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    /// 0-byte file.
    #[error("the file is empty")]
    Empty,
    /// Not an image format we know.
    #[error("this file type is not supported")]
    Unsupported,
    /// Larger than the memory limit.
    #[error("the image is too large to open ({width} × {height} pixels)")]
    TooLarge {
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
    },
    /// Truncated or damaged data (technical detail inside).
    #[error("the file is damaged or incomplete ({0})")]
    Corrupt(String),
    /// A decoder panicked; caught.
    #[error("the decoder failed on this file")]
    Panicked,
    /// The system library is present but its decoder plugin is not installed.
    #[error("no decoder for {0} is installed on this system")]
    MissingCodec(&'static str),
    /// Support for this format was not compiled in.
    #[error("{0} support is not included in this build")]
    NotCompiled(&'static str),
}

impl DecodeError {
    /// One friendly sentence for non-technical users.
    #[must_use]
    pub fn user_message(&self) -> String {
        match self {
            Self::Empty => "This file is empty (0 bytes).".into(),
            Self::Unsupported => "Kinora can't open this type of file.".into(),
            Self::TooLarge { width, height } => format!(
                "This image is too large to open on this computer ({width} × {height} pixels)."
            ),
            Self::Corrupt(_) | Self::Panicked => {
                "This file seems to be damaged or incomplete.".into()
            }
            Self::MissingCodec(what) => format!(
                "A {what} decoder is not installed on this computer. On Linux, install the \"libheif-plugin-libde265\" package."
            ),
            Self::NotCompiled(what) => {
                format!("{what} images are not supported by this build of Kinora.")
            }
        }
    }

    pub(crate) fn corrupt(err: impl std::fmt::Display) -> Self {
        Self::Corrupt(err.to_string())
    }
}

impl From<image::ImageError> for DecodeError {
    fn from(err: image::ImageError) -> Self {
        match err {
            image::ImageError::Unsupported(_) => Self::Unsupported,
            image::ImageError::Limits(_) => Self::TooLarge {
                width: 0,
                height: 0,
            },
            other => Self::corrupt(other),
        }
    }
}
