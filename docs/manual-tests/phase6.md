# Phase 6 manual checklist — basic editing

☁️ = verified in the cloud container (Linux, Xvfb 1366×768, Mesa llvmpipe) on 2026-12-24 by `xtask/scripts/headless-edit.sh` (10 checks, Normal **and** simulated Lite) and by hand-run screenshots. The test photo is synthetic (3000×2000 JPEG with EXIF make/model and GPS written by Pillow), so use your own camera and phone photos for the checks without ☁️.

Run a release build (`cargo build --release`, then `target/release/kinora <photo>`).

## Entering and the edit view
- [ ] ☁️ **E** (or Ctrl+E, or the top-bar **Edit** button) opens edit mode on a photo; the button isn't there for videos or broken files.
- [ ] ☁️ Edit bar: ← Back, the name, Undo, Redo, Reset, Save, **Save a copy**; side panel with Crop / Adjust; "W × H px" under the photo.
- [ ] ☁️ Opening is instant (the screen-sized preview); Save becomes available a moment later on big photos (the full original loads in the background).
- [ ] Looks right at 125 %, 150 %, 200 % scaling and in the light theme (not screenshotted yet for edit mode).

## Crop, rotate, straighten
- [ ] ☁️ Drag a corner or edge handle: the frame follows, the thirds grid shows while dragging, the size updates. Drag inside the frame to move it.
- [ ] Aspect presets (Original, Square, 4:3 … 4:5) reshape the frame around its centre and keep the shape while you drag a corner.
- [ ] ☁️ Rotate left/right (Shift+R / R) and flip turn the photo **and** the frame.
- [ ] Straighten slider (±45°): the photo rotates and is cropped so no empty corners show; double-click resets to 0°.
- [ ] Arrow keys move the frame by 1 px (Shift: 10 px) of the original.

## Adjust
- [ ] ☁️ Dragging a slider updates the preview smoothly (Lite: ≥ 15 fps measured as ≥ 46 fps in the simulation); one drag = one Undo step.
- [ ] Each of the seven sliders does what its name says on a real photo (brightness, exposure, contrast, highlights, shadows, saturation, warmth); double-click resets one.
- [ ] Hold **\\**: the original shows while held.
- [ ] ☁️ Ctrl+Z / Ctrl+Y undo and redo; Reset returns to the original.

## Saving
- [ ] ☁️ **Save a copy** (Ctrl+S) writes `photo (edited).jpg` next to the original and shows it; the original is byte-identical; EXIF/GPS kept (Info panel: camera, date, location); orientation correct in other apps (GIMP, Nemo thumbnails, Windows Photos).
- [ ] ☁️ A rotation-only edit of a JPEG is saved **without quality loss** (toast says so); check in another viewer that it is upright.
- [ ] ☁️ **Save** replaces the original after asking once ("Don't ask again" remembers it).
- [ ] ☁️ HEIC/AVIF: no Save button, note "Saved as a JPEG or PNG copy"; Save a copy writes a JPEG (PNG for transparent images).
- [ ] Settings → Viewing → JPEG quality is used for edited copies (compare file sizes at 75 and 100).
- [ ] A big photo (24 MP) shows "Saving… %" with a progress bar; **Cancel** stops it and the original is untouched.
- [ ] Pull the USB stick / fill the disk during a save: the original survives, no `.kinora-tmp` files are left.
- [ ] A wide-gamut photo (Display P3 from an iPhone, Adobe RGB from a camera) keeps its colours after an edit (ICC kept).

## Leaving
- [ ] ☁️ Esc / ← with unsaved edits asks **Save a copy / Discard / Cancel**; Discard leaves without saving.
- [ ] ☁️ Ctrl+Q with unsaved edits asks the same, then quits.
- [ ] The window's close button with unsaved edits asks the same (not scriptable here).

## Lite / low-end
- [ ] ☁️ All of the above in the simulated Lite setup (2 cores, software renderer).
- [ ] On a real 2-core PC with 2 GB: editing a 24 MP photo stays responsive; the export finishes (peak memory was 454 MB in the simulation).
