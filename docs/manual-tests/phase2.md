# Phase 2 manual test checklist — core image viewer

Run each block in a **normal** session and again in **forced Lite** (`kinora --lite --renderer=software`).
Mark ✅ / ❌ and note the machine (Mint PC, Windows dev PC, …). Logs: `~/.local/share/kinora/logs/` (Linux),
`%LOCALAPPDATA%\kinora\data\logs\` (Windows).

Already verified in the cloud (Ubuntu 24.04 container, Xvfb, no GPU): the items marked ☁️. Everything else needs a real desktop.

## Opening
- [ ] Nemo / Explorer: right-click a JPEG → Open With → Kinora opens it (the window appears within about ¼ s).
- [ ] ☁️ Command line: `kinora photo.jpg` opens the photo.
- [ ] Drag a file from the file manager onto the window: it opens. (Not testable headless.)
- [ ] Ctrl+O / "Open…" shows the native file dialog. Picking a file opens it. (Not testable headless.)
- [ ] ☁️ Single instance: with Kinora open, open another file from the file manager. The **same** window shows it, and comes to the front (some window managers only flash the taskbar entry). `--new-window` opens a second window instead.
- [ ] ☁️ Empty start (`kinora` with no file) shows the "Open a photo" screen.

## Formats (folder `test_data/images` plus your own photos)
- [ ] ☁️ JPEG (incl. phone photos with EXIF rotation: portrait photos stand upright), PNG (transparency shows a checkerboard), WebP, GIF, BMP, TIFF.
- [ ] ☁️ HEIC (iPhone), AVIF, JPEG XL, SVG.
- [ ] ☁️ Animated GIF / WebP / APNG play. Space pauses, `,` and `.` step frames.
- [ ] ☁️ Damaged file (`truncated-*`) and a 0-byte file show a friendly error card, and the app keeps working.
- [ ] ☁️ A video file shows the "video comes in Phase 3" card.
- [ ] A huge panorama (≥ 100 MP) opens quickly at fit, then gets sharp when you zoom in.
- [ ] Wide-gamut photo (iPhone Display P3): colours look like in other viewers, not washed out.

## Navigation (a folder of ≥ 500 mixed photos)
- [ ] ☁️ → / ← / PgDn / PgUp, Home / End. The edge arrows (hover near the left/right edge) do the same.
- [ ] Holding → flicks through quickly, **without visible delay** and without stalls (eye test).
- [ ] ☁️ At the last image: "End of folder" toast (wrap-around off).
- [ ] Order matches the file manager's natural order (`IMG_2.jpg` before `IMG_10.jpg`).
- [ ] Touchpad two-finger horizontal swipe goes to next/previous.

## Zoom & pan
- [ ] Mouse wheel zooms at the cursor (the default setting). `+` / `−` and the top-bar buttons zoom around the centre.
- [ ] ☁️ Ctrl+0 = fit, Ctrl+1 = 100 % (one image pixel per screen pixel; check at 125 %/150 % display scaling!).
- [ ] Double-click toggles fit ↔ 100 % at the clicked point.
- [ ] Drag pans when zoomed in. The arrow keys pan when zoomed in (Ctrl+←/→ always pans).
- [ ] Zoomed-out image looks smooth (no shimmering or jagged edges), and 100 % looks crisp.
- [ ] ☁️ R / Shift+R rotate the view.
- [ ] F11 fullscreen, Esc leaves it.
- [ ] Resizing the window keeps the image fitted, without stutter (Phase 1's weak spot: compare normal vs `--renderer=software`).

## Lite / hardware detection
- [ ] ☁️ On a PC without working GPU drivers (or `LIBGL_ALWAYS_SOFTWARE=1`), the log says "software OpenGL detected: Lite mode on". The next start uses the software renderer.
- [ ] The log line `hardware profile tier=…` names the expected tier for this PC.
- [ ] Forced Lite: no animations or translucency, and everything still works.

## Robustness
- [ ] ☁️ Ctrl+Q / Ctrl+W quit. Settings (window size, sort) are kept at the next start.
- [ ] Delete or rename the current file in the file manager while it is open: no crash. (Live folder updates come in Phase 5.)
- [ ] A screen reader (Orca / Narrator) reads the top-bar buttons. (Full accessibility pass: Phase 4.)
