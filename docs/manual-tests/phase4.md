# Phase 4 manual checklist — UI polish & design system

☁️ = already verified in the cloud container (Linux, Xvfb 1366×768, Mesa llvmpipe, no GPU, no audio) on 2026-12-23. 🪟/🍎 = verified on the GitHub Windows/macOS runners (the app starts, renders a photo with Skia and with the software renderer, and quits). Everything else needs a real PC. Run a release build (`cargo build --release`, then `target/release/kinora <file>`).

Screenshots from the cloud runs: `phase4/normal-dark.jpg` (GPU look), `phase4/lite-dark.jpg` (software renderer / Lite), `phase4/lite-light.jpg` (light theme), `phase4/scaling-125-150-200.jpg`. Re-create them with `xtask/scripts/headless-ui-shots.sh` (see its header).

## Look and layout (every platform)
- [ ] ☁️ Start without a file: start screen with Open… (Ctrl+O) and, after you have opened files, up to 5 recent files.
- [ ] ☁️ Open a photo: top bar (name, `12 / 240`, zoom − slider % +, rotate, fit, info, filmstrip, ⋯, full screen); edge arrows appear near the left/right edge.
- [ ] ☁️ Click the photo: the bars hide; move to the top or bottom edge: they come back. F11: full screen with hidden chrome; move the mouse: it appears; 2.5 s still: it hides, and so does the pointer.
- [ ] ☁️ F: filmstrip; thumbnails appear lazily; the current item is framed and centred; click a thumbnail to go there. The setting is remembered.
- [ ] ☁️ I (or Alt+Enter): info panel with file, image and camera data; GPS as coordinates with a Copy button (paste somewhere to check). The photo refits left of the panel.
- [ ] ☁️ ⋯: Open…, Rotate counter-clockwise, Slideshow, Keyboard shortcuts, Settings. Click outside or Esc closes it.
- [ ] ☁️ ? or F1: shortcuts overlay; Esc closes it.
- [ ] ☁️ F5: slideshow in full screen (interval from Settings → Viewing); Esc or F5 stops it. Videos play to the end first (setting).
- [ ] ☁️ A broken file shows the error card with name, size and folder; navigation keeps working.
- [ ] ☁️ Video: transport bar with Fluent icons; `[` `]` speed, Backspace 1×, V/A cycle subtitle/audio tracks, S saves a frame. With backend B the bars are solid and the video sits between them.
- [ ] ☁️ Tooltips appear after ~0.6 s over any button, with the shortcut.
- [ ] Hover feedback and press feedback feel right on a real mouse; nothing flickers.

## Settings (Ctrl+, or ⋯ → Settings)
- [ ] ☁️ Five sections; every control changes the setting at once (theme, sort order, wheel, transparency, slideshow, video options); renderer/video output/cache/single-instance say "Restart Kinora to apply this change".
- [ ] ☁️ Performance shows the tier card: "basic graphics" on a PC without a usable GPU driver, "standard graphics" otherwise; with Lite mode on because of the software renderer it says so.
- [ ] Settings → Performance on your Mint PC (Intel iGPU) shows **standard graphics**, renderer **hardware** — and on a Lite-tier PC **basic graphics / Lite mode on**.
- [ ] ☁️ Reset all settings works (recent files and window placement are kept).
- [ ] ☁️ About: Copy diagnostics puts one line of versions/tier/renderer on the clipboard.

## Theme, scaling, motion
- [ ] ☁️ Theme Light / Dark / System: bars, panels, menus and Settings follow; the photo area stays dark.
- [ ] System theme follows the desktop's light/dark switch on Mint (Cinnamon) and Windows 11.
- [ ] ☁️ Display scaling 125 %, 150 %, 200 % (cloud: `SLINT_SCALE_FACTOR`): nothing is clipped at 1366×768; buttons move into ⋯ at smaller widths. On your PC: the OS scaling setting.
- [ ] Reduce motion: Cinnamon *System Settings → Effects* off (or GNOME "Animations" off) / Windows *Settings → Accessibility → Visual effects → Animation effects* off → no chrome fades. Settings → Performance → Animations overrides it.
- [ ] Windows high contrast: Kinora switches to solid fills and stronger borders.

## Keyboard and accessibility
- [ ] ☁️ Tab moves through the toolbar with a visible accent ring; Enter/Space presses the focused button; shortcuts still work while a button has focus.
- [ ] Screen reader: Orca (Mint) / Narrator or NVDA (Windows) announce the buttons with their names (e.g. "Zoom in, button"), the sliders with values, and toasts. **Not verifiable in the cloud** (AccessKit didn't register on the container's AT-SPI bus).

## Lite / software renderer
- [ ] ☁️ `--lite` or Settings → Lite mode On: square edge arrows and thumbnails, solid bars with 1-px borders, no fades; the layout doesn't move when switching.
- [ ] A real old PC (2 cores, no GPU driver): the UI stays responsive; thumbnails load after you stop navigating.

## Known limits (Phase 4)
- Backend A (video as GL texture) **sometimes shows black under Mesa llvmpipe** — the Phase 3 build does the same (2 of 4 runs), so it predates Phase 4. A is not used on software GL by default. **Check A on the Mint PC's Intel GPU** with `KINORA_VIDEO_BACKEND=texture` (5 starts, 5 pictures?).
- The Linux release binary is **31.4 MB**, inside the **32 MB** budget the owner set on 2026-12-24 (was 30 MB); Windows 38.2 MB / 40, macOS 27.3 MB.
- "Modified" in the info panel is UTC (local time needs time-zone data); the colour-profile name isn't shown yet.
- Filmstrip video cells have no poster frame (v1.x).
