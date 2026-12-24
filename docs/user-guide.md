# Kinora user guide

Kinora is a photo and video viewer: open a file and flick through its folder. This guide covers everything it does. Press **?** or **F1** in Kinora at any time for the list of keyboard shortcuts.

Contents: [Opening files](#opening-files) · [Moving through a folder](#moving-through-a-folder) · [Zoom and pan](#zoom-and-pan) · [Panels and views](#panels-and-views) · [Videos](#videos) · [File actions](#file-actions) · [Editing photos](#editing-photos) · [Settings](#settings) · [Lite mode and the renderer](#lite-mode-and-the-renderer) · [Troubleshooting](#troubleshooting) · [Where Kinora keeps its files](#where-kinora-keeps-its-files) · [FAQ](#faq)

## Opening files

- **From your file manager:** right-click a photo or video → *Open with* → Kinora. To open photos with Kinora on a double-click, use Settings → General → **Set Kinora as default viewer…** (Linux: makes Kinora the default for photo types; Windows: opens the Default apps page, where you choose). Videos keep their current app. Installing Kinora never changes your defaults by itself.
- **In Kinora:** Ctrl+O (or **Open…** on the start screen or in the ⋯ menu), or drag a file onto the window. The start screen lists your recent files (up to 10).
- **From a terminal:** `kinora photo.jpg`.
- Opening a second file while Kinora is running shows it in the window that is already open (setting "Open new files in the same window"; `kinora --new-window file` always opens a new window).

Kinora then lists every photo and video of that folder, so you can move through it.

## Moving through a folder

| Do this | To |
|---|---|
| ← / →, PageUp / PageDown, mouse buttons 4 / 5, swipe sideways on a touchpad | previous / next item |
| Home / End | first / last item |
| the arrows at the left and right edge of the photo | previous / next item |
| F (or the filmstrip button) | the filmstrip: thumbnails of the folder; click one to jump there |
| F5 | slideshow (F5 or Esc stops it) |
| F11 or the full-screen button | full screen (Esc leaves) |
| a single click on the photo | hide / show the bars |

The position ("3 / 120") is shown in the top bar. Photos and videos are sorted with numbers in natural order (`img2` before `img10`); change the order in Settings → Viewing. When you reach the end of the folder, Kinora says so, or starts again at the other end if "Wrap around" is on. If another program adds, removes or renames files in the folder, the list updates by itself.

Kinora prepares the next and previous files while you look at one, so moving on is usually instant. Very large photos show a screen-sized version first.

## Zoom and pan

| Do this | To |
|---|---|
| mouse wheel (or Ctrl + wheel) | zoom at the pointer |
| + / −, or the zoom slider and buttons in the top bar | zoom in / out |
| Ctrl+0 | fit the photo to the window |
| Ctrl+1 | 100 % (one photo pixel per screen pixel, also on HiDPI screens) |
| double-click | switch between fit and 100 % |
| drag, or ↑ ↓ and Ctrl+← → | pan when zoomed in |
| R or Ctrl+R / Shift+R | rotate clockwise / counter-clockwise (the view only; see [Editing](#editing-photos) to save a rotation) |

If you prefer the wheel to go to the previous/next file, change **Mouse wheel** in Settings → Viewing; Ctrl + wheel always zooms. Small photos are shown at their real size unless "Enlarge small images" is on. Transparent images are shown on a checkerboard (or dark/light: Settings → Viewing).

**Animated** GIF, WebP and PNG files play automatically: Space pauses, `,` and `.` step one frame.

## Panels and views

- **Info panel** (I, Alt+Enter or the ⓘ button): file name, folder, size, date; dimensions and format; for camera photos the date taken, camera, lens, aperture, exposure, ISO and flash; the GPS position with a copy button. For videos: codec, resolution, frame rate and similar facts.
- **⋯ More** (top right): everything that doesn't fit the top bar at the current window width, plus Copy, Rename, Show in folder, Save as / Convert, Set as wallpaper, Slideshow, Keyboard shortcuts and Settings.
- **Keyboard shortcuts** (?, F1) and **Settings** (Ctrl+,). Esc always closes the innermost thing (a menu, a panel, full screen).
- Everything can be reached with the keyboard: Tab moves the focus, Enter or Space activates.

## Videos

Videos are part of the same folder list as photos. They start playing when you open them (setting "Play videos automatically").

| Do this | To |
|---|---|
| Space or K, or a click on the play button | play / pause |
| J / L, Shift+← / → | skip back / forward (10 s; change in Settings → Video) |
| ↑ / ↓ | volume |
| M | mute |
| `,` / `.` (while paused) | one frame back / forward |
| `[` / `]` / Backspace | slower / faster / normal speed |
| V / A | next subtitle track / next audio track |
| S | save the current frame as a PNG next to the video (`clip frame 1-23.png`) |
| double-click | full screen |

The transport bar has the same controls: the seek bar (hover to see the time), skip buttons, previous/next file, play/pause, volume, speed, loop, subtitle and audio track menus, save frame and full screen. Subtitle files with the same name as the video (`clip.srt` next to `clip.mp4`) are loaded automatically. Volume and mute are remembered.

By default ← / → go to the previous/next file, as for photos; turn on "Arrow keys seek inside videos" in Settings → Video to seek with them instead.

**"This video may stutter on this PC."** If a file is clearly too heavy for the computer (for example a 4K HEVC video on a 2-core PC without hardware decoding), or playback drops many frames, Kinora shows this note with an **Open with VLC** button. It never refuses to play; the note goes away with ✕. The button opens the video in VLC if VLC is installed ("Open with" finds it); otherwise you see "VLC doesn't seem to be installed".

## File actions

| Action | How | Notes |
|---|---|---|
| **Open with** | top-bar button (wide windows) or ⋯ | Apps registered for the file type; your last 3 choices come first, the system default is marked. "Choose another app…" opens the system's app chooser where there is one. On macOS (v1.1) only the default app. |
| **Move to Trash** | Del or the 🗑 button | Asks first (turn off in Settings → General or with "Don't ask again"), then shows the next item. **Undo** in the toast (6 seconds) or **Ctrl+Z** puts it back. Linux: your desktop's Trash (also on USB drives); Windows: the Recycle Bin; macOS: the Trash, without Undo. Kinora never deletes a file permanently. |
| **Rename** | F2 or ⋯ → Rename | Edit the name in the top bar (the extension stays unselected); Enter renames, Esc or a click elsewhere cancels. |
| **Copy** | Ctrl+C | Copies the full-size image to the clipboard. |
| **Copy file path** | Ctrl+Shift+C | |
| **Show in folder** | ⋯ → Show in folder | Opens the file manager with the file selected (where the file manager supports it). |
| **Set as wallpaper** | ⋯ → Set as wallpaper | Linux: Cinnamon, GNOME, MATE and KDE; Windows. Kinora keeps a copy of the picture in its data folder, so moving or deleting the original doesn't break the wallpaper. |
| **Save as / Convert** | Ctrl+S or ⋯ | Save the photo as JPEG, PNG or WebP (choose by the name's extension). EXIF and the colour profile are kept; the JPEG quality is set in Settings → Viewing. |

Damaged or unsupported files show a card "Can't open this file" with the reason and **Open with…** / **Show in folder** buttons.

## Editing photos

Press **E** (or Ctrl+E, or **Edit** in the top bar) on a photo. The edit bar at the top has Back, Undo, Redo, Reset, **Save** and **Save a copy**; the panel on the right has two tabs:

- **Crop** (C): drag the corners or edges of the frame (a rule-of-thirds grid shows while you drag), or move the whole frame with the arrow keys (Shift: 10× faster). Aspect ratio presets: Free, Original, Square, 4:3, 3:2, 16:9, 9:16, 4:5. Rotate left/right (R / Shift+R), flip horizontally/vertically, and **Straighten** up to ±45°. Enter shows the cropped result. The size of the result is shown below the photo.
- **Adjust** (A): Brightness, Exposure, Contrast, Highlights, Shadows, Saturation and Warmth. Double-click a slider to reset it.

Hold **`\`** to compare with the original. Ctrl+Z / Ctrl+Y (or Ctrl+Shift+Z) undo and redo every step.

**Saving**
- **Save a copy** (Ctrl+S) writes `photo (edited).jpg` next to the original (`photo (edited 2).jpg` if that exists) and leaves the original untouched.
- **Save** replaces the original. It asks once before overwriting. It is offered for still JPEG, PNG and WebP photos; other formats (HEIC, AVIF, JPEG XL, TIFF, GIF…) are always saved as a JPEG copy, or PNG if the photo has transparency, and animated files as a still copy of their first frame (the edit bar says so).
- Saving is atomic: the new file is written next to the old one and swapped in only when it is complete, so a crash or full disk never leaves a half-written photo. EXIF (with GPS), XMP and the colour profile are kept; the orientation tag is reset because the pixels are now upright.
- **Lossless rotation:** if you only rotated or flipped a JPEG, Kinora saves it without re-encoding, so no quality is lost.
- After saving, the saved file is shown. A progress bar with Cancel appears for large photos.

If you leave edit mode (Esc, Back, Ctrl+Q or closing the window) with unsaved changes, Kinora asks: **Save a copy** (default), **Discard** or **Cancel**.

## Settings

Ctrl+, or ⋯ → Settings. Changes apply at once and are saved; some take effect the next time Kinora starts (it says so under the setting).

**General**

| Setting | |
|---|---|
| Theme | System, Light or Dark. The photo area always stays dark. |
| Open new files in the same window | One Kinora window; opening another file reuses it. Next start. |
| Confirm before moving a file to the Trash | |
| Default viewer | **Set Kinora as default viewer…** (see [Opening files](#opening-files)) |

**Viewing**

| Setting | |
|---|---|
| Sort by | Name, Date modified, Date taken, Size or Type |
| Descending order | |
| Wrap around at the ends of the folder | |
| Mouse wheel | Zoom, or Previous / next. Ctrl + wheel always zooms. |
| Enlarge small images to fit the window | |
| Background of transparent images | Checkerboard, Dark or Light |
| Slideshow: seconds per photo | 2, 4, 8, 15 or 30 |
| Slideshow: random order | |
| Slideshow: play videos to the end | Otherwise a video gets the same time as a photo. |
| JPEG quality when saving | 75, 85, 92 or 100, for Save as and edited copies. WebP is always saved without loss. |

**Video**

| Setting | |
|---|---|
| Play videos automatically | |
| Skip back / forward by | 5, 10, 15 or 30 s |
| Arrow keys seek inside videos | Off: ← / → go to the previous/next file, as for photos. |

**Performance**

The card at the top shows what Kinora found: the hardware tier ("Your PC: basic / standard / fast graphics"), whether Lite mode is on and why, cores, RAM, graphics driver, renderer and video output.

| Setting | |
|---|---|
| Lite mode | Automatic, On or Off. Fewer effects and smaller memory budgets for older PCs. |
| Animations | System (follows your desktop's "reduce motion" setting), On or Off. Always off in Lite mode. |
| Renderer | Automatic, Hardware (GPU) or Software (CPU). Next start. |
| Video output | Automatic, Texture, Window or Software. Next start. |
| Hardware video decoding | Next start. |
| Image cache | Automatic, 128 MB, 256 MB, 512 MB or 1 GB. Next start. |

**Reset all settings** puts everything back to the defaults.

**About** shows the version and licence, and **Copy diagnostics**: one line with version, OS, tier, Lite mode, renderer, graphics, video output, cores and RAM — paste it into bug reports.

## Lite mode and the renderer

Kinora is meant to run smoothly on old PCs too (2 cores, 2 GB RAM, no working graphics driver).

- **Tiers.** At start-up Kinora sorts the PC into a tier: *basic graphics* (no GPU acceleration, less than 3 GB RAM, or 2 cores or fewer), *standard* or *fast*. The tier decides how many files are prepared ahead, how much memory the caches use and how many decoding threads run.
- **Lite mode** turns on automatically on the basic tier, and whenever the UI is drawn by the software renderer. It uses solid colours instead of translucency and shadows, no animations, smaller caches, pauses filmstrip thumbnails while you move quickly, and plays videos with lighter settings (mpv's fast profile, simpler scaling, dropping frames instead of falling behind). Photos look exactly the same: Kinora scales them itself, with the same result on every renderer.
- **Renderer fallback.** Kinora normally draws its window with the GPU (Skia on Windows/macOS, OpenGL on Linux). If the graphics driver can't create a window, Kinora restarts itself with its CPU (software) renderer. If it finds that the "GPU" is only a software driver (such as Mesa llvmpipe), it turns Lite mode on at once and uses the software renderer from the next start. After an update Kinora tries the GPU again.
- **Video output** is chosen the same way: Texture (video drawn inside the Kinora window with OpenGL), Window (mpv draws into its own child window — the smoothest on Windows; the bars then stay visible) or Software (decoded on the CPU at reduced size, the last resort). If one fails, Kinora tries the next.

You can override each choice in Settings → Performance, or for one run with the switches below.

## Troubleshooting

**Switches** (for testing; normal use doesn't need them):

| Switch | What it does |
|---|---|
| `kinora --renderer=software` / `--renderer=hardware` | Use the CPU or GPU renderer for this run (overrides the setting). |
| `kinora --lite` | Force Lite mode for this run. |
| `kinora --new-window` | Open a new window even if Kinora is already running. |
| `SLINT_BACKEND=winit-software kinora` | Force the CPU renderer through the UI toolkit itself (PowerShell: `$env:SLINT_BACKEND="winit-software"; kinora`). |
| `KINORA_VIDEO_BACKEND=texture\|window\|software kinora` | Force a video output for this run. |
| `KINORA_CONFIG_DIR=/some/folder kinora` | Use another folder for settings, data and logs (a fresh start, or a portable setup). |
| `RUST_LOG=debug kinora` | More detail in the log (`info` is the default). |
| `LIBGL_ALWAYS_SOFTWARE=1 kinora` | (Linux) Mesa's software OpenGL; Kinora then picks the software renderer. |

**Common problems**

- *The window is black, flickers, or resizing stutters:* set Settings → Performance → Renderer to **Software** (or start once with `--renderer=software`), and report your graphics card.
- *Videos are black or don't play:* try another Video output (Window, then Software). On Linux make sure `libmpv2` is installed (the `.deb` installs it).
- *HEIC photos say "a codec is missing":* on Linux install `libheif-plugin-libde265` (the `.deb` depends on it).
- *Kinora feels slow on an old PC:* check that Lite mode is on (Settings → Performance) and the image cache is "Automatic".
- *Start from scratch:* Settings → Performance → Reset all settings, or delete `settings.toml` (below).

When reporting a bug, please include **Settings → About → Copy diagnostics** and the end of the newest log file.

## Where Kinora keeps its files

| | Settings (`settings.toml`) | Logs (`kinora.<date>.log`, the last 7 days) | Data (wallpaper copy) |
|---|---|---|---|
| Linux | `~/.config/kinora/` | `~/.local/share/kinora/logs/` | `~/.local/share/kinora/` |
| Windows | `%APPDATA%\Kinora\config\` | `%LOCALAPPDATA%\Kinora\data\logs\` | `%APPDATA%\Kinora\data\` |
| macOS | `~/Library/Application Support/Kinora/` | `~/Library/Application Support/Kinora/logs/` | `~/Library/Application Support/Kinora/` |

(On Linux, `$XDG_CONFIG_HOME` and `$XDG_DATA_HOME` are respected.) With `KINORA_CONFIG_DIR` set, everything goes into that folder: `settings.toml`, `logs/` and `data/`. Kinora keeps no database or catalogue of your photos, and sends nothing anywhere.

## FAQ

**Does Kinora play HEVC (H.265) videos and open HEIC photos?**
Yes. Videos are played by libmpv with FFmpeg's decoders; HEIC photos are decoded by libheif with libde265. On Linux these come from your distribution (the `.deb` installs them); the Windows installer bundles them as separate libraries. With "Hardware video decoding" on, your graphics chip decodes HEVC when it can; otherwise the CPU does, which can be too slow for 4K on old PCs (see the next question). HEVC may be covered by patents in some countries; Kinora relies on the same libraries as other media players.

**What does "This video may stutter on this PC — Open with VLC" mean?**
Kinora estimated (or measured) that this PC can't decode the file smoothly — typically 4K, or HEVC/AV1/VP9 above 720p on a weak CPU without hardware decoding. Kinora still plays it; the button just offers a player that may cope better. If VLC isn't installed, use **Open with** to choose another app.

**Windows says "Windows protected your PC" (SmartScreen).**
The installer isn't code-signed yet. Click **More info → Run anyway**. Check that you downloaded it from the project's GitHub releases page.

**macOS says Kinora "can't be opened because Apple cannot check it" (Gatekeeper).**
The macOS build is an unsigned preview (full macOS support comes with v1.1). Right-click (or Ctrl-click) Kinora in Applications → **Open** → **Open**; macOS remembers the choice. It currently needs `brew install mpv libheif`.

**Can Kinora delete files permanently?**
No. Delete always moves to the Trash / Recycle Bin, and Undo (or Ctrl+Z) brings the file back.

**Does Kinora change my photos when I rotate them in the viewer?**
No. R / Shift+R in the viewer only turn the view. Rotations are saved only from edit mode, with Save or Save a copy.

**Why is the edited file a JPEG when my original is HEIC (or AVIF, JPEG XL, TIFF)?**
Kinora only writes JPEG, PNG and WebP, so it saves a copy as JPEG (or PNG if the photo has transparency) and leaves the original as it is.

**Does Kinora use the internet?**
No. No update checks, no telemetry, no accounts, no cloud. Your settings and log files stay on your computer.
