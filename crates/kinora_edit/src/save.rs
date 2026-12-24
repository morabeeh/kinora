//! Opening an image for editing, exporting the edit, and saving it **atomically**
//! (brief §5.7): the new file is written next to the target under a temporary name,
//! flushed to disk (`fsync`), then renamed over the target in one step. If anything fails
//! before the rename, the original is untouched and the temporary file is removed.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use kinora_decode::{Format, RgbaImage};

use crate::cancel::CancelToken;
use crate::encode::{OutputFormat, encode};
use crate::error::EditError;
use crate::jpeg::Jpeg;
use crate::metadata::Metadata;
use crate::orient::Orient;
use crate::render::{RenderOptions, render_with};
use crate::stack::EditState;
use crate::tiff::{MAX_JPEG_EXIF, Tiff, xmp_set_orientation};

/// An image opened for editing: its original bytes, full-resolution pixels (oriented,
/// sRGB) and metadata.
#[derive(Debug)]
pub struct Source {
    path: PathBuf,
    bytes: Vec<u8>,
    format: Format,
    image: RgbaImage,
    metadata: Metadata,
    animated: bool,
}

impl Source {
    /// Reads and decodes `path` at full resolution.
    ///
    /// # Errors
    /// Read or decode errors (including "too large" for `max_bytes`).
    pub fn open(path: &Path, max_bytes: u64) -> Result<Self, EditError> {
        let bytes = fs::read(path).map_err(|e| EditError::io("reading", path, e))?;
        Self::from_bytes(path, bytes, max_bytes)
    }

    /// Like [`Source::open`] for bytes already in memory (`path` names the original).
    ///
    /// # Errors
    /// Decode errors.
    pub fn from_bytes(path: &Path, bytes: Vec<u8>, max_bytes: u64) -> Result<Self, EditError> {
        let extension = path.extension().and_then(|e| e.to_str());
        let decoded = kinora_decode::decode(
            &kinora_decode::Request::new(&bytes)
                .extension(extension)
                .max_bytes(max_bytes)
                .animation(false),
        )?;
        let animated = is_animated(&bytes, decoded.format);
        let metadata = Metadata::read(&bytes, decoded.format);
        Ok(Self {
            path: path.to_path_buf(),
            format: decoded.format,
            image: decoded.image,
            metadata,
            animated,
            bytes,
        })
    }

    /// The original file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Detected format.
    #[must_use]
    pub fn format(&self) -> Format {
        self.format
    }

    /// Full-resolution pixels (EXIF orientation applied, sRGB).
    #[must_use]
    pub fn image(&self) -> &RgbaImage {
        &self.image
    }

    /// The metadata found in the original.
    #[must_use]
    pub fn metadata(&self) -> &Metadata {
        &self.metadata
    }

    /// `true` for animated GIF/PNG/WebP: only the first frame is edited, so the UI should
    /// say that saving keeps a still image.
    #[must_use]
    pub fn is_animated(&self) -> bool {
        self.animated
    }

    /// `true` when "Save" may overwrite the original in its own format: JPEG, PNG and
    /// WebP. HEIC/AVIF/JXL/TIFF/… are saved as a copy in [`Source::default_format`].
    /// Animated files are never overwritten (that would drop the animation).
    #[must_use]
    pub fn can_overwrite(&self) -> bool {
        !self.animated && matches!(self.format, Format::Jpeg | Format::Png | Format::WebP)
    }

    /// The format edits are saved in by default.
    #[must_use]
    pub fn default_format(&self) -> OutputFormat {
        OutputFormat::for_source(self.format, self.image.has_alpha())
    }

    /// The suggested "Save a copy" path for `format`.
    #[must_use]
    pub fn copy_path(&self, format: OutputFormat) -> PathBuf {
        copy_path(&self.path, format)
    }
}

/// Cheap check for more than one frame (without decoding them).
fn is_animated(bytes: &[u8], format: Format) -> bool {
    use image::AnimationDecoder;
    let cursor = std::io::Cursor::new(bytes);
    match format {
        Format::Png => image::codecs::png::PngDecoder::new(cursor)
            .and_then(|d| d.is_apng())
            .unwrap_or(false),
        Format::WebP => {
            image::codecs::webp::WebPDecoder::new(cursor).is_ok_and(|d| d.has_animation())
        }
        Format::Gif => image::codecs::gif::GifDecoder::new(cursor)
            .is_ok_and(|d| d.into_frames().take(2).count() > 1),
        _ => false,
    }
}

/// How a file was produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveMethod {
    /// JPEG with only rotations/mirrors: the compressed image data was copied unchanged
    /// and only the EXIF orientation tag was rewritten.
    LosslessJpeg,
    /// Pixels were rendered and encoded.
    Reencoded,
}

/// An encoded edit, ready to write.
#[derive(Debug, Clone)]
pub struct Export {
    /// File contents.
    pub bytes: Vec<u8>,
    /// How it was made.
    pub method: SaveMethod,
}

/// Renders and encodes `state` applied to `source`. Run it on a worker thread; `progress`
/// gets 0–1, `cancel` stops it.
///
/// # Errors
/// [`EditError::Cancelled`], [`EditError::TooLarge`] or [`EditError::Encode`].
pub fn export(
    source: &Source,
    state: &EditState,
    format: OutputFormat,
    options: RenderOptions,
    cancel: &CancelToken,
    progress: &(dyn Fn(f32) + Sync),
) -> Result<Export, EditError> {
    if source.format == Format::Jpeg
        && matches!(format, OutputFormat::Jpeg { .. })
        && state.is_orientation_only()
    {
        if let Some(bytes) = lossless_jpeg(source, state.orient) {
            progress(1.0);
            return Ok(Export {
                bytes,
                method: SaveMethod::LosslessJpeg,
            });
        }
        tracing::info!("lossless JPEG rotation not possible; re-encoding");
    }
    let image = render_with(&source.image, state, options, cancel, &|p| {
        progress(p * 0.8);
    })?;
    if cancel.is_cancelled() {
        return Err(EditError::Cancelled);
    }
    let metadata = source.metadata.for_reencoded(image.width, image.height);
    let bytes = encode(image, format, &metadata)?;
    progress(1.0);
    Ok(Export {
        bytes,
        method: SaveMethod::Reencoded,
    })
}

/// Rewrites only the orientation of a JPEG: `edit` is applied on top of the orientation
/// the file already had. `None` when the EXIF block can't be edited safely.
fn lossless_jpeg(source: &Source, edit: Orient) -> Option<Vec<u8>> {
    let jpeg = Jpeg::parse(&source.bytes)?;
    let total = source.metadata.orientation().then(edit).to_exif();
    let exif = match source.metadata.exif.as_deref() {
        Some(e) => {
            let mut tiff = Tiff::parse(e)?;
            tiff.set_orientation(total)?;
            tiff.into_bytes()
        }
        None => Tiff::with_only_orientation(total),
    };
    if exif.len() > MAX_JPEG_EXIF {
        return None;
    }
    let xmp = jpeg.xmp().map(|x| xmp_set_orientation(x, total));
    jpeg.rebuild(Some(&exif), xmp.as_deref())
}

/// Exports and writes atomically to `target` (a copy, or the original for "Save").
///
/// # Errors
/// Everything [`export`] and [`write_atomic`] can return. The target is unchanged on
/// error, including cancellation.
pub fn save(
    source: &Source,
    state: &EditState,
    target: &Path,
    format: OutputFormat,
    options: RenderOptions,
    cancel: &CancelToken,
    progress: &(dyn Fn(f32) + Sync),
) -> Result<SaveMethod, EditError> {
    if target == source.path && !(source.can_overwrite() && format.matches(source.format)) {
        return Err(EditError::CannotOverwrite(source.format.name()));
    }
    let export = export(source, state, format, options, cancel, progress)?;
    if cancel.is_cancelled() {
        return Err(EditError::Cancelled);
    }
    write_atomic(target, &export.bytes)?;
    Ok(export.method)
}

/// `photo.jpg` → `photo (edited).jpg`, or `photo (edited 2).jpg`… if that exists. The
/// original's extension spelling is kept when it already fits the format (`.JPEG`).
#[must_use]
pub fn copy_path(original: &Path, format: OutputFormat) -> PathBuf {
    let dir = original.parent().unwrap_or_else(|| Path::new(""));
    let stem = original
        .file_stem()
        .map_or_else(|| "image".into(), |s| s.to_string_lossy());
    let ext = original
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .filter(|e| extension_fits(e, format))
        .unwrap_or_else(|| format.extension().to_owned());
    (1..=9999)
        .map(|n| {
            let suffix = if n == 1 {
                " (edited)".to_owned()
            } else {
                format!(" (edited {n})")
            };
            dir.join(format!("{stem}{suffix}.{ext}"))
        })
        .find(|p| !p.exists())
        .unwrap_or_else(|| dir.join(format!("{stem} (edited).{ext}")))
}

fn extension_fits(ext: &str, format: OutputFormat) -> bool {
    let ext = ext.to_ascii_lowercase();
    match format {
        OutputFormat::Jpeg { .. } => matches!(ext.as_str(), "jpg" | "jpeg" | "jpe" | "jfif"),
        OutputFormat::Png => ext == "png",
        OutputFormat::WebP => ext == "webp",
    }
}

/// Writes `bytes` to `target` atomically: temp file in the same folder → write → fsync →
/// copy the old file's permissions → rename over `target` → fsync the folder.
///
/// # Errors
/// [`EditError::Io`]; `target` is then unchanged and no temporary file is left behind.
pub fn write_atomic(target: &Path, bytes: &[u8]) -> Result<(), EditError> {
    write_atomic_with(target, |file| file.write_all(bytes))
}

/// Makes temporary names unique within this process.
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// The atomic write with a caller-supplied writer (tests use it to fail half-way).
pub(crate) fn write_atomic_with(
    target: &Path,
    write: impl FnOnce(&mut File) -> std::io::Result<()>,
) -> Result<(), EditError> {
    let dir = match target.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| {
            EditError::io(
                "writing",
                target,
                std::io::Error::new(std::io::ErrorKind::InvalidInput, "no file name"),
            )
        })?;
    let unique = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp = dir.join(format!(
        ".{name}.{}-{unique}.kinora-tmp",
        std::process::id()
    ));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|e| EditError::io("creating", &temp, e))?;
    // From here on the guard deletes the temp file on every early return (or panic).
    let guard = TempFile(Some(temp.clone()));
    write(&mut file).map_err(|e| EditError::io("writing", &temp, e))?;
    file.sync_all()
        .map_err(|e| EditError::io("flushing", &temp, e))?;
    drop(file);
    if let Ok(old) = fs::metadata(target) {
        // Keep the original's permissions when replacing it (best effort).
        if let Err(err) = fs::set_permissions(&temp, old.permissions()) {
            tracing::debug!(%err, "couldn't copy permissions");
        }
    }
    fs::rename(&temp, target).map_err(|e| EditError::io("replacing", target, e))?;
    guard.disarm();
    sync_dir(&dir);
    Ok(())
}

/// Makes the rename itself durable (Unix; Windows has no directory handles for this).
fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    if let Err(err) = File::open(dir).and_then(|d| d.sync_all()) {
        tracing::debug!(%err, "couldn't fsync the folder");
    }
    #[cfg(not(unix))]
    let _ = dir;
}

/// Deletes the temporary file when dropped, unless disarmed (C#: a `using` block).
struct TempFile(Option<PathBuf>);

impl TempFile {
    fn disarm(mut self) {
        self.0 = None;
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        if let Some(path) = self.0.take()
            && let Err(err) = fs::remove_file(&path)
        {
            tracing::warn!(%err, path = %path.display(), "couldn't remove a temporary file");
        }
    }
}
