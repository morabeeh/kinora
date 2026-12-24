//! Crop frame interaction for edit mode (`UI_SPEC.md` §3.8): which part of the frame the
//! pointer grabbed, and the new rectangle while it is dragged (with an aspect-ratio lock).
//! Pure functions on normalized coordinates (0–1 of the shown, straightened frame), so they
//! are unit-tested without a window.

use kinora_edit::CropRect;

/// Smallest crop side (normalized) — the library clamps to its own minimum too.
const MIN_SIDE: f64 = 0.02;

/// What a press grabbed: some edges (a corner = two), or the whole frame (all `false`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "four independent edges; a corner grabs two of them"
)]
pub struct Grip {
    /// Left edge.
    pub left: bool,
    /// Right edge.
    pub right: bool,
    /// Top edge.
    pub top: bool,
    /// Bottom edge.
    pub bottom: bool,
}

impl Grip {
    /// Moving the whole frame.
    pub const MOVE: Self = Self {
        left: false,
        right: false,
        top: false,
        bottom: false,
    };

    fn is_move(self) -> bool {
        self == Self::MOVE
    }
}

/// What the pointer at (`px`, `py`) grabs, with a tolerance of (`tol_x`, `tol_y`) around
/// edges. `None` outside the frame (and away from its edges).
#[must_use]
pub fn grip_at(crop: CropRect, px: f64, py: f64, tol_x: f64, tol_y: f64) -> Option<Grip> {
    let (x0, x1) = (crop.x, crop.x + crop.width);
    let (y0, y1) = (crop.y, crop.y + crop.height);
    let in_rows = py >= y0 - tol_y && py <= y1 + tol_y;
    let in_cols = px >= x0 - tol_x && px <= x1 + tol_x;
    let near_left = (px - x0).abs() <= tol_x && in_rows;
    let near_right = (px - x1).abs() <= tol_x && in_rows;
    let near_top = (py - y0).abs() <= tol_y && in_cols;
    let near_bottom = (py - y1).abs() <= tol_y && in_cols;
    // On a very small frame both edges are "near": take the closer one.
    let left = near_left && (!near_right || (px - x0).abs() <= (px - x1).abs());
    let top = near_top && (!near_bottom || (py - y0).abs() <= (py - y1).abs());
    let grip = Grip {
        left,
        right: near_right && !left,
        top,
        bottom: near_bottom && !top,
    };
    if !grip.is_move() {
        return Some(grip);
    }
    (px > x0 && px < x1 && py > y0 && py < y1).then_some(Grip::MOVE)
}

/// The frame after dragging `grip` by (`dx`, `dy`) from `start`. `ratio`: width ÷ height in
/// normalized units (pixel ratio × frame height ÷ frame width) when an aspect preset is on.
#[must_use]
pub fn dragged(start: CropRect, grip: Grip, dx: f64, dy: f64, ratio: Option<f64>) -> CropRect {
    if grip.is_move() {
        let x = (start.x + dx).clamp(0.0, (1.0 - start.width).max(0.0));
        let y = (start.y + dy).clamp(0.0, (1.0 - start.height).max(0.0));
        return CropRect::new(x, y, start.width, start.height);
    }
    let (mut x0, mut x1) = (start.x, start.x + start.width);
    let (mut y0, mut y1) = (start.y, start.y + start.height);
    if grip.left {
        x0 = (x0 + dx).clamp(0.0, x1 - MIN_SIDE);
    }
    if grip.right {
        x1 = (x1 + dx).clamp(x0 + MIN_SIDE, 1.0);
    }
    if grip.top {
        y0 = (y0 + dy).clamp(0.0, y1 - MIN_SIDE);
    }
    if grip.bottom {
        y1 = (y1 + dy).clamp(y0 + MIN_SIDE, 1.0);
    }
    let Some(ratio) = ratio.filter(|r| r.is_finite() && *r > 0.0) else {
        return CropRect::new(x0, y0, x1 - x0, y1 - y0);
    };
    let horizontal = grip.left || grip.right;
    let vertical = grip.top || grip.bottom;
    let (mut width, mut height) = (x1 - x0, y1 - y0);
    if horizontal {
        height = width / ratio;
    } else if vertical {
        width = height * ratio;
    }
    // Keep inside the frame: shrink both sides together.
    let scale = (1.0 / width).min(1.0 / height).min(1.0);
    width *= scale;
    height *= scale;
    // Anchor: the opposite edge of a dragged edge, the centre on an undragged axis.
    let new_x = if grip.left {
        x1 - width
    } else if grip.right {
        x0
    } else {
        f64::midpoint(x0, x1) - width / 2.0
    };
    let new_y = if grip.top {
        y1 - height
    } else if horizontal && !vertical {
        f64::midpoint(y0, y1) - height / 2.0
    } else {
        y0
    };
    CropRect::new(
        new_x.clamp(0.0, (1.0 - width).max(0.0)),
        new_y.clamp(0.0, (1.0 - height).max(0.0)),
        width,
        height,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: f64 = 0.02;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> CropRect {
        CropRect::new(x, y, w, h)
    }

    fn close(a: CropRect, b: CropRect) -> bool {
        (a.x - b.x).abs() < 1e-9
            && (a.y - b.y).abs() < 1e-9
            && (a.width - b.width).abs() < 1e-9
            && (a.height - b.height).abs() < 1e-9
    }

    #[test]
    fn grips() {
        let c = rect(0.2, 0.2, 0.6, 0.6);
        let corner = grip_at(c, 0.2, 0.2, T, T).unwrap();
        assert!(corner.left && corner.top && !corner.right && !corner.bottom);
        let edge = grip_at(c, 0.8, 0.5, T, T).unwrap();
        assert!(edge.right && !edge.top && !edge.bottom && !edge.left);
        assert_eq!(grip_at(c, 0.5, 0.5, T, T), Some(Grip::MOVE));
        assert_eq!(grip_at(c, 0.05, 0.05, T, T), None);
        // Near an edge's line but beyond the frame's extent: nothing.
        assert_eq!(grip_at(c, 0.2, 0.95, T, T), None);
    }

    #[test]
    fn edges_and_moves_stay_inside() {
        let c = rect(0.2, 0.2, 0.6, 0.6);
        let right = Grip {
            right: true,
            ..Grip::default()
        };
        assert!(close(
            dragged(c, right, 0.5, 0.0, None),
            rect(0.2, 0.2, 0.8, 0.6)
        ));
        let left = Grip {
            left: true,
            ..Grip::default()
        };
        let shrunk = dragged(c, left, 0.9, 0.0, None);
        assert!(shrunk.width >= MIN_SIDE - 1e-9 && shrunk.x + shrunk.width <= 0.8 + 1e-9);
        assert!(close(
            dragged(c, Grip::MOVE, 0.5, -0.5, None),
            rect(0.4, 0.0, 0.6, 0.6)
        ));
    }

    #[test]
    fn aspect_lock() {
        let c = rect(0.1, 0.1, 0.4, 0.4);
        let corner = Grip {
            right: true,
            bottom: true,
            ..Grip::default()
        };
        // ratio 2 (normalized): dragging the corner right keeps width = 2 × height.
        let d = dragged(c, corner, 0.2, 0.0, Some(2.0));
        assert!((d.width / d.height - 2.0).abs() < 1e-9, "{d:?}");
        assert!((d.x - 0.1).abs() < 1e-9 && (d.y - 0.1).abs() < 1e-9);
        // Dragging the top edge with a lock keeps the bottom anchored.
        let top = Grip {
            top: true,
            ..Grip::default()
        };
        let d = dragged(c, top, 0.0, -0.05, Some(1.0));
        assert!((d.y + d.height - 0.5).abs() < 1e-9 && (d.width - d.height).abs() < 1e-9);
        // Growing past the frame shrinks both sides together.
        let d = dragged(rect(0.0, 0.0, 0.9, 0.45), corner, 0.5, 0.0, Some(2.0));
        assert!(d.x + d.width <= 1.0 + 1e-9 && d.y + d.height <= 1.0 + 1e-9);
        assert!((d.width / d.height - 2.0).abs() < 1e-6);
    }
}
