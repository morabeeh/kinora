//! Edit mode (Phase 6, brief §5.7, `UI_SPEC.md` §3.8–3.9, §4.4) on top of `kinora_edit`.
//!
//! - The preview is rendered from a **screen-sized proxy** of the photo on a dedicated
//!   thread; only the newest edit state is rendered (C#: a `Channel` of capacity 1 with
//!   `DropOldest`), so dragging a slider never queues up work on a slow PC (§7.6).
//! - The full-resolution original (`kinora_edit::Source`) loads in the background; saving
//!   waits for it. Saving runs on a worker with progress and Cancel and writes atomically.
//! - The crop tab shows the straightened frame uncropped with the crop frame on top; the
//!   adjust tab shows the result.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use kinora_decode::RgbaImage;
use kinora_edit::{
    Adjustment, AspectPreset, CancelToken, EditError, EditStack, EditState, Op, OutputFormat,
    RenderOptions, SaveMethod, Source,
};
use slint::ComponentHandle as _;

use super::crop_drag::{self, Grip};
use super::{Shown, Viewer, with_viewer};
use crate::chrome::tr;
use crate::ui::{EditInfo, EditSlider};

/// Which side-panel tab is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    /// Crop, rotate, flip, straighten.
    Crop,
    /// The seven sliders.
    Adjust,
}

/// What the open dialog is about (shared `ConfirmDialog`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialog {
    /// "Move … to the Trash?"
    Delete,
    /// "Save your changes?" (`quit`: Kinora closes afterwards).
    Unsaved {
        /// Close the app after the choice.
        quit: bool,
    },
    /// "Replace the original?" (first Save).
    Overwrite,
}

/// A crop drag in progress.
#[derive(Debug, Clone, Copy)]
struct CropDrag {
    grip: Grip,
    start: kinora_edit::CropRect,
    from: (f64, f64),
}

/// Render requests for the preview thread (newest wins).
struct PreviewSlot {
    job: Option<(Arc<RgbaImage>, EditState, u64)>,
    stop: bool,
}

/// The preview render thread.
struct PreviewWorker {
    shared: Arc<(Mutex<PreviewSlot>, Condvar)>,
}

impl PreviewWorker {
    fn start(session: u64, threads: usize) -> Option<Self> {
        let shared = Arc::new((
            Mutex::new(PreviewSlot {
                job: None,
                stop: false,
            }),
            Condvar::new(),
        ));
        let inner = Arc::clone(&shared);
        let spawned = std::thread::Builder::new()
            .name("edit-preview".into())
            .spawn(move || preview_loop(&inner, session, threads));
        match spawned {
            Ok(_) => Some(Self { shared }),
            Err(err) => {
                tracing::error!(%err, "no preview thread");
                None
            }
        }
    }

    fn request(&self, proxy: Arc<RgbaImage>, state: EditState, generation: u64) {
        let (lock, wake) = &*self.shared;
        if let Ok(mut slot) = lock.lock() {
            slot.job = Some((proxy, state, generation));
            wake.notify_one();
        }
    }
}

impl Drop for PreviewWorker {
    fn drop(&mut self) {
        let (lock, wake) = &*self.shared;
        if let Ok(mut slot) = lock.lock() {
            slot.stop = true;
            wake.notify_one();
        }
    }
}

impl std::fmt::Debug for PreviewWorker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PreviewWorker")
    }
}

fn preview_loop(shared: &(Mutex<PreviewSlot>, Condvar), session: u64, threads: usize) {
    let (lock, wake) = shared;
    loop {
        let job = {
            let Ok(mut slot) = lock.lock() else { return };
            loop {
                if slot.stop {
                    return;
                }
                if let Some(job) = slot.job.take() {
                    break job;
                }
                slot = match wake.wait(slot) {
                    Ok(s) => s,
                    Err(_) => return,
                };
            }
        };
        let (proxy, state, generation) = job;
        let started = Instant::now();
        let options = RenderOptions {
            threads,
            ..RenderOptions::default()
        };
        let result =
            kinora_edit::render_with(&proxy, &state, options, &CancelToken::new(), &|_| {});
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        match result {
            Ok(image) => {
                let _ = slint::invoke_from_event_loop(move || {
                    with_viewer(move |v| v.on_preview(session, generation, image, ms));
                });
            }
            Err(err) => tracing::warn!(%err, "preview render failed"),
        }
    }
}

/// One edit session (from Edit until back in the viewer).
pub struct EditSession {
    id: u64,
    path: PathBuf,
    name: String,
    /// Screen-sized copy of the (oriented) photo the preview is rendered from.
    proxy: Option<Arc<RgbaImage>>,
    /// The full-resolution original (for saving); `None` while it loads.
    source: Option<Arc<Source>>,
    /// Size of the original (oriented), for the "W × H px" label and aspect presets.
    full_size: (u32, u32),
    stack: EditStack,
    tab: Tab,
    aspect: AspectPreset,
    drag: Option<CropDrag>,
    comparing: bool,
    preview: Option<PreviewWorker>,
    generation: u64,
    shown_generation: u64,
    preview_image: slint::Image,
    saving: Option<CancelToken>,
    save_progress: f32,
    /// Frames rendered and their total time (logged when the session ends).
    frames: (u32, f64),
    /// Close Kinora once the running save finishes (window closed with unsaved edits).
    pub(super) quit_after_save: bool,
    /// The slider rows, updated in place: replacing the model would recreate the rows
    /// under the pointer and end the drag (and drop keyboard focus).
    sliders: std::rc::Rc<slint::VecModel<EditSlider>>,
}

impl std::fmt::Debug for EditSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EditSession")
            .field("id", &self.id)
            .field("path", &self.path)
            .field("state", &self.stack.current())
            .finish_non_exhaustive()
    }
}

static NEXT_SESSION: AtomicU32 = AtomicU32::new(1);

impl EditSession {
    fn state_for_view(&self) -> EditState {
        let state = self.stack.current();
        if self.comparing {
            return EditState::default();
        }
        match self.tab {
            // The crop tab shows the whole straightened frame; the frame is drawn on top.
            Tab::Crop => EditState {
                crop: kinora_edit::CropRect::FULL,
                ..state
            },
            Tab::Adjust => state,
        }
    }

    /// Normalized aspect ratio (width ÷ height in crop units) of the current preset.
    fn crop_ratio(&self) -> Option<f64> {
        let ratio = self.aspect.ratio(self.full_size)?;
        let state = self.stack.current();
        let (fw, fh) =
            kinora_edit::geometry::frame_size(self.full_size, state.orient, state.straighten);
        (fw > 0.0).then(|| ratio * fh / fw)
    }
}

fn adjustment_for(key: &str) -> Option<Adjustment> {
    Adjustment::ALL
        .into_iter()
        .find(|a| format!("{a:?}") == key)
}

fn aspect_for(label: &str) -> AspectPreset {
    AspectPreset::ALL
        .into_iter()
        .find(|a| a.label() == label)
        .unwrap_or_default()
}

impl Viewer {
    fn edit_threads(&self) -> usize {
        if self.lite {
            2
        } else {
            self.hardware.cores().clamp(1, 4)
        }
    }

    /// E / Ctrl+E / the Edit button: enter edit mode for the shown photo.
    pub fn enter_edit(&mut self) {
        if self.edit.is_some() {
            return;
        }
        let Shown::Image { path, decoded } = self.shown.clone() else {
            return;
        };
        let Some(ui) = self.ui() else { return };
        self.stop_slideshow();
        ui.set_more_open(false);
        ui.set_open_with_open(false);
        ui.set_info_on(false);
        let id = u64::from(NEXT_SESSION.fetch_add(1, Ordering::Relaxed));
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        // Canvas in physical pixels: the window minus the side panel, bars and margins.
        let scale = f64::from(ui.window().scale_factor());
        let size = ui.window().size();
        let px = |l: f64| kinora_core::geometry::to_px(l * scale);
        let canvas = (
            size.width.saturating_sub(px(320.0 + 48.0)).max(64),
            size.height.saturating_sub(px(48.0 + 48.0 + 24.0)).max(64),
        );
        self.edit = Some(EditSession {
            id,
            path: path.clone(),
            name,
            proxy: None,
            source: None,
            full_size: decoded.full_size,
            stack: EditStack::new(),
            tab: Tab::Crop,
            aspect: AspectPreset::Free,
            drag: None,
            comparing: false,
            preview: PreviewWorker::start(id, self.edit_threads()),
            generation: 0,
            shown_generation: 0,
            preview_image: crate::frame::to_slint(&decoded.image),
            saving: None,
            save_progress: 0.0,
            frames: (0, 0.0),
            quit_after_save: false,
            sliders: std::rc::Rc::new(slint::VecModel::from(
                Adjustment::ALL
                    .iter()
                    .map(|a| EditSlider {
                        key: format!("{a:?}").into(),
                        label: tr(a.label()).into(),
                        value: 0.0,
                    })
                    .collect::<Vec<_>>(),
            )),
        });
        ui.invoke_focus_canvas();
        ui.set_editing(true);
        self.push_edit();
        tracing::info!(path = %path.display(), "edit mode");
        // 1. The proxy from the decoded screen-sized image (fast) → first preview.
        let image = Arc::clone(&decoded);
        super::actions::run_off_ui(
            "edit-proxy",
            move || kinora_edit::proxy(&image.image, canvas),
            move |v, proxy| {
                if let Some(edit) = v.edit.as_mut().filter(|e| e.id == id) {
                    edit.proxy = Some(Arc::new(proxy));
                    v.request_preview();
                }
            },
        );
        // 2. The full-resolution original for saving.
        let max_bytes = self.budgets.max_full_decode_bytes;
        super::actions::run_off_ui(
            "edit-source",
            move || Source::open(&path, max_bytes),
            move |v, result| match result {
                Ok(source) => {
                    if let Some(edit) = v.edit.as_mut().filter(|e| e.id == id) {
                        edit.full_size = (source.image().width, source.image().height);
                        edit.source = Some(Arc::new(source));
                        v.push_edit();
                    }
                }
                Err(err) => {
                    tracing::warn!(%err, "edit: could not open the original");
                    if v.edit.as_ref().is_some_and(|e| e.id == id) {
                        v.leave_edit_now();
                        v.toast(&format!("{}: {err}", tr("Can't edit this photo")));
                    }
                }
            },
        );
    }

    /// Asks the preview thread for the current view.
    fn request_preview(&mut self) {
        let Some(edit) = self.edit.as_mut() else {
            return;
        };
        let Some(proxy) = edit.proxy.clone() else {
            return;
        };
        edit.generation += 1;
        let state = edit.state_for_view();
        if let Some(worker) = &edit.preview {
            worker.request(proxy, state, edit.generation);
        }
    }

    fn on_preview(&mut self, session: u64, generation: u64, mut image: RgbaImage, ms: f64) {
        let transparency = self.settings.transparency;
        let Some(edit) = self.edit.as_mut().filter(|e| e.id == session) else {
            return;
        };
        if generation < edit.shown_generation {
            return;
        }
        edit.shown_generation = generation;
        edit.frames.0 += 1;
        edit.frames.1 += ms;
        tracing::debug!(target: "kinora_bench", ms = format!("{ms:.1}"), w = image.width, h = image.height, "edit preview");
        if image.has_alpha() {
            crate::frame::flatten(&mut image, transparency, (0, 0));
        }
        edit.preview_image = crate::frame::to_slint(&image);
        self.push_edit();
    }

    /// Hands the whole edit state to the UI.
    fn push_edit(&mut self) {
        let Some(ui) = self.ui() else { return };
        let Some(edit) = self.edit.as_ref() else {
            return;
        };
        let state = edit.stack.current();
        let px = kinora_edit::geometry::crop_pixels(
            edit.full_size,
            state.orient,
            state.straighten,
            state.crop,
        );
        for (row, which) in Adjustment::ALL.iter().enumerate() {
            let value = state.adjust.get(*which);
            if let Some(mut slider) = slint::Model::row_data(&*edit.sliders, row)
                && (slider.value - value).abs() > f32::EPSILON
            {
                slider.value = value;
                slint::Model::set_row_data(&*edit.sliders, row, slider);
            }
        }
        let can_overwrite = edit.source.as_ref().is_none_or(|s| s.can_overwrite());
        let note = match &edit.source {
            Some(s) if !s.can_overwrite() && s.is_animated() => {
                tr("Saved as a still copy (first frame)")
            }
            Some(s) if !s.can_overwrite() => tr("Saved as a JPEG or PNG copy"),
            _ => "",
        };
        let f = kinora_core::geometry::to_ui;
        ui.set_edit(EditInfo {
            preview: edit.preview_image.clone(),
            file_name: edit.name.as_str().into(),
            can_undo: edit.stack.can_undo(),
            can_redo: edit.stack.can_redo(),
            changed: !state.is_identity(),
            can_overwrite,
            ready: edit.source.is_some(),
            saving: edit.saving.is_some(),
            save_progress: edit.save_progress,
            note: note.into(),
            tab: i32::from(edit.tab != Tab::Crop),
            aspect: edit.aspect.label().into(),
            straighten: f(state.straighten),
            crop_x: f(state.crop.x),
            crop_y: f(state.crop.y),
            crop_w: f(state.crop.width),
            crop_h: f(state.crop.height),
            crop_dragging: edit.drag.is_some(),
            size_label: format!("{} × {} px", px.width, px.height).into(),
            sliders: slint::ModelRc::from(std::rc::Rc::clone(&edit.sliders)),
        });
    }

    fn apply_op(&mut self, op: Op, dragging: bool) {
        let Some(edit) = self.edit.as_mut() else {
            return;
        };
        if edit.saving.is_some() {
            return;
        }
        let changed = if dragging {
            edit.stack.apply_dragging(op)
        } else {
            edit.stack.apply(op)
        };
        if changed {
            self.request_preview();
        }
        self.push_edit();
    }

    /// Buttons of the edit bar and the side panel.
    pub fn edit_command(&mut self, command: &str) {
        match command {
            "back" => {
                let _ = self.request_leave_edit(false);
            }
            "undo" => self.edit_undo(),
            "redo" => self.edit_redo(),
            "reset" => self.apply_op(Op::ResetAll, false),
            "rotate-left" => self.apply_op(Op::RotateLeft, false),
            "rotate-right" => self.apply_op(Op::RotateRight, false),
            "flip-h" => self.apply_op(Op::FlipHorizontal, false),
            "flip-v" => self.apply_op(Op::FlipVertical, false),
            "tab-crop" => self.set_tab(Tab::Crop),
            "tab-adjust" => self.set_tab(Tab::Adjust),
            "save-copy" => self.save_edit(false),
            "save" => self.save_overwrite_asked(),
            "cancel-save" => {
                if let Some(cancel) = self.edit.as_ref().and_then(|e| e.saving.clone()) {
                    cancel.cancel();
                }
            }
            other => tracing::warn!(command = other, "unknown edit command"),
        }
    }

    fn set_tab(&mut self, tab: Tab) {
        if let Some(edit) = self.edit.as_mut()
            && edit.tab != tab
        {
            edit.tab = tab;
            self.request_preview();
            self.push_edit();
        }
    }

    /// Ctrl+Z in edit mode.
    pub fn edit_undo(&mut self) {
        if let Some(edit) = self.edit.as_mut()
            && edit.saving.is_none()
            && edit.stack.undo()
        {
            self.request_preview();
            self.push_edit();
        }
    }

    /// Ctrl+Y / Ctrl+Shift+Z in edit mode.
    pub fn edit_redo(&mut self) {
        if let Some(edit) = self.edit.as_mut()
            && edit.saving.is_none()
            && edit.stack.redo()
        {
            self.request_preview();
            self.push_edit();
        }
    }

    /// An aspect preset was chosen: the frame shrinks around its centre to that shape.
    pub fn edit_aspect(&mut self, label: &str) {
        let Some(edit) = self.edit.as_mut() else {
            return;
        };
        edit.aspect = aspect_for(label);
        let state = edit.stack.current();
        let op = edit.aspect.ratio(edit.full_size).map(|ratio| {
            let (fw, fh) =
                kinora_edit::geometry::frame_size(edit.full_size, state.orient, state.straighten);
            Op::Crop(kinora_edit::CropRect::FULL.with_aspect(ratio, fw, fh))
        });
        match op {
            Some(op) => self.apply_op(op, false),
            None => self.push_edit(),
        }
    }

    /// A slider moved (`key`: an `Adjustment` name or "straighten").
    pub fn edit_slider(&mut self, key: &str, value: f32, dragging: bool) {
        let op = if key == "straighten" {
            Op::Straighten(f64::from(value))
        } else if let Some(which) = adjustment_for(key) {
            Op::Adjust(which, value.round())
        } else {
            return;
        };
        self.apply_op(op, dragging);
    }

    /// Mouse released on a slider: the drag becomes one undo step.
    pub fn edit_slider_released(&mut self) {
        if let Some(edit) = self.edit.as_mut() {
            edit.stack.end_drag();
        }
        self.push_edit();
    }

    /// Double-click on a slider: back to 0.
    pub fn edit_slider_reset(&mut self, key: &str) {
        self.edit_slider(key, 0.0, false);
    }

    /// Pointer pressed on the crop frame (normalized coordinates and edge tolerance).
    pub fn crop_press(&mut self, x: f64, y: f64, tx: f64, ty: f64) {
        let Some(edit) = self.edit.as_mut() else {
            return;
        };
        let crop = edit.stack.current().crop;
        if let Some(grip) = crop_drag::grip_at(crop, x, y, tx, ty) {
            edit.drag = Some(CropDrag {
                grip,
                start: crop,
                from: (x, y),
            });
            self.push_edit();
        }
    }

    /// Pointer moved while pressed on the crop frame.
    pub fn crop_move(&mut self, x: f64, y: f64) {
        let Some(edit) = self.edit.as_ref() else {
            return;
        };
        let Some(drag) = edit.drag else { return };
        let ratio = edit.crop_ratio();
        let rect = crop_drag::dragged(
            drag.start,
            drag.grip,
            x - drag.from.0,
            y - drag.from.1,
            ratio,
        );
        // The crop tab shows the uncropped frame: no new preview render is needed.
        if let Some(edit) = self.edit.as_mut() {
            let _ = edit.stack.apply_dragging(Op::Crop(rect));
        }
        self.push_edit();
    }

    /// Pointer released: the drag is one undo step.
    pub fn crop_release(&mut self) {
        if let Some(edit) = self.edit.as_mut() {
            edit.drag = None;
            edit.stack.end_drag();
        }
        self.push_edit();
    }

    /// Arrow keys in the crop tab: move the frame 1 px (Shift: 10 px) of the original.
    pub fn crop_nudge(&mut self, dx: f64, dy: f64, big: bool) {
        let Some(edit) = self.edit.as_ref() else {
            return;
        };
        if edit.tab != Tab::Crop {
            return;
        }
        let state = edit.stack.current();
        let (fw, fh) =
            kinora_edit::geometry::frame_size(edit.full_size, state.orient, state.straighten);
        let step = if big { 10.0 } else { 1.0 };
        let rect = state
            .crop
            .nudged(dx * step / fw.max(1.0), dy * step / fh.max(1.0));
        self.apply_op(Op::Crop(rect), false);
    }

    /// `\` held / released: compare with the original.
    pub fn edit_compare(&mut self, on: bool) {
        if let Some(edit) = self.edit.as_mut()
            && edit.comparing != on
        {
            edit.comparing = on;
            self.request_preview();
        }
    }

    /// Enter: "apply" the crop, i.e. show the result in the Adjust tab.
    pub fn edit_enter(&mut self) {
        self.set_tab(Tab::Adjust);
    }

    // ------------------------------------------------------------------ leaving

    /// Esc / ← Back / Ctrl+Q / closing the window: asks first if there are unsaved edits.
    /// Returns `true` when the edit view is still open (a dialog is showing).
    pub fn request_leave_edit(&mut self, quit: bool) -> bool {
        let Some(edit) = self.edit.as_ref() else {
            return false;
        };
        if edit.saving.is_some() {
            return true;
        }
        if !edit.stack.has_unsaved_changes() || edit.stack.current().is_identity() {
            self.leave_edit_now();
            if quit {
                let _ = slint::quit_event_loop();
            }
            return false;
        }
        let name = edit.name.clone();
        let ready = edit.source.is_some();
        self.show_dialog(
            Dialog::Unsaved { quit },
            &format!("{} \"{name}\"?", tr("Save your changes to")),
            if ready {
                tr("Your edits are lost if you don't save them.")
            } else {
                tr("The photo is still loading; you can save in a moment.")
            },
            "",
            tr("Discard"),
            tr("Save a copy"),
        );
        true
    }

    /// Back to the viewer without asking.
    pub fn leave_edit_now(&mut self) {
        if let Some(edit) = self.edit.take()
            && edit.frames.0 > 0
        {
            tracing::info!(
                frames = edit.frames.0,
                avg_ms = format!("{:.1}", edit.frames.1 / f64::from(edit.frames.0)),
                "edit preview stats"
            );
        }
        if let Some(ui) = self.ui() {
            ui.set_editing(false);
            ui.invoke_focus_canvas();
        }
        self.push_state();
    }

    // ------------------------------------------------------------------ saving

    fn output_format(&self, source: &Source) -> OutputFormat {
        match source.default_format() {
            OutputFormat::Jpeg { .. } => OutputFormat::Jpeg {
                quality: u8::try_from(self.settings.jpeg_quality.clamp(1, 100))
                    .unwrap_or(kinora_edit::DEFAULT_JPEG_QUALITY),
            },
            other => other,
        }
    }

    /// "Save": replace the original (asks the first time).
    fn save_overwrite_asked(&mut self) {
        if !self.settings.confirm_overwrite {
            self.save_edit(true);
            return;
        }
        let Some(edit) = self.edit.as_ref() else {
            return;
        };
        let name = edit.name.clone();
        self.show_dialog(
            Dialog::Overwrite,
            &format!("{} \"{name}\"?", tr("Replace")),
            tr("The original is replaced by the edited photo. \"Save a copy\" keeps it."),
            tr("Don't ask again"),
            "",
            tr("Replace"),
        );
    }

    /// The overwrite question was answered "Replace".
    pub(super) fn confirm_overwrite(&mut self, dont_ask: bool) {
        if dont_ask {
            self.settings.confirm_overwrite = false;
            crate::settings_store::save(&self.settings_with_video());
        }
        self.save_edit(true);
    }

    /// Saves the edit (a copy, or over the original), then shows the saved file.
    pub(super) fn save_edit(&mut self, overwrite: bool) {
        let Some(edit) = self.edit.as_ref() else {
            return;
        };
        if edit.saving.is_some() {
            return;
        }
        let Some(source) = edit.source.clone() else {
            self.toast(tr("The photo is still loading; try again in a moment"));
            return;
        };
        if overwrite && !source.can_overwrite() {
            return;
        }
        let format = self.output_format(&source);
        let target = if overwrite {
            source.path().to_path_buf()
        } else {
            source.copy_path(format)
        };
        let state = edit.stack.current();
        let session = edit.id;
        let cancel = CancelToken::new();
        let options = RenderOptions {
            threads: self.edit_threads(),
            max_bytes: self.budgets.max_full_decode_bytes,
        };
        if let Some(edit) = self.edit.as_mut() {
            edit.saving = Some(cancel.clone());
            edit.save_progress = 0.0;
        }
        self.push_edit();
        let started = Instant::now();
        let last = Arc::new(AtomicU32::new(0));
        super::actions::run_off_ui(
            "edit-save",
            move || {
                let progress = move |p: f32| {
                    // Report whole percents only (the callback runs on render workers).
                    let percent =
                        kinora_core::geometry::to_px(f64::from(p.clamp(0.0, 1.0)) * 100.0);
                    if last.swap(percent, Ordering::Relaxed) != percent {
                        let _ = slint::invoke_from_event_loop(move || {
                            with_viewer(move |v| v.on_save_progress(session, percent));
                        });
                    }
                };
                kinora_edit::save(
                    &source, &state, &target, format, options, &cancel, &progress,
                )
                .map(|method| (target, method))
            },
            move |v, result| v.on_saved(session, overwrite, started.elapsed(), result),
        );
    }

    fn on_save_progress(&mut self, session: u64, percent: u32) {
        if let Some(edit) = self
            .edit
            .as_mut()
            .filter(|e| e.id == session && e.saving.is_some())
        {
            edit.save_progress = f32::from(u16::try_from(percent.min(100)).unwrap_or(100)) / 100.0;
            self.push_edit();
        }
    }

    fn on_saved(
        &mut self,
        session: u64,
        overwrite: bool,
        took: Duration,
        result: Result<(PathBuf, SaveMethod), EditError>,
    ) {
        let Some(edit) = self.edit.as_mut().filter(|e| e.id == session) else {
            return;
        };
        edit.saving = None;
        let quit_after = std::mem::take(&mut edit.quit_after_save);
        match result {
            Ok((target, method)) => {
                tracing::info!(path = %target.display(), ?method, ms = took.as_millis(), "edit saved");
                edit.stack.mark_saved();
                let original = edit.path.clone();
                self.leave_edit_now();
                let name = target
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if overwrite {
                    // The file changed under the same name: decode it again.
                    // (`forget` also drops the filmstrip thumbnail and pre-save decodes.)
                    self.forget(&original);
                    self.show_current();
                } else if let Some(item) = kinora_platform::folder::item_for(&target) {
                    self.folder.insert(item);
                    if let Some(index) = self.folder.position_of(&target) {
                        let _ = self.folder.navigate(kinora_core::folder::Nav::To(index));
                    }
                    self.sync_film();
                    self.show_current();
                }
                self.toast(&match method {
                    SaveMethod::LosslessJpeg => {
                        format!("{} {name} {}", tr("Saved"), tr("without quality loss"))
                    }
                    SaveMethod::Reencoded => format!("{} {name}", tr("Saved")),
                });
                if quit_after {
                    let _ = slint::quit_event_loop();
                }
            }
            Err(EditError::Cancelled) => {
                self.push_edit();
                self.toast(tr("Saving cancelled; the original is unchanged"));
            }
            Err(err) => {
                tracing::warn!(%err, "edit save failed");
                self.push_edit();
                self.toast(&format!("{}: {err}", tr("Couldn't save")));
            }
        }
    }

    /// Window close button with unsaved edits: ask, keep the window open.
    #[must_use]
    pub fn close_requested(&mut self) -> bool {
        self.edit.is_some() && self.request_leave_edit(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slider_keys_round_trip() {
        for a in Adjustment::ALL {
            assert_eq!(adjustment_for(&format!("{a:?}")), Some(a));
        }
        assert_eq!(adjustment_for("straighten"), None);
    }

    #[test]
    fn aspect_labels_round_trip() {
        for a in AspectPreset::ALL {
            assert_eq!(aspect_for(a.label()), a);
        }
        assert_eq!(aspect_for("nonsense"), AspectPreset::Free);
    }
}
