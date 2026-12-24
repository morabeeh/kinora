//! The edit state and the undo/redo stack (brief §5.7: non-destructive edit stack,
//! Ctrl+Z / Ctrl+Y, Reset).
//!
//! The whole edit is one small `Copy` value ([`EditState`]); the stack keeps a list of
//! snapshots (the "memento" pattern), so undo is just moving a cursor.

use crate::adjust::{Adjustment, Adjustments};
use crate::geometry::{CropRect, MAX_STRAIGHTEN};
use crate::orient::Orient;

/// Everything the user changed, applied to the decoded (already EXIF-oriented) image.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EditState {
    /// 90° turns and mirrors.
    pub orient: Orient,
    /// Straighten angle in degrees, −45…45 (positive turns the picture clockwise).
    pub straighten: f64,
    /// Crop in normalized coordinates of the straightened frame.
    pub crop: CropRect,
    /// Slider values.
    pub adjust: Adjustments,
}

impl EditState {
    /// `true` when nothing is changed.
    #[must_use]
    pub fn is_identity(&self) -> bool {
        self.orient.is_identity() && self.is_orientation_only()
    }

    /// `true` when the only change (if any) is 90° turns / mirrors. Such edits of a JPEG
    /// are saved losslessly by rewriting the EXIF orientation tag.
    #[must_use]
    pub fn is_orientation_only(&self) -> bool {
        self.straighten.abs() < 1e-6 && self.crop.is_full() && self.adjust.is_identity()
    }

    /// The state after one operation.
    #[must_use]
    pub fn with(self, op: Op) -> Self {
        let mut s = self;
        match op {
            Op::RotateRight => {
                s.orient = s.orient.then(Orient::ROTATE_RIGHT);
                s.crop = s.crop.rotated_right();
            }
            Op::RotateLeft => {
                s.orient = s.orient.then(Orient::ROTATE_LEFT);
                s.crop = s.crop.rotated_left();
            }
            Op::FlipHorizontal => {
                // A mirror reverses the direction of the straighten rotation.
                s.orient = s.orient.then(Orient::FLIP_HORIZONTAL);
                s.crop = s.crop.flipped_horizontal();
                s.straighten = -s.straighten;
            }
            Op::FlipVertical => {
                s.orient = s.orient.then(Orient::FLIP_VERTICAL);
                s.crop = s.crop.flipped_vertical();
                s.straighten = -s.straighten;
            }
            Op::Straighten(degrees) => {
                s.straighten = if degrees.is_finite() {
                    degrees.clamp(-MAX_STRAIGHTEN, MAX_STRAIGHTEN)
                } else {
                    0.0
                };
            }
            Op::Crop(rect) => s.crop = rect.clamped(),
            Op::Adjust(which, value) => s.adjust.set(which, value),
            Op::ResetAdjustments => s.adjust = Adjustments::default(),
            Op::ResetGeometry => {
                s.orient = Orient::IDENTITY;
                s.straighten = 0.0;
                s.crop = CropRect::FULL;
            }
            Op::ResetAll => s = Self::default(),
        }
        s
    }
}

/// One user action.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Op {
    /// Rotate 90° clockwise.
    RotateRight,
    /// Rotate 90° counter-clockwise.
    RotateLeft,
    /// Mirror left↔right.
    FlipHorizontal,
    /// Mirror top↔bottom.
    FlipVertical,
    /// Set the straighten angle (degrees, clamped to ±45).
    Straighten(f64),
    /// Set the crop rectangle.
    Crop(CropRect),
    /// Set one slider.
    Adjust(Adjustment, f32),
    /// All sliders back to 0.
    ResetAdjustments,
    /// Rotation, straighten and crop back to "none".
    ResetGeometry,
    /// Everything back to the original ("Reset").
    ResetAll,
}

/// Which consecutive operations merge into one undo step while dragging.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MergeKey {
    Straighten,
    Crop,
    Adjust(Adjustment),
}

impl Op {
    fn merge_key(self) -> Option<MergeKey> {
        match self {
            Self::Straighten(_) => Some(MergeKey::Straighten),
            Self::Crop(_) => Some(MergeKey::Crop),
            Self::Adjust(which, _) => Some(MergeKey::Adjust(which)),
            _ => None,
        }
    }
}

/// Most undo steps kept (each one is ~100 bytes).
pub const MAX_HISTORY: usize = 500;

/// Undo/redo history of [`EditState`] snapshots.
#[derive(Debug, Clone)]
pub struct EditStack {
    states: Vec<EditState>,
    cursor: usize,
    /// Set while a drag is in progress and the top entry may be replaced.
    merging: Option<MergeKey>,
    saved: EditState,
}

impl Default for EditStack {
    fn default() -> Self {
        Self::new()
    }
}

impl EditStack {
    /// An empty history at the original image.
    #[must_use]
    pub fn new() -> Self {
        Self {
            states: vec![EditState::default()],
            cursor: 0,
            merging: None,
            saved: EditState::default(),
        }
    }

    /// The current edit.
    #[must_use]
    pub fn current(&self) -> EditState {
        self.states.get(self.cursor).copied().unwrap_or_default()
    }

    /// Applies `op` as a new undo step. Returns `false` (and records nothing) when it
    /// changes nothing.
    pub fn apply(&mut self, op: Op) -> bool {
        self.merging = None;
        self.push(self.current().with(op))
    }

    /// Applies `op` while a slider or handle is being dragged: consecutive calls with the
    /// same slider (or crop / straighten) replace each other, so one drag = one undo step.
    /// Call [`EditStack::end_drag`] when the mouse is released.
    pub fn apply_dragging(&mut self, op: Op) -> bool {
        let key = op.merge_key();
        let next = self.current().with(op);
        if key.is_some() && key == self.merging && self.cursor > 0 {
            // Replace the step this drag started (compare against the state before it).
            let before = self
                .states
                .get(self.cursor - 1)
                .copied()
                .unwrap_or_default();
            if next == before {
                // Dragged back to where it started: the step disappears.
                self.states.truncate(self.cursor);
                self.cursor -= 1;
                self.merging = None;
            } else if let Some(top) = self.states.get_mut(self.cursor) {
                *top = next;
            }
            return true;
        }
        let changed = self.push(next);
        self.merging = if changed { key } else { None };
        changed
    }

    /// Ends a drag started with [`EditStack::apply_dragging`].
    pub fn end_drag(&mut self) {
        self.merging = None;
    }

    fn push(&mut self, next: EditState) -> bool {
        if next == self.current() {
            return false;
        }
        self.states.truncate(self.cursor + 1);
        self.states.push(next);
        if self.states.len() > MAX_HISTORY {
            self.states.remove(0);
        }
        self.cursor = self.states.len() - 1;
        true
    }

    /// "Reset": back to the original, as one undoable step.
    pub fn reset(&mut self) -> bool {
        self.apply(Op::ResetAll)
    }

    /// `true` if there is a step to undo.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        self.cursor > 0
    }

    /// `true` if there is a step to redo.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        self.cursor + 1 < self.states.len()
    }

    /// Undo one step. Returns `false` when there is nothing to undo.
    pub fn undo(&mut self) -> bool {
        self.merging = None;
        if self.can_undo() {
            self.cursor -= 1;
            true
        } else {
            false
        }
    }

    /// Redo one step. Returns `false` when there is nothing to redo.
    pub fn redo(&mut self) -> bool {
        self.merging = None;
        if self.can_redo() {
            self.cursor += 1;
            true
        } else {
            false
        }
    }

    /// Records that the current edit was saved (in place: the saved file is the new
    /// original, so the history starts over from it).
    pub fn mark_saved(&mut self) {
        self.saved = self.current();
    }

    /// `true` when leaving edit mode should ask "Save / Discard / Cancel".
    #[must_use]
    pub fn has_unsaved_changes(&self) -> bool {
        self.current() != self.saved
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_redo_walks_the_history() {
        let mut stack = EditStack::new();
        assert!(!stack.can_undo() && !stack.can_redo());
        assert!(stack.apply(Op::RotateRight));
        assert!(stack.apply(Op::Adjust(Adjustment::Contrast, 20.0)));
        assert!(stack.undo());
        assert_eq!(stack.current().orient, Orient::ROTATE_RIGHT);
        assert!(stack.current().adjust.is_identity());
        assert!(stack.redo());
        assert!((stack.current().adjust.get(Adjustment::Contrast) - 20.0).abs() < 1e-6);
        assert!(!stack.redo());
        assert!(stack.undo() && stack.undo() && !stack.undo());
        assert!(stack.current().is_identity());
    }

    #[test]
    fn a_new_step_drops_the_redo_branch() {
        let mut stack = EditStack::new();
        stack.apply(Op::RotateRight);
        stack.undo();
        stack.apply(Op::FlipHorizontal);
        assert!(!stack.can_redo());
        assert_eq!(stack.current().orient, Orient::FLIP_HORIZONTAL);
    }

    #[test]
    fn no_op_changes_are_not_recorded() {
        let mut stack = EditStack::new();
        assert!(!stack.apply(Op::ResetAll));
        assert!(!stack.apply(Op::Adjust(Adjustment::Warmth, 0.0)));
        assert!(!stack.can_undo());
    }

    #[test]
    fn a_drag_is_one_undo_step() {
        let mut stack = EditStack::new();
        for v in 1..=50u8 {
            stack.apply_dragging(Op::Adjust(Adjustment::Exposure, f32::from(v)));
        }
        stack.end_drag();
        for v in 1..=10u8 {
            stack.apply_dragging(Op::Adjust(Adjustment::Exposure, 50.0 + f32::from(v)));
        }
        stack.end_drag();
        assert!((stack.current().adjust.get(Adjustment::Exposure) - 60.0).abs() < 1e-6);
        assert!(stack.undo());
        assert!((stack.current().adjust.get(Adjustment::Exposure) - 50.0).abs() < 1e-6);
        assert!(stack.undo());
        assert!(stack.current().is_identity());
        assert!(!stack.can_undo());
    }

    #[test]
    fn dragging_a_different_slider_starts_a_new_step() {
        let mut stack = EditStack::new();
        stack.apply_dragging(Op::Adjust(Adjustment::Exposure, 10.0));
        stack.apply_dragging(Op::Adjust(Adjustment::Contrast, 10.0));
        stack.undo();
        assert!(stack.current().adjust.get(Adjustment::Contrast).abs() < 1e-6);
        assert!((stack.current().adjust.get(Adjustment::Exposure) - 10.0).abs() < 1e-6);
    }

    #[test]
    fn dragging_back_to_the_start_leaves_no_step() {
        let mut stack = EditStack::new();
        stack.apply_dragging(Op::Straighten(5.0));
        stack.apply_dragging(Op::Straighten(0.0));
        stack.end_drag();
        assert!(!stack.can_undo());
    }

    #[test]
    fn reset_is_undoable_and_unsaved_tracks_saves() {
        let mut stack = EditStack::new();
        assert!(!stack.has_unsaved_changes());
        stack.apply(Op::Straighten(3.0));
        assert!(stack.has_unsaved_changes());
        stack.mark_saved();
        assert!(!stack.has_unsaved_changes());
        assert!(stack.reset());
        assert!(stack.current().is_identity());
        assert!(stack.has_unsaved_changes());
        stack.undo();
        assert!((stack.current().straighten - 3.0).abs() < 1e-9);
    }

    #[test]
    fn history_is_capped() {
        let mut stack = EditStack::new();
        for i in 0..(MAX_HISTORY + 20) {
            stack.apply(if i % 2 == 0 {
                Op::RotateRight
            } else {
                Op::RotateLeft
            });
        }
        let mut undos = 0;
        while stack.undo() {
            undos += 1;
        }
        assert_eq!(undos, MAX_HISTORY - 1);
    }

    #[test]
    fn flip_negates_straighten_and_mirrors_crop() {
        let s = EditState::default()
            .with(Op::Straighten(10.0))
            .with(Op::Crop(CropRect::new(0.1, 0.2, 0.3, 0.4)))
            .with(Op::FlipHorizontal);
        assert!((s.straighten + 10.0).abs() < 1e-9);
        assert!((s.crop.x - 0.6).abs() < 1e-9 && (s.crop.y - 0.2).abs() < 1e-9);
        assert!(!s.is_orientation_only());
        let r = EditState::default()
            .with(Op::RotateLeft)
            .with(Op::FlipVertical);
        assert!(r.is_orientation_only() && !r.is_identity());
    }
}
