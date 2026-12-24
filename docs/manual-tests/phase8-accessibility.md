# Phase 8 — accessibility checklist (owner, real PCs)

Nothing here was tested with a real screen reader. ☁️ = the same thing was checked in the cloud
container through the AT-SPI tree (what Orca reads) with `xtask/scripts/headless-a11y.sh`
(Linux, Xvfb, release build, 2026-12-24) — it shows the names and roles are there, not what a
screen reader actually says. Findings and their numbers (F1…): `docs/accessibility-audit.md`.

Use a release build (`cargo build --release`, then `target/release/kinora <file>`) and a
folder with a few photos, one video and one broken file (e.g. a truncated `.heic` from
`test_data/images`). Expected announcements are approximate: each screen reader words roles
and states its own way ("toggle button, pressed", "not checked"…).

## A. Start the screen reader

**Orca on Linux Mint 22 (Cinnamon)**
1. Menu → Preferences → Accessibility → turn on **Screen reader** (or run `orca &` in a terminal;
   `orca -s` opens its settings). Orca is part of Mint's default install; if it's missing,
   that's your call to install it (`sudo apt install orca`).
2. The Orca key is **Insert** (desktop layout) or **Caps Lock** (laptop layout).
   Orca+H = learn mode, Orca+Q = quit Orca.
3. Optional, to read what was said: Orca settings → Speech → keep "Speak" on; there's no
   speech log window, so note what you hear.

**NVDA on Windows 11**
1. Install/start NVDA (nvaccess.org) — your choice, nothing in Kinora needs it installed.
2. NVDA+N → Tools → **Speech viewer**: every announcement is also written there (copy it into
   your notes). The NVDA key is Insert (or Caps Lock in laptop layout).
3. Kinora uses Skia by default on Windows; repeat sections B–D once with
   `$env:SLINT_BACKEND="winit-software"` (software renderer) if time allows.

## B. Viewer, keyboard only (both screen readers)

- [ ] ☁️ Start Kinora without a file. Announced: window "Kinora"; Tab → "Open a file, button,
  Ctrl+O"; Tab → "More options, button" (collapsed); Tab → "Full screen, button, F11".
- [ ] ☁️ Open a photo. Window title "beach.jpg – Kinora" is read.
- [ ] ☁️ Tab from the canvas: "Previous, button, ←", "Next, button, →", "Zoom out", "Zoom,
  slider, 100 %", "Toggle fit and 100 %", "Zoom in", "Rotate clockwise, R", "Fit to window,
  Ctrl+0".
- [ ] **Known issue F1** (☁️ reproduced under Xvfb): the next Tab should reach "Move to Trash,
  Del", "Edit, E", "Info, toggle button, I", "Open with another app" (collapsed), "Filmstrip,
  toggle button, F", "More options" (collapsed), "Full screen". In the cloud Tab jumped back
  to the canvas after Fit (or after Move to Trash). **Write down exactly where Tab goes on your
  PC** (Mint and Windows) — this decides whether it's a Slint bug we must work around.
- [ ] Shift+Tab from the canvas walks backwards through the top bar (cloud: stuck on "Full
  screen" — note what happens).
- [ ] With focus on a top-bar button: a 2-px accent ring is visible; Enter and Space press it;
  shortcuts (←/→, +/−, I, F) still work.
- [ ] ← / → change the photo: the screen reader reads the new window title (file name).
  (The canvas image's name/description "12 / 240" is only read if you move to it.)
- [ ] I: Info panel. Tab reaches "Close, Esc" and "Copy coordinates"; reading the panel
  (Orca: Orca+↓ in browse/flat review; NVDA: NVDA+↓ say all / object navigation) gives
  section headings and "Label: value" rows.
- [ ] ⋯ More (click it or Tab to it): the button says expanded; menu rows are buttons with
  their shortcut in the text.
- [ ] Delete: dialog. Announced title/message; Tab cycles "Don't ask again, toggle button, not
  pressed" (if shown) → "Cancel" → "Move to Trash"; Space on the check box toggles it and the
  state is read; Esc cancels; Enter confirms → toast "Moved to Trash" is announced by itself
  (live region) → Ctrl+Z undoes. **Check that each Tab inside the dialog is spoken** (the
  dialog keeps one focus holder whose name changes: ☁️ the tree shows it; whether Orca/NVDA
  speak the change is the open question of F9).
- [ ] ? : shortcuts overlay; Tab reaches "Close, Esc".
- [ ] Error file: the card's title and message are read when you move to it; Enter = "Open
  with…".

## C. Settings (Ctrl+,)

- [ ] ☁️ Ctrl+, : focus moves into the page ("Settings"); Tab → "Back, Esc" → tabs "General,
  selected" … "About" → the section's controls (radio buttons "System/Light/Dark", switches
  with their setting names, buttons). Nothing from the viewer behind is reachable.
- [ ] ☁️ Enter/Space on a section tab opens that section; its first control follows with Tab.
- [ ] Space on a switch toggles it and the new state is read; Enter/Space on a choice selects it.
- [ ] Esc closes Settings; focus is back on the viewer (←/→ work right away).

## D. Video

- [ ] Open the video. Tab: "Seek, slider, 0:42 / 3:15" → transport buttons ("Play/Pause,
  Space", "Back 10 seconds, J"…) → "Mute, toggle button, M" → "Volume, slider, 80 %".
- [ ] With Seek focused, ←/→ seek by 5 %; with Volume focused, ←/→ change it by 5 % (and the
  value is read).
- [ ] **Known issue F1**: Tab should continue to "Playback speed" (collapsed), "Loop this
  video", "Subtitles", "Audio track", "Save current frame as image", "Full screen", then the
  top bar. Note where it stops on your PC.
- [ ] Speed menu (press [ or ] or click Speed): the chips are buttons; Tab reaches them; the
  current speed says checked; Enter picks one.
- [ ] Elapsed / duration texts read the time.

## E. Edit mode (E on a photo)

- [ ] ☁️ Tab: "Back to the viewer, Esc" → "Crop / Adjust" (radio) → aspect choices → "Rotate
  left/right, Flip…" → "Straighten, slider, 0°". Undo/Redo/Save are skipped while disabled.
- [ ] ←/→ on a slider change it (Shift ×10, Home resets); the value is read.
- [ ] After a change, Tab reaches Undo, Reset, "Save a copy, Ctrl+S"; while saving,
  "Saving…, progress" with its percentage.

## F. Without a screen reader (both OSes)

- [ ] Whole app with the keyboard only (no mouse): open a file (Ctrl+O), browse, zoom, info,
  delete + undo, rename (F2), settings, edit + save a copy, video play/seek/volume. Note
  anything you could only do with the mouse.
- [ ] Every focused control shows a visible ring (Normal and Lite look, light and dark theme).
  Light theme: the ring on the edge arrows / start-screen button is dark blue on the dark
  canvas and hard to see (audit C1 — tell us if you agree with the proposed fix).
- [ ] OS "reduce motion" on (Mint: Accessibility → "Reduce animations"? / Windows: Settings →
  Accessibility → Visual effects → Animation effects off): the top bar no longer slides, the
  edge arrows don't fade.
- [ ] Windows: a high-contrast theme (Settings → Accessibility → Contrast themes): Kinora uses
  solid fills and thicker borders.
- [ ] Text size: Mint "Text scaling factor" / Windows "Text size" larger: Kinora's text does
  **not** follow yet (audit F18); display scale (125 %/150 %) does.
