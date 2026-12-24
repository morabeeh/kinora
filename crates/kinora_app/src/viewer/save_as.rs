//! Save as / Convert (Ctrl+S, brief §5.6): writes the current photo as JPEG, PNG or WebP
//! next to it (or wherever the user picks), through `kinora_edit`, so EXIF/XMP/ICC are
//! kept and the write is atomic. The format follows the extension chosen in the dialog.

use std::path::{Path, PathBuf};

use kinora_core::media::MediaKind;
use kinora_edit::{CancelToken, EditState, OutputFormat, RenderOptions, SaveMethod, Source};

use super::Viewer;
use super::actions::run_off_ui;
use crate::chrome::tr;

/// The output format for a chosen file name (`None`: not one we write).
#[must_use]
pub fn format_for(path: &Path, jpeg_quality: u32) -> Option<OutputFormat> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" | "jpe" | "jfif" => Some(OutputFormat::Jpeg {
            quality: u8::try_from(jpeg_quality.clamp(1, 100))
                .unwrap_or(kinora_edit::DEFAULT_JPEG_QUALITY),
        }),
        "png" => Some(OutputFormat::Png),
        "webp" => Some(OutputFormat::WebP),
        _ => None,
    }
}

/// The name the dialog suggests: the same stem, in the photo's own save format
/// (`photo.heic` → `photo.jpg`; a JPEG stays `.jpg`, so the dialog asks before replacing).
#[must_use]
pub fn suggested_name(path: &Path, default_ext: &str) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!("{stem}.{default_ext}")
}

impl Viewer {
    /// Ctrl+S / ⋯ → Save as / Convert.
    pub fn save_as(&mut self) {
        let Some(item) = self.folder.current().cloned() else {
            return;
        };
        if item.kind != MediaKind::Image || !item.path.is_file() {
            return;
        }
        let quality = self.settings.jpeg_quality;
        let max_bytes = self.budgets.max_full_decode_bytes;
        let threads = self.budgets.decode_workers.max(1);
        let source_path = item.path;
        let default_ext = match source_path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("png") => "png",
            Some("webp") => "webp",
            _ => "jpg",
        };
        let name = suggested_name(&source_path, default_ext);
        let dir = source_path.parent().map(Path::to_path_buf);
        let pick = move || -> Option<PathBuf> {
            let mut dialog = rfd::FileDialog::new()
                .set_title(tr("Save as"))
                .set_file_name(name)
                .add_filter("JPEG", &["jpg", "jpeg"])
                .add_filter("PNG", &["png"])
                .add_filter("WebP", &["webp"]);
            if let Some(dir) = dir {
                dialog = dialog.set_directory(dir);
            }
            dialog.save_file()
        };
        let save = move |target: Option<PathBuf>| -> Option<Result<(PathBuf, SaveMethod), String>> {
            let target = target?;
            let Some(format) = format_for(&target, quality) else {
                return Some(Err(tr("Choose a .jpg, .png or .webp name").to_owned()));
            };
            let result = Source::open(&source_path, max_bytes).and_then(|source| {
                let options = RenderOptions { threads, max_bytes };
                kinora_edit::save(
                    &source,
                    &EditState::default(),
                    &target,
                    format,
                    options,
                    &CancelToken::new(),
                    &|_| {},
                )
            });
            Some(result.map(|m| (target, m)).map_err(|e| e.to_string()))
        };
        let done =
            |v: &mut Viewer, result: Option<Result<(PathBuf, SaveMethod), String>>| match result {
                None => {}
                Some(Ok((target, _))) => {
                    let name = target
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    v.toast(&format!("{} {name}", tr("Saved")));
                }
                Some(Err(err)) => {
                    tracing::warn!(%err, "save as failed");
                    v.toast(&format!("{}: {err}", tr("Couldn't save")));
                }
            };
        // macOS dialogs must run on the main thread; elsewhere the dialog gets its own
        // thread so the window keeps repainting.
        if cfg!(target_os = "macos") {
            let target = pick();
            run_off_ui("save-as", move || save(target), done);
        } else {
            run_off_ui("save-as", move || save(pick()), done);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_from_the_chosen_name() {
        assert_eq!(
            format_for(Path::new("/a/b.JPG"), 85),
            Some(OutputFormat::Jpeg { quality: 85 })
        );
        assert_eq!(
            format_for(Path::new("/a/b.png"), 85),
            Some(OutputFormat::Png)
        );
        assert_eq!(
            format_for(Path::new("/a/b.webp"), 85),
            Some(OutputFormat::WebP)
        );
        assert_eq!(format_for(Path::new("/a/b.heic"), 85), None);
        assert_eq!(format_for(Path::new("/a/b"), 85), None);
    }

    #[test]
    fn suggested_names() {
        assert_eq!(
            suggested_name(Path::new("/p/IMG_1.HEIC"), "jpg"),
            "IMG_1.jpg"
        );
        assert_eq!(suggested_name(Path::new("/p/shot.png"), "png"), "shot.png");
    }
}
