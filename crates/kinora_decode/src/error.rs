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
    #[error("the image is too large to open{}", pixel_size(*width, *height))]
    TooLarge {
        /// Width in pixels (0 when the decoder did not say).
        width: u32,
        /// Height in pixels (0 when the decoder did not say).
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
    /// The file could not be read at all (missing, no permission, a directory…).
    #[error("could not read the file ({0})")]
    Unreadable(ReadProblem),
    /// A valid file of a known format that uses a feature no decoder here supports
    /// (arithmetic-coded JPEG, animated AVIF, palette TIFF…). Not "damaged".
    #[error("this {format} file uses a feature that is not supported ({feature})")]
    UnsupportedFeature {
        /// Format name ("JPEG").
        format: &'static str,
        /// What is missing, in plain words ("arithmetic coding").
        feature: String,
    },
}

/// Why a file could not be read (from [`std::io::ErrorKind`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadProblem {
    /// The file does not exist (any more).
    NotFound,
    /// No permission to read it.
    PermissionDenied,
    /// It is a folder, not a file.
    IsDirectory,
    /// Anything else (disk error, network share gone…).
    Other,
}

impl std::fmt::Display for ReadProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotFound => "not found",
            Self::PermissionDenied => "permission denied",
            Self::IsDirectory => "it is a folder",
            Self::Other => "input/output error",
        })
    }
}

impl From<&std::io::Error> for DecodeError {
    fn from(err: &std::io::Error) -> Self {
        use std::io::ErrorKind as K;
        tracing::debug!(%err, "file read failed");
        Self::Unreadable(match err.kind() {
            K::NotFound => ReadProblem::NotFound,
            K::PermissionDenied => ReadProblem::PermissionDenied,
            K::IsADirectory => ReadProblem::IsDirectory,
            _ => ReadProblem::Other,
        })
    }
}

impl DecodeError {
    /// One friendly sentence for non-technical users.
    #[must_use]
    pub fn user_message(&self) -> String {
        match self {
            Self::Empty => "This file is empty (0 bytes).".into(),
            Self::Unsupported => "Kinora can't open this type of file.".into(),
            Self::TooLarge { width, height } => format!(
                "This image is too large to open on this computer{}.",
                pixel_size(*width, *height)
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
            Self::Unreadable(ReadProblem::NotFound) => {
                "Kinora couldn't open this file: it no longer exists.".into()
            }
            Self::Unreadable(ReadProblem::PermissionDenied) => {
                "You don't have permission to read this file.".into()
            }
            Self::Unreadable(ReadProblem::IsDirectory) => "This is a folder, not an image.".into(),
            Self::Unreadable(ReadProblem::Other) => {
                "Kinora couldn't read this file (the disk or network reported an error).".into()
            }
            Self::UnsupportedFeature { format, feature } => {
                format!("Kinora can't show this {format} file yet: it uses {feature}.")
            }
        }
    }

    pub(crate) fn corrupt(err: impl std::fmt::Display) -> Self {
        Self::Corrupt(err.to_string())
    }

    /// Maps an `image` crate error for a file already sniffed as `format`: an unsupported
    /// variant of a known format is "not supported yet", not "not an image".
    pub(crate) fn from_image(format: crate::Format, err: image::ImageError) -> Self {
        use image::error::UnsupportedErrorKind as Kind;
        match err {
            // The content already identified the format, so "unsupported" here always means
            // a variant of it (palette TIFF, uncompressed DDS…), never "not an image".
            image::ImageError::Unsupported(e) => {
                tracing::debug!(%e, "unsupported variant");
                Self::UnsupportedFeature {
                    format: format.name(),
                    feature: match e.kind() {
                        Kind::Color(color) => format!("the {color:?} colour layout"),
                        _ => "an unsupported variant of the format".into(),
                    },
                }
            }
            other => Self::from(other),
        }
    }
}

/// " (W × H pixels)", or nothing when the size is unknown (0).
fn pixel_size(width: u32, height: u32) -> String {
    if width == 0 || height == 0 {
        String::new()
    } else {
        format!(" ({width} × {height} pixels)")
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_errors_are_not_called_damaged() {
        let missing = std::fs::read("/definitely/not/here.jpg").unwrap_err();
        let err = DecodeError::from(&missing);
        assert_eq!(err, DecodeError::Unreadable(ReadProblem::NotFound));
        assert!(!err.user_message().contains("damaged"));
        let denied = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        assert!(
            DecodeError::from(&denied)
                .user_message()
                .contains("permission")
        );
        let dir = std::fs::read(env!("CARGO_MANIFEST_DIR")).unwrap_err();
        assert!(matches!(
            DecodeError::from(&dir),
            DecodeError::Unreadable(ReadProblem::IsDirectory | ReadProblem::Other)
        ));
        assert_eq!(
            DecodeError::TooLarge {
                width: 0,
                height: 0
            }
            .user_message(),
            "This image is too large to open on this computer."
        );
    }
}
