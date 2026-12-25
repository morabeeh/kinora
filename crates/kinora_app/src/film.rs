//! Filmstrip thumbnails (brief §5.3, `UI_SPEC.md` §3.2): lazy, low priority, cached by bytes.
//!
//! - Only the cells the strip reports as visible (plus a small margin) are requested.
//! - One worker thread of its own, so thumbnails never compete with the decode pool that
//!   serves the image on screen.
//! - In Lite mode thumbnails pause while the user is navigating (brief §7.6).
//! - Videos get a placeholder with a ▶ badge (poster frames would need mpv: v1.x).

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use kinora_cache::{ByteLru, Completed, WorkerPool};
use kinora_core::folder::MediaItem;
use kinora_core::geometry::{self, FitOptions, Size, View};
use kinora_core::media::MediaKind;
use kinora_decode::RgbaImage;
use slint::{Model as _, ModelRc, VecModel};

use crate::jobs::{MemoryBudget, Tagged, Tracker};
use crate::ui::FilmItem;
use crate::viewer::with_viewer;

/// Extra cells requested beyond each end of the visible range.
const MARGIN: usize = 4;
/// How long after the last navigation Lite mode waits before loading thumbnails.
const LITE_PAUSE: Duration = Duration::from_millis(500);
/// Largest image the thumbnail worker will decode (keeps its memory small).
const MAX_DECODE_BYTES: u64 = 192 * 1024 * 1024;

/// Filmstrip state, owned by the viewer.
pub struct Film {
    model: Rc<VecModel<FilmItem>>,
    paths: Vec<PathBuf>,
    kinds: Vec<MediaKind>,
    pool: WorkerPool<Tagged<PathBuf>, Option<RgbaImage>>,
    cache: ByteLru<PathBuf, slint::Image>,
    pending: Tracker<PathBuf>,
    /// Shared with the viewer's decodes (DEC-26).
    memory: MemoryBudget,
    range: (usize, usize),
    current: usize,
    /// Thumbnail edge in physical pixels (72 logical × scale).
    thumb_px: u32,
    lite: bool,
    last_navigation: Instant,
    retry: slint::Timer,
    /// Thumbnails are only made while the strip is shown.
    active: bool,
}

impl std::fmt::Debug for Film {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Film")
            .field("items", &self.paths.len())
            .field("cached", &self.cache.len())
            .finish_non_exhaustive()
    }
}

impl Film {
    /// Starts the thumbnail worker.
    ///
    /// # Errors
    /// If the worker thread can't be started.
    pub fn new(lite: bool, cache_bytes: u64, memory: MemoryBudget) -> anyhow::Result<Self> {
        let pool = WorkerPool::new(
            1,
            "thumbnails",
            |done: Completed<Tagged<PathBuf>, Option<RgbaImage>>| {
                let _ = slint::invoke_from_event_loop(move || {
                    with_viewer(move |v| v.film_mut().on_done(done));
                });
            },
        )?;
        Ok(Self {
            model: Rc::new(VecModel::default()),
            paths: Vec::new(),
            kinds: Vec::new(),
            pool,
            cache: ByteLru::new(cache_bytes),
            pending: Tracker::default(),
            memory,
            range: (0, 0),
            current: 0,
            thumb_px: 144,
            lite,
            last_navigation: Instant::now(),
            retry: slint::Timer::default(),
            active: false,
        })
    }

    /// The Slint model behind the strip.
    #[must_use]
    pub fn model(&self) -> ModelRc<FilmItem> {
        ModelRc::from(Rc::clone(&self.model))
    }

    /// Lite mode changed.
    pub fn set_lite(&mut self, lite: bool) {
        self.lite = lite;
    }

    /// The strip was shown or hidden.
    pub fn set_active(&mut self, active: bool) {
        self.active = active;
        if active {
            self.request();
        } else {
            self.pool.advance_generation();
            self.pending.generation_advanced();
        }
    }

    /// Physical size of one thumbnail (follows the scale factor).
    pub fn set_thumb_px(&mut self, px: u32) {
        let px = px.clamp(48, 512);
        if px != self.thumb_px {
            self.thumb_px = px;
            self.cache.clear();
            // Thumbnails on their way have the old size.
            self.pool.advance_generation();
            self.pending.clear();
            self.rebuild_rows();
        }
    }

    /// The folder list changed (or was re-sorted): rebuild the rows.
    pub fn set_items(&mut self, items: &[MediaItem], current: usize) {
        let paths: Vec<PathBuf> = items.iter().map(|i| i.path.clone()).collect();
        self.current = current;
        if paths == self.paths {
            return;
        }
        self.paths = paths;
        self.kinds = items.iter().map(|i| i.kind).collect();
        self.pool.advance_generation();
        // A thumbnail being made stays wanted (CACHE-03): don't queue it twice.
        self.pending.generation_advanced();
        self.rebuild_rows();
    }

    fn rebuild_rows(&mut self) {
        // Copy the list first: `row` needs `&mut self` (the LRU cache updates on reads).
        let entries: Vec<(PathBuf, MediaKind)> = self
            .paths
            .iter()
            .cloned()
            .zip(self.kinds.iter().copied())
            .collect();
        let rows: Vec<FilmItem> = entries
            .iter()
            .map(|(path, kind)| self.row(path, *kind))
            .collect();
        self.model.set_vec(rows);
    }

    fn row(&mut self, path: &Path, kind: MediaKind) -> FilmItem {
        let thumb = self.cache.get(&path.to_path_buf()).cloned();
        FilmItem {
            has_thumb: thumb.is_some(),
            thumb: thumb.unwrap_or_default(),
            name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
                .into(),
            video: kind == MediaKind::Video,
        }
    }

    /// The user moved to another item.
    pub fn navigated(&mut self, current: usize) {
        self.current = current;
        self.last_navigation = Instant::now();
    }

    /// The strip reports which cells are visible.
    pub fn visible(&mut self, first: usize, last: usize) {
        self.range = (first.min(last), last.max(first));
        self.request();
    }

    fn request(&mut self) {
        if !self.active || self.paths.is_empty() {
            return;
        }
        if self.lite && self.last_navigation.elapsed() < LITE_PAUSE {
            self.retry
                .start(slint::TimerMode::SingleShot, LITE_PAUSE, || {
                    with_viewer(|v| v.film_mut().request());
                });
            return;
        }
        let first = self.range.0.saturating_sub(MARGIN);
        let last = (self.range.1 + MARGIN).min(self.paths.len().saturating_sub(1));
        for index in first..=last {
            let (Some(path), Some(kind)) = (self.paths.get(index), self.kinds.get(index)) else {
                continue;
            };
            if *kind != MediaKind::Image || self.cache.contains(path) || self.pending.contains(path)
            {
                continue;
            }
            let distance = index.abs_diff(self.current);
            let priority = u8::try_from(distance).unwrap_or(u8::MAX);
            let Some((tagged, started)) = self.pending.begin(path) else {
                continue;
            };
            let path = path.clone();
            let px = self.thumb_px;
            let memory = self.memory.clone();
            self.pool.submit(tagged, priority, move || {
                started.mark();
                make_thumbnail(&path, px, &memory)
            });
        }
    }

    /// The file changed or went away: drop its thumbnail (and any being made) and make a
    /// new one if it is still listed (CACHE-04: Save over the original kept the old one).
    pub fn forget(&mut self, path: &Path) {
        let key = path.to_path_buf();
        let _ = self.cache.remove(&key);
        self.pending.forget(&key);
        if let Some(index) = self.paths.iter().position(|p| *p == key)
            && let Some(kind) = self.kinds.get(index).copied()
            && index < self.model.row_count()
        {
            let row = self.row(&key, kind);
            self.model.set_row_data(index, row);
            self.request();
        }
    }

    fn on_done(&mut self, done: Completed<Tagged<PathBuf>, Option<RgbaImage>>) {
        if !self.pending.finish(&done.key) {
            return;
        }
        let Tagged { key, .. } = done.key;
        let Ok(Some(image)) = done.result else {
            return;
        };
        let bytes = u64::from(image.width) * u64::from(image.height) * 4;
        let slint_image = crate::frame::to_slint(&image);
        self.cache.insert(key.clone(), slint_image, bytes, &[]);
        if let Some(index) = self.paths.iter().position(|p| *p == key)
            && let Some(kind) = self.kinds.get(index).copied()
            && index < self.model.row_count()
        {
            let row = self.row(&key, kind);
            self.model.set_row_data(index, row);
        }
    }
}

/// Size of the box a thumbnail is scaled into so it *covers* a `px` square.
fn cover_box(width: u32, height: u32, px: u32) -> Size {
    let (w, h) = (u64::from(width.max(1)), u64::from(height.max(1)));
    let px64 = u64::from(px);
    let cap = px64 * 4;
    let (bw, bh) = if w >= h {
        ((px64 * w / h).min(cap), px64)
    } else {
        (px64, (px64 * h / w).min(cap))
    };
    Size::new(
        u32::try_from(bw).unwrap_or(px),
        u32::try_from(bh).unwrap_or(px),
    )
}

/// Runs on the thumbnail worker.
fn make_thumbnail(path: &Path, px: u32, memory: &MemoryBudget) -> Option<RgbaImage> {
    let source = embedded(path, px).or_else(|| {
        // Low priority: wait for the whole thumbnail cap rather than fail on a busy budget.
        let reserved = memory.reserve(MAX_DECODE_BYTES, MAX_DECODE_BYTES);
        decoded(path, px, reserved.bytes())
    })?;
    let target = cover_box(source.width, source.height, px);
    let plan = geometry::plan(
        Size::new(source.width, source.height),
        target,
        View::Fit,
        FitOptions {
            enlarge_small: true,
        },
    );
    kinora_decode::viewport::Scaler::new()
        .render(&source, &plan)
        .ok()
}

/// The EXIF thumbnail, if it is big enough to look sharp.
fn embedded(path: &Path, px: u32) -> Option<RgbaImage> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(
        ext.as_str(),
        "jpg" | "jpeg" | "jpe" | "jfif" | "tif" | "tiff"
    ) {
        return None;
    }
    let mut head = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(256 * 1024)
        .read_to_end(&mut head)
        .ok()?;
    let thumb = kinora_decode::embedded_thumbnail(&head)?;
    (thumb.width.min(thumb.height) >= px * 3 / 4).then_some(thumb)
}

/// A small decode (scaled JPEG decoding keeps this cheap for photos).
fn decoded(path: &Path, px: u32, max_bytes: u64) -> Option<RgbaImage> {
    let bytes = std::fs::read(path).ok()?;
    let extension = path.extension().and_then(|e| e.to_str());
    let decoded = kinora_decode::decode(
        &kinora_decode::Request::new(&bytes)
            .extension(extension)
            .target(Some((px * 2, px * 2)))
            .max_bytes(max_bytes),
    )
    .ok()?;
    Some(decoded.image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_box_keeps_the_short_side() {
        assert_eq!(cover_box(4000, 3000, 144), Size::new(192, 144));
        assert_eq!(cover_box(3000, 4000, 144), Size::new(144, 192));
        assert_eq!(cover_box(10_000, 100, 144), Size::new(576, 144));
    }
}
