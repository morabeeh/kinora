# Phase 5 manual checklist — file actions & OS integration

☁️ = already verified in the cloud container (Linux, Xvfb 1366×768, Mesa llvmpipe, no GPU, no desktop session) on 2026-12-24, by `xtask/scripts/headless-file-actions.sh` (22 checks, Normal **and** simulated Lite: `--lite --renderer=software`, `taskset -c 0-1`). That script runs in a private sandbox: fake applications (`.desktop` files whose program logs its arguments), a temporary Trash, and fake `xdg-open`/`gsettings` that log instead of acting. So ☁️ proves Kinora's side (what it reads, writes and launches); the **real** file manager, wallpaper, clipboard managers and the Windows shell still need your PC. 🪟 = runs in the Windows CI job (unit tests against the real Windows shell, Recycle Bin and registry; the app itself is only started there).

Run a release build (`cargo build --release`, then `target/release/kinora <file>`).

## Open with (brief §5.6: "Open with → VLC works on Mint and Windows")
- [ ] ☁️ Top bar → **Open with** (wide window) or ⋯ → **Open with…**: the menu lists the apps registered for the type, the system default first and marked "Default", then "Choose another app…".
- [ ] ☁️ Choosing an app starts it with the file (`%f` gets a path, `%U` a `file://` URI); the menu closes and the keyboard keeps working.
- [ ] ☁️ The last 3 choices per type come first next time (saved in `settings.toml`, `[open-with]`).
- [ ] **Mint:** VLC, Celluloid, GIMP, Pix/Image Viewer appear for a JPEG; VLC/Celluloid for an MP4; **Open with → VLC** plays the video. Kinora itself is not listed.
- [ ] **Mint:** "Choose another app…" shows the desktop's own app chooser (xdg-desktop-portal). Not testable here: no portal in the container.
- [ ] **Windows 11:** the list matches Explorer's "Open with" submenu (Photos, Paint, VLC…); **Open with → VLC** works; "Choose another app…" shows Windows' own dialog. 🪟 The handler enumeration itself is tested in CI (a `.ini` file lists Notepad).
- [ ] The "This video may stutter — Open with VLC" hint starts VLC through the same mechanism (Mint and Windows).
- [ ] Flatpak apps (if you have any) appear and start.

## Delete → Trash, Undo (brief: "deleting goes to Trash and Undo restores it")
- [ ] ☁️ **Del** asks "Move … to the Trash?" (Enter = Move to Trash, Esc = Cancel, Tab/arrows move between Don't ask again, Cancel, Move to Trash). The next item is shown; the toast says **Moved to Trash · Undo** for 6 s.
- [ ] ☁️ **Ctrl+Z** (or Undo in the toast) puts the file back and shows it.
- [ ] ☁️ "Don't ask again" turns the confirmation off (Settings → General → Confirm before moving a file to the Trash turns it back on).
- [ ] **Mint:** the file appears in Nemo's Trash with its original location; "Restore" from Nemo also works; after Kinora's Undo it's gone from Nemo's Trash.
- [ ] **Mint:** a photo on a USB stick goes to the stick's own trash (`.Trash-1000`), and Undo works there. A drive without trash (e.g. read-only or FAT without permission): Kinora says "This drive has no Trash, so the file was kept" and keeps it.
- [ ] **Windows:** the file goes to the Recycle Bin; Ctrl+Z restores it. 🪟 Trash + restore of a temp file is tested in CI against the real Recycle Bin.
- [ ] Deleting a **video while it plays** works on Windows (mpv is stopped first so the file isn't locked).
- [ ] Under backend B (video in its own window) the dialog hides the video and playback pauses. ☁️ (picture checked in the cloud with `KINORA_VIDEO_BACKEND=window`)

## Rename (F2), Copy, Show in folder, wallpaper, Save as
- [ ] ☁️ **F2**: the name in the top bar becomes a field with the name (without extension) selected; Enter renames, Esc or clicking elsewhere cancels. The list re-sorts, the counter and title update, the photo stays.
- [ ] ☁️ Renaming to an existing name or to `a/b` shows a plain message and changes nothing.
- [ ] ☁️ **Ctrl+C** copies the image (full resolution, rotated as shown); **Ctrl+Shift+C** copies the path. Paste into GIMP / LibreOffice / Paint and a text editor to check. On Mint also check after closing Kinora (needs a clipboard manager; without one X11 drops the image when the app quits).
- [ ] ☁️ ⋯ → **Show in folder**: with a file manager on D-Bus (Nemo, Explorer, Finder) the file is **selected**; without one the folder opens (the cloud test covers only this fallback).
- [ ] ☁️ ⋯ → **Set as wallpaper**: JPEG/PNG directly, other formats (HEIC, AVIF, WebP…) converted to JPEG first; the picture is copied to Kinora's data folder. **Mint (Cinnamon)**, **Windows**: the desktop background really changes and survives renaming/deleting the original.
- [ ] **Ctrl+S** / ⋯ → **Save as / Convert…**: the system save dialog suggests the same name; choosing `.jpg`, `.png` or `.webp` writes that format with EXIF kept (check in the info panel). Settings → Viewing → JPEG quality applies. Not testable here (the save dialog needs a desktop portal).
- [ ] The error card (broken file) shows **Open with…** and **Show in folder**; Enter = Open with….

## Live folder updates, registration
- [ ] ☁️ Copy a photo into the open folder from Nemo/Explorer: it appears (counter goes up) within a second, without a rescan. Delete or rename one in the file manager: the list follows; if it was the shown one, the next item is shown.
- [ ] A camera import of hundreds of files is one update (no stutter while it copies).
- [ ] ☁️ Settings → General → **Set Kinora as default viewer…**: **Mint**: photos double-clicked in Nemo now open in Kinora (videos keep their app). **Windows**: Settings → Default apps opens on Kinora's page and you pick the types. Kinora is never made the default without this button.
- [ ] After the helper (or installing a package in Phase 7), Kinora appears in Nemo's / Explorer's "Open with" for photos and videos.

## Lite / low-end
- [ ] ☁️ All of the above in the simulated Lite setup (2 cores, CPU renderer): the same 22 checks pass.
- [ ] On a real 2-core PC: Copy of a 24 MP photo and wallpaper conversion stay responsive (they run on a helper thread).
