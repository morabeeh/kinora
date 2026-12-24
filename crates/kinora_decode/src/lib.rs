//! Image decoding for Kinora: content sniffing, decoding every v1 format to RGBA8, EXIF
//! orientation, ICC → sRGB colour conversion, scaled JPEG decoding, animation frames and
//! CPU scaling (the "viewport").
//!
//! Every file is treated as hostile (brief §11): sizes are checked before allocating,
//! animation loops are capped, and each decoder runs inside `catch_unwind`, so a bad file
//! becomes a [`DecodeError`], never a crash.
//!
//! ```no_run
//! let bytes = std::fs::read("photo.jpg").unwrap();
//! let request = kinora_decode::Request::new(&bytes).extension(Some("jpg"));
//! let decoded = kinora_decode::decode(&request).unwrap();
//! println!("{}×{}", decoded.image.width, decoded.image.height);
//! ```

mod animation;
mod color;
mod error;
mod exif_info;
mod formats;
mod guard;
mod isobmff;
mod pixels;
mod sniff;
pub mod viewport;

use std::panic::{AssertUnwindSafe, catch_unwind};

pub use error::{DecodeError, ReadProblem};
pub use exif_info::{ExifDetails, ExifSummary, format_gps, read_exif_details, read_exif_summary};
pub use pixels::{Orientation, RgbaImage};
pub use sniff::{Format, sniff};

/// Default limit for one decoded RGBA buffer (brief §11: about 1.5 GB).
pub const DEFAULT_MAX_BYTES: u64 = 1_500_000_000;

/// Most frames we keep from one animation.
pub const MAX_ANIMATION_FRAMES: usize = 2000;

/// One animation frame.
#[derive(Debug, Clone)]
pub struct Frame {
    /// Full-canvas RGBA frame.
    pub image: RgbaImage,
    /// How long to show it, in milliseconds (already clamped to a sane minimum).
    pub delay_ms: u32,
}

/// What to decode and under which limits.
#[derive(Debug, Clone, Copy)]
pub struct Request<'a> {
    bytes: &'a [u8],
    extension: Option<&'a str>,
    target: Option<(u32, u32)>,
    max_bytes: u64,
    animation: bool,
}

impl<'a> Request<'a> {
    /// A request for `bytes` with default limits, full resolution, animation on.
    #[must_use]
    pub fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            extension: None,
            target: None,
            max_bytes: DEFAULT_MAX_BYTES,
            animation: true,
        }
    }

    /// File extension, used only when content sniffing can't tell (TGA, SVG).
    #[must_use]
    pub fn extension(mut self, extension: Option<&'a str>) -> Self {
        self.extension = extension;
        self
    }

    /// Screen-sized target (physical px). JPEGs are then decoded with DCT scaling to the
    /// smallest size that still covers the target; vector images are rendered to fit it.
    #[must_use]
    pub fn target(mut self, target: Option<(u32, u32)>) -> Self {
        self.target = target;
        self
    }

    /// Largest RGBA buffer we may allocate.
    #[must_use]
    pub fn max_bytes(mut self, max_bytes: u64) -> Self {
        self.max_bytes = max_bytes;
        self
    }

    /// Decode all animation frames (`true`) or only the first.
    #[must_use]
    pub fn animation(mut self, animation: bool) -> Self {
        self.animation = animation;
        self
    }
}

/// A decoded image.
#[derive(Debug, Clone)]
pub struct Decoded {
    /// The (first) frame, orientation applied, sRGB.
    pub image: RgbaImage,
    /// Detected format.
    pub format: Format,
    /// Full size after orientation. Larger than `image` when a reduced decode was made.
    pub full_size: (u32, u32),
    /// Animation frames (including the first), if animated.
    pub frames: Option<Vec<Frame>>,
    /// The image may contain transparency.
    pub has_alpha: bool,
}

impl Decoded {
    /// `true` when `image` is smaller than the real image (scaled JPEG / huge image).
    #[must_use]
    pub fn is_reduced(&self) -> bool {
        self.image.width < self.full_size.0 || self.image.height < self.full_size.1
    }

    /// Bytes this image occupies in memory (for byte-budgeted caches).
    #[must_use]
    pub fn byte_size(&self) -> u64 {
        let frames = self
            .frames
            .as_ref()
            .map_or(0, |f| f.iter().map(|frame| frame.image.byte_size()).sum());
        self.image.byte_size().saturating_add(frames)
    }
}

/// Decodes an image. Never panics: decoder panics become [`DecodeError::Panicked`].
///
/// # Errors
/// Empty, unsupported, too large, or damaged files.
pub fn decode(request: &Request<'_>) -> Result<Decoded, DecodeError> {
    catch_unwind(AssertUnwindSafe(|| decode_inner(request))).unwrap_or(Err(DecodeError::Panicked))
}

fn decode_inner(request: &Request<'_>) -> Result<Decoded, DecodeError> {
    if request.bytes.is_empty() {
        return Err(DecodeError::Empty);
    }
    let format = sniff(request.bytes, request.extension).ok_or(DecodeError::Unsupported)?;
    tracing::debug!(?format, len = request.bytes.len(), "decoding");
    formats::decode(format, request)
}

/// The small preview most cameras embed in the EXIF block (JPEG, HEIC, TIFF…), oriented.
/// Used as the "first pixel" while the real decode runs. `None` if there is none.
#[must_use]
pub fn embedded_thumbnail(bytes: &[u8]) -> Option<RgbaImage> {
    catch_unwind(AssertUnwindSafe(|| exif_info::embedded_thumbnail(bytes)))
        .ok()
        .flatten()
}

/// Reads a whole image file. Refuses anything that is not a regular file *before*
/// opening it: reading a FIFO or a device would block (or never end), and a folder is
/// not an image. I/O errors become [`DecodeError::Unreadable`], not "damaged".
///
/// # Errors
/// [`DecodeError::Unreadable`] when the file is missing, not readable or not a file.
pub fn read_file(path: &std::path::Path) -> Result<Vec<u8>, DecodeError> {
    let meta = std::fs::metadata(path).map_err(|e| DecodeError::from(&e))?;
    if meta.is_dir() {
        return Err(DecodeError::Unreadable(ReadProblem::IsDirectory));
    }
    if !meta.is_file() {
        tracing::debug!(path = %path.display(), "not a regular file (FIFO, device…)");
        return Err(DecodeError::Unreadable(ReadProblem::Other));
    }
    std::fs::read(path).map_err(|e| DecodeError::from(&e))
}

/// Checks that a `width × height` RGBA buffer fits in `max_bytes`.
///
/// # Errors
/// [`DecodeError::TooLarge`] when it does not.
pub fn check_size(width: u32, height: u32, max_bytes: u64) -> Result<(), DecodeError> {
    let bytes = u64::from(width)
        .saturating_mul(u64::from(height))
        .saturating_mul(4);
    if width == 0 || height == 0 {
        Err(DecodeError::Corrupt("the image has no pixels".into()))
    } else if bytes > max_bytes {
        Err(DecodeError::TooLarge { width, height })
    } else {
        Ok(())
    }
}
