# Kinora UI specification (Phase 4, step 1)

Status: **not reviewed by the owner yet.** On 2026-12-23 the owner asked to proceed without waiting for their approval, so the recommendations **R** in §0 (D1–D16) were adopted as defaults and implemented in Phase 4. Each one can still be changed after the owner's review. D17 (Windows default renderer) was decided by the owner on 2026-12-24: Skia, with automatic fallback to the software renderer. Where the build differs from the first draft, §12 says how and why.

Sources: `PROJECT_BRIEF.md` §5 (features), §6 (visual and UX design), §7.6 (Lite mode), §10 (budgets); `docs/HANDOFF-phase4.md` §3 (facts learned in Phases 2 and 3); ADR 0002 (video backends A/B/C) and ADR 0004 (renderer fallback and Lite mode).

How to read the wireframes: each box is a window of **1366 × 768 at 100 % scaling**. One character is about 14 px wide and about 30 px tall, so the boxes are 98 columns wide. Native window decorations (title bar, window buttons) are drawn by the OS above the box and are not shown. Every screen has a **Normal** variant (GPU renderer, Typical/High tier) and a **Lite** variant (software renderer, or Lite mode switched on). Where the Lite variant only swaps effects, the wireframe is the same and the differences are listed under it; where the layout differs, both are drawn.

Contents: [0 Decisions](#0-decisions-for-the-owner) · [1 Principles](#1-principles) · [2 Layout system](#2-layout-system) · [3 Screens](#3-screens-and-states) · [4 Shortcuts](#4-keyboard-shortcuts) · [5 Theme tokens](#5-theme-tokens) · [6 Icons](#6-icons) · [7 Motion](#7-motion) · [8 Accessibility](#8-accessibility) · [9 Translation](#9-translation) · [10 Phase map](#10-what-phase-4-builds-and-what-later-phases-fill-in) · [11 Acceptance checks](#11-how-phase-4-will-be-checked)

---

## 0. Decisions for the owner

Each has a recommendation (**R**). Answer "approve all" or list the numbers you want changed.

| # | Question | Recommendation | Alternative |
|---|---|---|---|
| D1 | Window decorations | **R: native OS title bar** on all platforms. Brief §6 allows a custom title bar only if it behaves correctly everywhere; on X11/Cinnamon, Wayland/GNOME and Windows that means re-implementing snapping, double-click maximise, drag areas and the Windows 11 snap menu. Not worth it for v1. | Custom title bar merged with the top bar (saves 30 px height). |
| D2 | Default theme | **R: "System"** (follow the OS light/dark setting), and the **viewer canvas stays dark in both themes** (photos look best on dark; brief §6). Light theme changes bars, panels, menus, settings. | Default "Dark"; or a light canvas in the light theme (as Windows Photos does). |
| D3 | Accent colour | **R: fixed Kinora accent** (blue, §5) in v1. Slint 1.18 does not expose the OS accent; reading it ourselves needs per-OS code (Windows registry/UISettings, no standard on Cinnamon). Revisit in v1.x. | Read the OS accent on Windows only. |
| D4 | Chrome over the image | **R: chrome overlays the canvas** (image and video fit the *whole* window; top bar and transport float over them and auto-hide), as in Windows Photos. Under backend B the bars are solid and the video sits between them (it can't be overlaid). | Image always fits *between* the bars (nothing ever covered, but the image jumps in size when chrome hides). |
| D5 | Subtitles under the overlaid transport bar (A/C) | **R: set mpv `sub-margin-y`** to the transport height while the bar is shown, back to the default when it hides. The video itself doesn't move. | Refit the video above the bar while it is shown (picture jumps). |
| D6 | Filmstrip | **R: reserves space** (the canvas shrinks by 96 px while it is on; it is a deliberate toggle with F, not auto-shown). It still auto-hides with the rest of the chrome in full screen. | Overlay like the top bar. |
| D7 | Info panel | **R: side panel, 320 px, reserves space** (the image/video refits to the left of it). Works the same for all backends, including B. | Floating overlay panel. |
| D8 | Menus (⋯ More, Open with, speed, tracks) under backend B | **R: under backend B only, menus open in the right side-panel slot** (like the info panel; the video narrows while it is open). Under A/C they are normal drop-down menus (`PopupWindow`). The speed/audio/subtitle chips stay inline in the transport bar (as today). | Hide the native video window while any menu is open (video disappears for a moment). |
| D9 | Modal dialogs (delete confirm, unsaved edits, shortcuts overlay) under backend B | **R: pause playback and hide the native video window** while the dialog is open; show it again when the dialog closes. Dialogs are rare, so the flicker is acceptable. | Draw dialogs only in the top bar area (too small for the shortcuts overlay). |
| D10 | Edge arrows under backend B | **R: not shown over the video** (they would be hidden under the native window). Previous/next stay in the transport bar and on the keyboard. | Inset the native window by 64 px on each side so the arrows fit beside it. |
| D11 | Zoom control in the top bar | **R: `[−] [slider] [27 %] [+]`** at wide widths; the slider is dropped below 1100 px logical width, the − / + buttons stay. Clicking the % label toggles fit ↔ 100 %. | Only − % + (no slider). |
| D12 | Top bar contents and overflow at 1366 × 768 | **R: as in §2.3.** Delete and Edit are always visible; at 125 % scaling and up, Open with, Rotate and Filmstrip move into ⋯. | — |
| D13 | Icons | **R: Fluent UI System Icons (MIT), 20 px "regular" SVGs** (and "filled" for toggles that are on), a pinned subset copied into `crates/kinora_app/ui/icons/` with the licence; added by hand to `THIRD_PARTY_NOTICES.md`. Not a new Cargo dependency. | The Fluent icon *font* (one TTF; fewer files, but font glyphs render less predictably in the software renderer). |
| D14 | Translations | **R: Slint "bundled translations"**: `.po` files under `crates/kinora_app/translations/`, compiled into the binary by `slint-build` (`with_bundled_translations`), language picked from the OS locale at start (`slint::select_bundled_translation`). No gettext runtime on Windows. English only in v1, plumbing complete. | Runtime gettext (`.mo` files next to the binary; needs libintl on Windows). |
| D15 | Reduce motion | **R: animations follow the OS** where Kinora can read it (GNOME/Cinnamon `org.gnome.desktop.interface enable-animations`, Windows `SPI_GETCLIENTAREAANIMATION`), plus a setting "Animations: System / On / Off". Lite mode always means off. | Setting only, no OS detection. |
| D16 | Settings page form | **R: full-window page** (replaces the viewer, like Windows Photos), left navigation with 5 sections (§3.10). Esc or ← Back returns to the exact item. | A dialog window. |
| D17 | Windows default renderer — **decided by the owner 2026-12-24: Skia** | **R: Skia (GPU), automatic fallback to software** as decided in Phase 1 (CLAUDE.md). The older Windows numbers (software ≈ 128 ms / 83 MB, Skia ≈ 350 ms / 300 MB first pixel / RSS) say software starts faster; the UI in this spec looks right in both. Owner to decide after the Windows check. | Software by default on Windows, Skia opt-in. |

---

## 1. Principles

1. **The image or video is the hero.** Chrome is quiet, translucent (Normal) or solid (Lite), and gets out of the way: one click on the canvas or 2.5 s idle in full screen hides it.
2. **Never delay the picture.** No animation runs before the first pixel; navigation never waits for a fade (brief §6).
3. **No layout shifts between items.** Bars, panels and the filmstrip keep their size when the item changes. Only the canvas content changes.
4. **One layout, two finishes.** Lite is the same layout with flat finishes (solid fills, 1-px borders, square corners where the software renderer can't clip, no motion). It is designed to look intentional, not broken.
5. **Keyboard first.** Every action has a key or is reachable with Tab; focus is always visible.
6. **Backend B is a hard constraint.** Under backend B (native mpv child window), nothing Slint draws can be over the video rectangle. Every overlay in this spec says what it does under B.

---

## 2. Layout system

### 2.1 Sizes (logical px; Slint scales them by the OS scale factor)

| Element | Size | Notes |
|---|---|---|
| Top bar | 48 px high | was 44 px; 48 fits 32 px buttons with 8 px padding |
| Bar button | 36 × 32 px, icon 20 px | label buttons (`Edit`, `Open…`) grow to fit text |
| Edge arrow | 48 px circle (Lite: 48 px square, 1-px border) | 16 px from the window edge, centred vertically in the canvas |
| Transport bar | 88 px (+ 40 px when a chip row is open) | seek row 28 px + button row 40 px + padding |
| Filmstrip | 96 px high | thumbnails 72 × 72 px, 8 px gap, current item has a 2-px accent frame |
| Side panel (info, menus under B, edit) | 320 px wide | 360 px for the edit panel |
| Toast | 40 px high, max 480 px wide | 32 px above the bottom chrome |
| Dialog | 400–520 px wide | centred |
| Focus ring | 2 px accent, 2 px offset | always visible on keyboard focus |
| Minimum window | 640 × 400 | unchanged |

### 2.2 Width classes (logical width of the window)

1366 px at 100 % = 1366 logical (**Wide**); at 125 % = 1093 (**Medium**); at 150 % = 911 (**Medium**); at 200 % = 683 (**Narrow**).

| Class | Logical width | Changes |
|---|---|---|
| Wide | ≥ 1100 | everything in §2.3 visible |
| Medium | 800–1099 | zoom slider hidden; Open with, Rotate, Filmstrip move to ⋯; transport hides the speed and loop buttons into a `⋯` chip row |
| Narrow | < 800 | counter moves under the file name (2-line title); Edit becomes an icon; transport hides volume slider (mute button stays), audio/subtitles/screenshot go into the `⋯` chip row; info panel overlays (can't reserve 320 px) — under B it narrows the video as usual |

### 2.3 Top bar order (left → right)

```
[file name ………… elided]  12 / 240 │ [−][━━●━━][27 %][+] [⟳] [Fit] │ [Delete] [Edit] [Info] [Open with ▾] [Filmstrip] [⋯] [⛶]
```

- ⋯ **More** always contains: Open… (Ctrl+O), Rotate counter-clockwise, Copy, Copy file path, Rename, Show in folder, Save as / Convert, Set as wallpaper, Slideshow, Keyboard shortcuts, Settings. Items that are not built yet (Phase 5/6) are hidden, not greyed out.
- The overflowed buttons (Medium/Narrow) appear at the top of ⋯, above a separator, in the same order.
- On a video, the zoom group, Rotate and Edit are hidden (not disabled), so the bar doesn't look broken.

---

## 3. Screens and states

### 3.1 Empty start screen

Shown when Kinora starts without a file.

```
┌────────────────────────────────────────────────────────────────────────────────────────────────┐
│  Kinora                                                                         [⚙] [⋯]        │ ← top bar (no auto-hide here)
├────────────────────────────────────────────────────────────────────────────────────────────────┤
│                                                                                                │
│                                                                                                │
│                                                                                                │
│                                         ╭──────────╮                                           │
│                                         │  [image] │   (app icon, 64 px)                       │
│                                         ╰──────────╯                                           │
│                                   Open a photo or video                                        │
│                               ┌──────────────────────────┐                                     │
│                               │  [folder]  Open…  Ctrl+O │   ← primary button, focused         │
│                               └──────────────────────────┘                                     │
│                                or drop a file onto this window                                 │
│                                                                                                │
│                                 Recent                                                         │
│                                 [img] beach-2026.jpg          ~/Pictures/Summer                │
│                                 [vid] birthday.mkv            ~/Videos                         │
│                                 [img] scan-004.png            ~/Documents                      │
│                                                                                                │
│                                                                                                │
│                                Press ? for keyboard shortcuts                                  │
└────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- Recent: up to 5 items from `Settings::recent`; missing files are dropped silently. The list is hidden when empty. Enter on a row opens it.
- **Drag-and-drop hover** (any screen): a 2-px dashed accent frame inset 16 px around the canvas, and the text "Drop to open". Lite: solid 2-px frame.
- **Lite:** identical layout. Primary button: solid accent fill, square-ish 4-px corners kept (no clipping involved); no hover fade.

### 3.2 Viewer – image (Normal)

Chrome shown (after mouse movement):

```
┌────────────────────────────────────────────────────────────────────────────────────────────────┐
│ beach-2026.jpg   12 / 240  [−][━━●━━][27 %][+] [⟳][Fit] │ [🗑][Edit][ⓘ][Open with ▾][▦][⋯][⛶] │ ← top bar, translucent, shadow below
│▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔▔│ ← 2-px busy line (only while decoding)
│                  ┌───────────────────────────────────────────────────────────┐                 │
│                  │                                                           │                 │
│                  │                                                           │                 │
│   ╭───╮          │                                                           │          ╭───╮  │
│   │ ‹ │          │                      the image, fitted                    │          │ › │  │ ← edge arrows (on hover near edge)
│   ╰───╯          │                  (to the whole window, D4)                │          ╰───╯  │
│                  │                                                           │                 │
│                  │                                                           │                 │
│                  │                                                           │                 │
│                  └───────────────────────────────────────────────────────────┘                 │
│                                                                                                │
└────────────────────────────────────────────────────────────────────────────────────────────────┘
```

Chrome hidden (single click on the canvas, or 2.5 s idle in full screen): only the image; the cursor hides too in full screen. Moving the mouse brings the chrome back; a key press does not (except Tab, which shows it and moves focus).

With the filmstrip on (F):

```
┌────────────────────────────────────────────────────────────────────────────────────────────────┐
│ beach-2026.jpg   12 / 240  [−][━━●━━][27 %][+] [⟳][Fit] │ [🗑][Edit][ⓘ][Open with ▾][▦][⋯][⛶] │
│                                                                                                │
│                       ┌─────────────────────────────────────────────┐                          │
│   ╭───╮               │                                             │               ╭───╮      │
│   │ ‹ │               │             image, refitted above           │               │ › │      │
│   ╰───╯               │               the filmstrip (D6)            │               ╰───╯      │
│                       │                                             │                          │
│                       └─────────────────────────────────────────────┘                          │
│                                                                                                │
├────────────────────────────────────────────────────────────────────────────────────────────────┤
│ ‹ ┌────┐ ┌────┐ ┌────┐ ┌────┐ ┌────┐ ┏━━━━┓ ┌────┐ ┌────┐ ┌────┐ ┌────┐ ┌────┐ ┌────┐ ┌────┐  › │ ← filmstrip, 96 px
│   │    │ │    │ │ ▶  │ │    │ │    │ ┃ 12 ┃ │    │ │    │ │ ▶  │ │    │ │    │ │    │ │    │    │   current = accent frame,
│   └────┘ └────┘ └────┘ └────┘ └────┘ ┗━━━━┛ └────┘ └────┘ └────┘ └────┘ └────┘ └────┘ └────┘    │   videos show a ▶ badge
└────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- Filmstrip: lazy thumbnails (grey placeholder first), current item auto-scrolled to the centre, wheel scrolls horizontally, click opens, Enter opens the focused one, ←/→ move focus inside it while it has focus.
- **Loading state**: the previous image (or the cached thumbnail, scaled) stays, the 2-px busy line runs. Never a blank canvas between items.
- **End of folder** (wrap-around off): toast "Last item in the folder" / "First item in the folder", 1.5 s.
- **Transparency**: checkerboard (8 px squares, `checker-a`/`checker-b` tokens) behind transparent images.

### 3.3 Viewer – image (Lite)

```
┌────────────────────────────────────────────────────────────────────────────────────────────────┐
│ beach-2026.jpg   12 / 240  [−][━━●━━][27 %][+] [⟳][Fit] │ [🗑][Edit][ⓘ][Open with ▾][▦][⋯][⛶] │ ← solid bar-background-lite
├────────────────────────────────────────────────────────────────────────────────────────────────┤ ← 1-px bar-border instead of shadow
│                  ┌───────────────────────────────────────────────────────────┐                 │
│                  │                                                           │                 │
│   ┌───┐          │                                                           │          ┌───┐  │
│   │ ‹ │          │                     the image, fitted                     │          │ › │  │ ← square arrows, 1-px border,
│   └───┘          │                                                           │          └───┘  │   appear/disappear instantly
│                  │                                                           │                 │
│                  └───────────────────────────────────────────────────────────┘                 │
└────────────────────────────────────────────────────────────────────────────────────────────────┘
```

Lite differences: solid bar fills (no alpha blending over the image), 1-px borders instead of shadows, edge arrows square with a border, chrome shows/hides instantly, no cross-fade between items, filmstrip thumbnails square with a 1-px frame (no rounded clipping) and loaded only while the user isn't navigating (brief §7.6). Layout is identical, so switching Lite on or off never moves anything.

### 3.4 Viewer – video, backends A and C (overlay layout)

```
┌────────────────────────────────────────────────────────────────────────────────────────────────┐
│ birthday.mkv   13 / 240                                   │ [🗑][ⓘ][Open with ▾][▦][⋯][⛶]      │ ← top bar (no zoom/rotate/edit on videos)
│                                                                                                │
│████████████████████████████████████████████████████████████████████████████████████████████████│
│████████████████████████████████████████████████████████████████████████████████████████████████│
│███████████████████████████████████  video, fitted to the whole window  █████████████████████████│
│████████████████████████████████████████████████████████████████████████████████████████████████│
│████████████████████████████████████████████████████████████████████████████████████████████████│
│████████████████████████████  subtitle line, lifted by sub-margin-y (D5)  ███████████████████████│
│                                                                                                │
├────────────────────────────────────────────────────────────────────────────────────────────────┤
│ 0:42  ━━━━━━━━━━━━━━━━━━━━━━━━━━●────────────────────────────────────────────────────── 3:15  │ ← seek: progress, buffered (lighter), hover time tip
│ [⏮][↺10][ ▶ ][10↻][⏭]                       [🔊][━━━●─] [1×][🔁] [CC][♪] [📷] [⛶]             │ ← transport, translucent, 88 px
└────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- The transport bar auto-hides with the top bar (brief §5.5). It never hides while paused, while the pointer is over it, or while one of its chip rows is open.
- Chip row (speed, audio, subtitles) opens *above* the button row, inside the bar (height + 40 px), as today:
  ```
  │ Speed:                                              (0.25×)(0.5×)(0.75×)[1×](1.25×)(1.5×)(2×) ✕ │
  ```
- Edge arrows: as for images (A/C draw over the video).
- **Stutter hint** (brief §7.6): a toast above the transport bar, "This video may stutter on this PC. [Open with VLC] [✕]". Stays until dismissed or the item changes.
- Poster handoff: until the first video frame arrives, the previous photo or the thumbnail stays (no black flash), with the busy line.
- **Lite (normally backend C, or A on a weak GPU):** same layout; solid bars; seek thumb and track square; no fade; chrome hide is instant. Backend C draws at reduced size (≤ 854 × 480) and Slint scales it up — no visual change in the layout.

### 3.5 Viewer – video, backend B (native window; controls outside the video)

```
┌────────────────────────────────────────────────────────────────────────────────────────────────┐
│ birthday.mkv   13 / 240   ⚠ May stutter on this PC [Open with VLC][✕] │ [🗑][ⓘ][Open with ▾][⋯][⛶]│ ← solid top bar; hints and toasts live here
├────────────────────────────────────────────────────────────────────────────────────────────────┤
│████████████████████████████████████████████████████████████████████████████████████████████████│
│████████████████████████████████████████████████████████████████████████████████████████████████│ ← native mpv window: exactly the
│████████████████████████████████   video (mpv letterboxes inside)   ████████████████████████████│   rectangle between the bars
│████████████████████████████████████████████████████████████████████████████████████████████████│   (no edge arrows over it, D10)
│████████████████████████████████████████████████████████████████████████████████████████████████│
│████████████████████████████████████████████████████████████████████████████████████████████████│
├────────────────────────────────────────────────────────────────────────────────────────────────┤
│ 0:42  ━━━━━━━━━━━━━━━━━━━━━━━━━━●────────────────────────────────────────────────────── 3:15  │ ← solid transport bar below the video
│ [⏮][↺10][ ▶ ][10↻][⏭]                       [🔊][━━━●─] [1×][🔁] [CC][♪] [📷] [⛶]             │
└────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- Bars are solid (they sit next to, not over, the video), so Normal and Lite look the same apart from shadows → borders.
- Auto-hide under B: in full screen the bars hide and Rust grows the native window to the full screen; when they come back, Rust shrinks it again (`top-bar-height` / `transport-height` out properties, as today). Not in windowed mode (avoids resizing the native window on every mouse move).
- ⋯ More, Open with ▾, and Info open in the right side-panel slot (D8):
  ```
  ├───────────────────────────────────────────────────────────────────┬────────────────────────────┤
  │█████████████████████████████████████████████████████████████████████│ More                    ✕ │
  │███████████████████  video, narrowed while the panel is open  ███████│ Open…            Ctrl+O    │
  │█████████████████████████████████████████████████████████████████████│ Copy file path   Ctrl+⇧+C  │
  │█████████████████████████████████████████████████████████████████████│ Show in folder             │
  │█████████████████████████████████████████████████████████████████████│ Keyboard shortcuts      ?  │
  │█████████████████████████████████████████████████████████████████████│ Settings                   │
  ├───────────────────────────────────────────────────────────────────┴────────────────────────────┤
  ```
- Filmstrip under B: shown below the transport bar (the native window shrinks by 96 px).

### 3.6 Error card

The navigation, top bar and filmstrip still work; only the canvas shows the card.

```
┌────────────────────────────────────────────────────────────────────────────────────────────────┐
│ broken.heic   14 / 240                                              │ [🗑][ⓘ][Open with ▾][⋯][⛶] │
│                                                                                                │
│                                                                                                │
│                     ╭────────────────────────────────────────────────────╮                     │
│   ╭───╮             │  [image-off]  Can't open this file                 │             ╭───╮   │
│   │ ‹ │             │                                                    │             │ › │   │
│   ╰───╯             │  The file is damaged or incomplete.                │             ╰───╯   │
│                     │  broken.heic · 2.4 MB · ~/Pictures/Summer          │                     │
│                     │                                                    │                     │
│                     │                     [Open with…]  [Show in folder] │                     │
│                     ╰────────────────────────────────────────────────────╯                     │
│                                                                                                │
└────────────────────────────────────────────────────────────────────────────────────────────────┘
```

- Card: 480 px max width, 24 px padding, radius 8, shadow (Normal) / 1-px border (Lite). Title uses `error` colour; message in plain words from `kinora_decode` errors; the file line is dimmed.
- Variants by cause (same layout, different icon/title): unsupported format ("Kinora can't show this kind of file"), too large ("This image is too large to open on this PC" — Lite memory budget), file gone ("This file was moved or deleted"), video that mpv couldn't play.
- Buttons: Open with… and Show in folder (Phase 5). Enter opens "Open with…"; Tab reaches both buttons.

### 3.7 Info panel (I or Alt+Enter)

```
┌────────────────────────────────────────────────────────────────────────────────────────────────┐
│ beach-2026.jpg   12 / 240 [−][27 %][+] [Fit] │ [🗑][Edit][ⓘ*][Open with ▾][⋯][⛶]                 │ ← ⓘ shown "on" (filled icon)
├────────────────────────────────────────────────────────────────────┬───────────────────────────┤
│                                                                    │ Info                    ✕ │
│                                                                    │ File                      │
│          ┌──────────────────────────────────────────────┐          │  beach-2026.jpg           │
│   ╭───╮  │                                              │  ╭───╮   │  ~/Pictures/Summer        │
│   │ ‹ │  │       image, refitted left of the panel      │  │ › │   │  4.8 MB · JPEG            │
│   ╰───╯  │                    (D7)                      │  ╰───╯   │ Image                     │
│          │                                              │          │  4032 × 3024 · 12.2 MP    │
│          └──────────────────────────────────────────────┘          │  sRGB IEC61966-2.1        │
│                                                                    │  Taken 2026-07-14 18:02   │
│                                                                    │ Camera                    │
│                                                                    │  Pixel 9 · 6.9 mm         │
│                                                                    │  f/1.7 · 1/250 s · ISO 50 │
│                                                                    │  Flash: off               │
│                                                                    │ Location                  │
│                                                                    │  52.37° N, 4.89° E [Copy] │
└────────────────────────────────────────────────────────────────────┴───────────────────────────┘
```

- Width 320 px, scrolls vertically; section headings in `text-dim`, small caps not used (translation-safe). Values are selectable text where Slint allows it; otherwise each section has Copy.
- Video variant: File (name, folder, size, container), Video (resolution, frame rate, codec, bitrate), Audio (codec, channels, language), Duration.
- Missing values are left out, not shown as "—". GPS: plain coordinates + Copy, **no map** (brief §5.8).
- The panel is open across items until closed. Medium width: zoom slider already hidden, so the bar still fits. Narrow: panel overlays the canvas (Normal: shadow; Lite: solid with border) — except under B (§3.5).
- **Lite:** same layout, panel solid `panel-background`, 1-px left border.

### 3.8 Edit – crop (Phase 6 builds it; layout fixed now)

```
┌────────────────────────────────────────────────────────────────────────────────────────────────┐
│ [← Back]  beach-2026.jpg            [↶][↷] [Reset]                  [Save ▾]  [ Save a copy ]  │ ← edit bar replaces the top bar
├───────────────────────────────────────────────────────────────┬────────────────────────────────┤
│                                                               │ ┌────────┬────────┐            │
│     ┌───────────────────────────────────────────────┐         │ │ Crop * │ Adjust │            │ ← tabs
│     │░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░│         │ └────────┴────────┘            │
│     │░░░░●━━━━━━━━━━━━━━━━●━━━━━━━━━━━━━━━━━●░░░░░░░│         │ Aspect ratio                   │
│     │░░░░┃          ┊           ┊           ┃░░░░░░░│         │ (Free)(Original)(Square)       │
│     │░░░░●┈┈┈┈┈┈┈┈┈┈┊┈┈┈┈┈┈┈┈┈┈┈┊┈┈┈┈┈┈┈┈┈┈┈●░░░░░░░│         │ (4:3)(3:2)(16:9)(9:16)(4:5)    │
│     │░░░░┃          ┊           ┊           ┃░░░░░░░│         │                                │
│     │░░░░●┈┈┈┈┈┈┈┈┈┈┊┈┈┈┈┈┈┈┈┈┈┈┊┈┈┈┈┈┈┈┈┈┈┈●░░░░░░░│         │ Rotate  [⟲ 90°] [⟳ 90°]        │
│     │░░░░┃          ┊           ┊           ┃░░░░░░░│         │ Flip    [⇆] [⇅]                │
│     │░░░░●━━━━━━━━━━━━━━━━●━━━━━━━━━━━━━━━━━●░░░░░░░│         │ Straighten       0.0°          │
│     │░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░│         │ ─────────────●─────────────    │
│     └───────────────────────────────────────────────┘         │                                │
│                      3024 × 2016 px                           │                                │
└───────────────────────────────────────────────────────────────┴────────────────────────────────┘
```

- ░ = dimmed area outside the crop (50 % black); ● = 8 handles (12 px, 24 px hit area); rule-of-thirds lines (┈) only while dragging. Arrow keys nudge the focused edge/handle 1 px (Shift: 10 px).
- `Save ▾` holds "Save (overwrite)" (asks once, brief §5.7). HEIC/AVIF originals show a note under the buttons: "Saved as a JPEG copy".
- **Lite:** dim area is solid `#000000` at 50 % → replaced by a 1-px accent crop frame and a solid 60 % dark fill drawn as four rectangles (no blending over the image needed for the frame; the fill is the only blend). Handles square. No grid fade.

### 3.9 Edit – adjust (Phase 6)

```
┌────────────────────────────────────────────────────────────────────────────────────────────────┐
│ [← Back]  beach-2026.jpg            [↶][↷] [Reset]                  [Save ▾]  [ Save a copy ]  │
├───────────────────────────────────────────────────────────────┬────────────────────────────────┤
│                                                               │ ┌────────┬──────────┐          │
│      ┌──────────────────────────────────────────────┐         │ │ Crop   │ Adjust * │          │
│      │                                              │         │ └────────┴──────────┘          │
│      │                                              │         │ Brightness              0      │
│      │      live preview (GPU) / proxy (Lite)       │         │ ─────────────●─────────────    │
│      │                                              │         │ Exposure                0      │
│      │                                              │         │ ─────────────●─────────────    │
│      │                                              │         │ Contrast               +12     │
│      │                                              │         │ ────────────────●──────────    │
│      └──────────────────────────────────────────────┘         │ Highlights · Shadows ·         │
│                                                               │ Saturation · Warmth (same)     │
│                [Hold \ to compare with the original]          │                                │
│                                                               │ Double-click a slider to reset │
└───────────────────────────────────────────────────────────────┴────────────────────────────────┘
```

- Leaving with unsaved changes → dialog (§3.12).
- **Lite:** same layout. Preview is a screen-sized CPU proxy (brief §7.6); while a slider is dragged the value updates instantly and the preview follows at ≥ 15 fps. Export shows a progress bar with Cancel in the edit bar.

### 3.10 Settings (full-window page, D16)

```
┌────────────────────────────────────────────────────────────────────────────────────────────────┐
│ [← Back]  Settings                                                                             │
├──────────────────────┬─────────────────────────────────────────────────────────────────────────┤
│                      │  Performance                                                            │
│   General            │                                                                         │
│   Viewing            │  ┌───────────────────────────────────────────────────────────────────┐  │
│   Video              │  │ [gauge]  Your PC: basic graphics                                  │  │
│ ▌ Performance        │  │          Lite mode is on to keep things smooth.                   │  │
│   About              │  │          2 cores · 3.8 GB RAM · Renderer: software (llvmpipe)     │  │
│                      │  └───────────────────────────────────────────────────────────────────┘  │
│                      │  Lite mode                                  ( Automatic ▾ )             │
│                      │  Animations                                 ( System ▾ )                │
│                      │  Renderer (restart needed)                  ( Automatic ▾ )             │
│                      │  Video output (restart needed)              ( Automatic ▾ )             │
│                      │  Hardware video decoding                    [■■□] On                    │
│                      │  Image cache                                ( 256 MB ▾ )  default 256   │
│                      │                                                                         │
│                      │                                                  [Reset all settings]   │
└──────────────────────┴─────────────────────────────────────────────────────────────────────────┘
```

Sections and their settings (all exist in `kinora_core::settings` or are added there in Phase 4 with a default):

| Section | Settings |
|---|---|
| General | Theme (System / Light / Dark) · Language (System; only English in v1) · Open new files in the same window (single instance) · Confirm before moving to Trash · Remember window size and position · "Set Kinora as default viewer…" (Phase 5) |
| Viewing | Sort by (Name / Date modified / Date taken / Size / Type) + Ascending/Descending · Wrap around at the ends · Mouse wheel (Zoom / Previous–next) · Enlarge small images to fit · Transparent background (Checkerboard / Light / Dark) · Slideshow interval (s) + Shuffle |
| Video | Autoplay · Skip interval (5/10/15/30 s) · Arrow keys seek inside videos · Remember volume |
| Performance | tier card (wording per tier below) · Lite mode (Automatic / On / Off) · Animations (System / On / Off) · Renderer (Automatic / Hardware / Software) · Video output (Automatic / Texture A / Window B / Software C) · Hardware video decoding · Image cache size |
| About | Kinora version · licence GPL-3.0-or-later · "Third-party notices" (opens the bundled file) · Copy diagnostics (versions, tier, renderer, backend; no network) |

Tier card wording: **Lite** "Your PC: basic graphics — Lite mode is on to keep things smooth." · **Typical** "Your PC: standard graphics — all effects are on." · **High** "Your PC: fast graphics — all effects are on." Plus the detected facts line. If Lite mode was forced on by the user: "Lite mode is on (you turned it on)."

- Controls: Slint std-widgets (`ComboBox`, `Switch`, `SpinBox`, `Button`) styled by our theme where possible. Every row: label left, control right, optional help line in `text-dim` below.
- At Narrow width the left navigation becomes a top `ComboBox`.
- **Lite:** same layout; the selected section marker is a 4-px solid bar (no animated slide); cards bordered, not shadowed.

### 3.11 Keyboard shortcuts overlay (? or F1)

```
┌────────────────────────────────────────────────────────────────────────────────────────────────┐
│░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░│ ← scrim over the viewer (Lite: solid)
│░░░░░╭──────────────────────────────────────────────────────────────────────────────────╮░░░░░│
│░░░░░│ Keyboard shortcuts                                                             ✕ │░░░░░│
│░░░░░│                                                                                  │░░░░░│
│░░░░░│ Browse                         │ Photos                    │ Videos               │░░░░░│
│░░░░░│ ← / →      Previous / next     │ + / −     Zoom in / out   │ Space, K  Play/pause │░░░░░│
│░░░░░│ Home / End First / last        │ Ctrl+0    Fit             │ J / L     −/+ 10 s   │░░░░░│
│░░░░░│ F          Filmstrip           │ Ctrl+1    100 %           │ ↑ / ↓     Volume     │░░░░░│
│░░░░░│ I          Info                │ R         Rotate          │ M         Mute       │░░░░░│
│░░░░░│ F11        Full screen         │ Arrows    Pan (zoomed)    │ , / .     Frame step │░░░░░│
│░░░░░│ F5         Slideshow           │ E         Edit            │ …                    │░░░░░│
│░░░░░│ Del        Move to Trash       │ …                         │                      │░░░░░│
│░░░░░│                                                                                  │░░░░░│
│░░░░░╰──────────────────────────────────────────────────────────────────────────────────╯░░░░░│
│░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░│
└────────────────────────────────────────────────────────────────────────────────────────────────┘
```

Generated from the same table as §4 (one source in Rust/Slint, so it can't drift). Scrolls if it doesn't fit (Narrow: one column). Esc, ? or ✕ closes. Under backend B: D9 (video paused and hidden while it's open).

### 3.12 Dialogs and toasts

```
Delete confirmation (only if "Confirm before moving to Trash" is on):
   ╭──────────────────────────────────────────────╮
   │ Move "beach-2026.jpg" to the Trash?          │
   │ You can restore it from the Trash.           │
   │ [ ] Don't ask again                          │
   │                    [Cancel]  [Move to Trash] │   ← Move to Trash focused; Esc = Cancel
   ╰──────────────────────────────────────────────╯

Unsaved edits:
   ╭──────────────────────────────────────────────╮
   │ Save your changes to "beach-2026.jpg"?       │
   │                 [Cancel] [Discard] [Save a copy] │
   ╰──────────────────────────────────────────────╯

Toasts (bottom centre, 32 px above the bottom chrome; under B: in the top bar):
   ╭───────────────────────────────────────╮
   │ Moved to Trash              [Undo]    │   ← 6 s, Ctrl+Z also undoes
   ╰───────────────────────────────────────╯
   ╭──────────────────────────╮
   │ Last item in the folder  │               ← 1.5 s
   ╰──────────────────────────╯
```

- Dialogs: drawn inside the window with a scrim (Normal: 40 % black + shadow; Lite: solid dim colour + border). Focus is trapped in the dialog; Esc = the safe choice.
- Toasts never take focus; they are announced by the screen reader (live region where Slint supports it — to verify, §8).
- **Rename (F2, Phase 5):** the file name in the top bar becomes an inline text field with the extension not selected; Enter saves, Esc cancels.

### 3.13 Full screen and slideshow

- Full screen (F11, double-click on a video, ⛶): same layout as windowed, chrome starts hidden and auto-hides after 2.5 s idle; the cursor hides with it. Esc leaves full screen (after closing any open menu/panel first).
- Slideshow (F5): full screen, chrome hidden, a small toast "Slideshow · Space to pause · Esc to stop" for 2 s. Videos play to the end, then advance (setting). Lite: no cross-fade.

---

## 4. Keyboard shortcuts

Rules: shortcuts work regardless of keyboard focus except when a text field or slider has focus (then the field gets the key); **Esc** always closes the innermost thing first (menu → dialog → panel/overlay → full screen → edit mode with the unsaved-changes prompt) and never quits. ★ = not implemented yet (the phase that adds it is given). Everything else exists today in `main.rs` (`handle_key`, `handle_video_key`).

### 4.1 Everywhere (viewer)

| Key | Action | Status |
|---|---|---|
| ← / PageUp | Previous item | |
| → / PageDown | Next item | |
| Home / End | First / last item | |
| Mouse back / forward, horizontal swipe | Previous / next item | |
| F | Filmstrip on/off | ★ Phase 4 |
| I, Alt+Enter | Info panel | ★ Phase 4 |
| F11 | Full screen on/off | |
| Esc | Close innermost (see rule above) | partly (leaves full screen) |
| F5 | Slideshow | ★ Phase 4 (start/stop UI; timer in Phase 4) |
| ? , F1 | Keyboard shortcuts overlay | ★ Phase 4 |
| Ctrl+O | Open… | |
| Ctrl+, | Settings | ★ Phase 4 |
| Ctrl+Q, Ctrl+W | Quit | |
| Tab / Shift+Tab | Move keyboard focus (shows the chrome) | ★ Phase 4 |
| Enter / Space on a focused control | Activate it | ★ Phase 4 (Space keeps its media meaning when the canvas has focus) |
| Del | Move to Trash | ★ Phase 5 |
| Ctrl+Z (after a delete) | Undo the delete | ★ Phase 5 |
| F2 | Rename | ★ Phase 5 |
| Ctrl+C | Copy image | ★ Phase 5 |
| Ctrl+Shift+C | Copy file path | ★ Phase 5 |
| Ctrl+S | Save as / Convert | ★ Phase 5 |
| Ctrl+E, E | Edit (photos) | ★ Phase 6 |

### 4.2 Photos

| Key | Action | Status |
|---|---|---|
| + / = , Ctrl+wheel, wheel (default) | Zoom in (anchored at the cursor for the wheel) | |
| − / _ | Zoom out | |
| Ctrl+0 | Fit | |
| Ctrl+1 | 100 % (one image pixel per physical pixel) | |
| Double-click | Toggle fit ↔ 100 % at the click | |
| ↑ ↓ , Ctrl+← Ctrl+→, drag | Pan (when zoomed in) | |
| R, Ctrl+R | Rotate view clockwise | R exists; Ctrl+R ★ Phase 4 (brief §5.4) |
| Shift+R | Rotate view counter-clockwise | |
| Space | Play/pause animation (GIF/WebP/APNG) | |
| , / . | Animation frame back/forward (paused) | |

### 4.3 Videos

| Key | Action | Status |
|---|---|---|
| Space, K | Play / pause | |
| J / L, Shift+← / Shift+→ | Back / forward by the skip interval (10 s) | |
| ← / → | Previous/next item (seek if "Arrow keys seek inside videos" is on) | |
| ↑ / ↓ | Volume ±5 % | |
| M | Mute | |
| , / . | Frame back / forward (paused) | |
| [ / ] | Speed down / up one step | ★ Phase 4 |
| Backspace | Speed back to 1× | ★ Phase 4 |
| S | Save current frame as image | ★ Phase 4 (button exists) |
| V | Next subtitle track (cycles, incl. off) | ★ Phase 4 |
| A | Next audio track | ★ Phase 4 |
| Double-click | Full screen on/off | |

### 4.4 Edit mode (Phase 6)

| Key | Action |
|---|---|
| Ctrl+Z / Ctrl+Y (Ctrl+Shift+Z) | Undo / redo |
| C / A | Crop tab / Adjust tab |
| Arrows (Shift: ×10) | Nudge the focused crop handle |
| Enter | Apply crop |
| \ (hold) | Compare with the original |
| Ctrl+S | Save a copy |
| Esc | Leave edit mode (asks if unsaved) |

### 4.5 Mouse

Wheel = zoom (setting: previous/next); Ctrl+wheel always zooms; single click on the canvas toggles the chrome; double-click = fit/100 % (photos) or full screen (videos); drag = pan; mouse buttons 4/5 = previous/next; wheel over the filmstrip scrolls it; wheel over the volume slider changes the volume.

Keyboard-layout note: shortcuts use the *character* produced (Slint gives us text), so `?`, `[`, `]` follow the user's layout. On layouts where a key needs AltGr, F1 / the ⋯ menu remain as alternatives.

---

## 5. Theme tokens

All in `crates/kinora_app/ui/theme.slint` (`global Theme`). Components use tokens only — no literal colours or sizes (CLAUDE.md rule from Phase 2). `Theme.dark` comes from settings (System → `Palette.color-scheme` from Slint's std-widgets); `Theme.lite` from Rust (Lite mode); `Theme.reduce-motion` from Rust (D15).

### 5.1 Colours

Contrast checked against the colour each text sits on (WCAG ≥ 4.5:1 for text, ≥ 3:1 for icons and focus rings). Ratios to be re-measured with a tool when implemented.

| Token | Dark | Light | Lite override | Use |
|---|---|---|---|---|
| `canvas` | `#1c1c1c` | `#1c1c1c` (D2) | — | viewer background |
| `bar-background` | `#202020` @ 82 % | `#f9f9f9` @ 85 % | dark `#2b2b2b`, light `#f3f3f3` (solid) | top bar, transport, filmstrip |
| `bar-border` | `#ffffff1a` | `#0000001a` | dark `#3d3d3d`, light `#d1d1d1` (solid) | bar edges, Lite replacement for shadows |
| `panel-background` | `#272727` | `#ffffff` | same (already solid) | info panel, side menus, settings content |
| `card-background` | `#2d2d2d` | `#ffffff` | same | error card, dialogs, tier card |
| `menu-background` | `#2c2c2c` @ 96 % | `#fcfcfc` @ 96 % | solid | drop-down menus |
| `text` | `#f2f2f2` | `#1a1a1a` | — | primary text and icons |
| `text-dim` | `#b8b8b8` | `#5c5c5c` | — | counter, secondary lines |
| `text-disabled` | `#7a7a7a` | `#a0a0a0` | — | disabled labels (icons at 40 % opacity) |
| `accent` | `#4cc2ff` | `#005fb8` | — | primary button, focus ring, seek progress, current thumbnail |
| `on-accent` | `#000000` | `#ffffff` | — | text on accent fill |
| `button-hover` | `#ffffff14` | `#0000000a` | dark `#3a3a3a`, light `#e8e8e8` | hover fill |
| `button-pressed` | `#ffffff0f` | `#00000006` | dark `#333333`, light `#e0e0e0` | pressed fill |
| `toggle-on` | `accent` @ 20 % | `accent` @ 15 % | solid mix | toggled buttons (Info, Filmstrip, Loop) |
| `toast-background` | `#2d2d2d` @ 95 % | `#ffffff` @ 95 % | solid | toasts |
| `scrim` | `#000000` @ 40 % | `#000000` @ 30 % | `#000000` @ 60 % (one blend, no blur) | behind dialogs/overlay |
| `error` | `#ff99a4` | `#c42b1c` | — | error card title |
| `warning` | `#fce100` | `#9d5d00` | — | stutter hint icon |
| `seek-track` / `seek-buffered` | `#ffffff30` / `#ffffff50` | `#00000030` / `#00000050` | solid greys | seek bar |
| `checker-a` / `checker-b` | `#3a3a3a` / `#2e2e2e` | same | — | transparency checkerboard |
| `focus-ring` | `accent` | `accent` | — | 2 px |
| `shadow` | `#00000066`, blur 16, y 4 | `#00000029`, blur 16, y 4 | **none → `bar-border` 1 px** | floating bars, cards, menus |

Over the always-dark canvas, overlaid bars in the light theme use the light colours (they're opaque enough at 85 % to keep dark text readable). Under backend B the bars are solid in both modes.

High contrast: if the OS reports high contrast (Windows `SPI_GETHIGHCONTRAST`; no portable Linux signal), Kinora uses the Lite fills plus `text` = pure white/black and 2-px borders. Detection on Linux: not available — documented as a limitation.

### 5.2 Size, type and shape

| Token | Value | Lite |
|---|---|---|
| `space-1 … space-8` | 4 / 8 / 12 / 16 / 24 / 32 px | same |
| `radius` | 8 px | 8 px on plain rectangles; **0 px** where a rounded rectangle would have to clip content (thumbnails, image previews) |
| `radius-small` | 4 px | 4 px |
| `radius-round` | 50 % (edge arrows, seek thumb) | 0 px (square with border) |
| `bar-height` | 48 px | same |
| `transport-height` | 88 px (+40 chip row) | same |
| `filmstrip-height` | 96 px | same |
| `panel-width` / `edit-panel-width` | 320 / 360 px | same |
| `icon-size` | 20 px (24 px in edge arrows, 16 px in menus) | same |
| `font-size` | 14 px | same |
| `font-size-small` | 12 px (info panel values, help lines) | same |
| `font-size-title` | 18 px (card titles) | same |
| `font-size-display` | 24 px (empty-screen heading, settings page title) | same |
| `font-weight-strong` | 600 (titles, current section) | same |
| Font family | system UI font (Slint default: fontconfig on Linux, the system UI font on Windows); **nothing bundled** (brief §9) | same — software renderer shapes western scripts only; non-western readability is a known limitation to check (brief §7.6) |

---

## 6. Icons

**Fluent UI System Icons**, MIT licence, © Microsoft (github.com/microsoft/fluentui-system-icons). We copy only the SVGs we use (≈ 45 files, a few hundred KB, compiled into the binary by Slint), pin the release tag in `crates/kinora_app/ui/icons/README.md`, ship its `LICENSE` there and add the entry to `THIRD_PARTY_NOTICES.md` by hand. Size 20 "regular"; "filled" for toggles that are on. Colour comes from `colorize: Theme.text` so one file serves both themes. Slint renders SVGs with resvg in all renderers (the `svg` feature is already enabled through the winit backend — checked in `cargo tree`); colourising in the software renderer is to be verified on the first icon in step 2.

Names below are the Fluent asset names (`ic_fluent_<name>_20_regular.svg`); each is checked against the pinned release when copied, and any that doesn't exist is swapped for the closest one and noted in the README.

| Where | Action | Fluent name |
|---|---|---|
| Top bar | Zoom out / in | `zoom_out`, `zoom_in` |
| | Fit | `arrow_minimize` (or `full_screen_minimize` if clearer) |
| | Rotate clockwise / counter-clockwise | `arrow_rotate_clockwise`, `arrow_rotate_counterclockwise` |
| | Delete | `delete` |
| | Edit | `edit` |
| | Info | `info` (filled when open) |
| | Open with | `open` |
| | Filmstrip | `filmstrip` (filled when on) |
| | More | `more_horizontal` |
| | Full screen / leave | `full_screen_maximize`, `full_screen_minimize` |
| | Settings | `settings` |
| Edge arrows | Previous / next | `chevron_left`, `chevron_right` (24 px) |
| Transport | Previous / next item | `previous`, `next` |
| | Back / forward 10 s | `skip_back_10`, `skip_forward_10` (other intervals: `arrow_counterclockwise`/`arrow_clockwise` + number) |
| | Play / pause | `play`, `pause` (filled) |
| | Volume / muted | `speaker_2`, `speaker_mute` |
| | Speed | `top_speed` |
| | Loop on/off | `arrow_repeat_all`, `arrow_repeat_all_off` |
| | Subtitles | `closed_caption` |
| | Audio track | `music_note_2` |
| | Save frame | `camera` |
| Menus | Open… / Show in folder | `folder_open`, `folder` |
| | Copy / Copy path | `copy`, `document_copy` |
| | Rename | `rename` |
| | Save as | `save_copy` |
| | Wallpaper | `image` |
| | Slideshow | `slide_play` |
| | Keyboard shortcuts | `keyboard` |
| Edit | Back, Undo, Redo, Reset | `arrow_left`, `arrow_undo`, `arrow_redo`, `arrow_reset` |
| | Crop, Adjust | `crop`, `options` |
| | Flip horizontal / vertical | `flip_horizontal`, `flip_vertical` |
| Cards / toasts | Error, warning, close, done | `image_off`, `warning`, `dismiss`, `checkmark` |
| Settings | Performance tier card | `gauge` |
| Empty screen | Open, recent image/video | `folder_open`, `image`, `video` |

The app icon (window/taskbar) is Kinora's own, made in Phase 7; Phase 4 uses a placeholder. No Microsoft/Windows/Photos names or logos anywhere (CLAUDE.md).

---

## 7. Motion

| What | Normal | Reduce motion | Lite |
|---|---|---|---|
| Chrome show/hide (bars, transport, filmstrip, arrows) | opacity, 150 ms ease-out (show), 200 ms ease-out (hide) | instant | instant |
| Edge arrow appear | opacity 120 ms | instant | instant |
| Side panel open/close | slide 16 px + fade, 180 ms ease-out; the canvas refits **at once** (no animated refit) | instant | instant |
| Menus / dialogs | fade + 4 px rise, 120 ms | instant | instant |
| Cross-fade between items | 150 ms, **only** when the new item is already decoded; never delays it (the new image is drawn on top at full opacity at the end; input during the fade goes straight to the next item) | off | off |
| Seek bar hover grow | 100 ms | instant | instant |
| Toasts | fade 150 ms in / 200 ms out | instant | instant |
| Busy line | indeterminate sweep, 1.2 s loop | static full-width line | static line |

Rules: every duration is a token (`Theme.motion-fast` 120, `motion` 150, `motion-slow` 200), all of them 0 when `lite || reduce-motion`. Nothing animates layout sizes that Rust needs (the video rectangle under B changes in one step). Idle CPU must stay ≈ 0 %: no animation runs while nothing changes (the busy line only runs while decoding).

---

## 8. Accessibility

- Every interactive element gets `accessible-role`, `accessible-label` (translated), and where relevant `accessible-value`, `accessible-checked`, `accessible-description` (the shortcut, e.g. "Ctrl+0"). Tooltips repeat the label plus the shortcut.
- Focus order: top bar left → right, edge arrows, canvas, transport bar, filmstrip, side panel. Visible 2-px focus ring on every control (Lite too). Tab shows the chrome and keeps it shown while focus is in it.
- Screen reader: Slint's AccessKit layer (feature `accessibility`, already on). Announcements on item change: "beach-2026.jpg, 12 of 240" (via the canvas image's label/description). Toast announcements need a live region — check if Slint 1.18 supports it; if not, it's listed as a limitation and the toast text goes into the canvas description instead.
- Text contrast ≥ 4.5:1 (§5.1); hit targets ≥ 32 × 32 px; nothing only colour-coded (toggles also switch regular ↔ filled icons).
- RTL: layouts use `HorizontalLayout` alignment so they mirror when Slint supports RTL; chevrons and skip icons are not mirrored for media controls (time runs left → right everywhere). Check with one RTL pseudo-translation in step 2.

### 8.1 Accessible names

| Control | Role | Name (translated) | Value / state |
|---|---|---|---|
| Canvas image | image | file name | description: "12 of 240", dimensions |
| Video area | image | file name | description: "Video, 0:42 of 3:15" |
| Position counter | text | "Position in folder" | "12 / 240" |
| Zoom out / in | button | "Zoom out" / "Zoom in" | description "−" / "+" |
| Zoom slider | slider | "Zoom" | "27 %", min/max |
| Zoom label | button | "Toggle fit and 100 %" | value "27 %" |
| Fit | button | "Fit to window" | "Ctrl+0" |
| Rotate | button | "Rotate clockwise" | "R" |
| Delete | button | "Move to Trash" | "Delete" |
| Edit | button | "Edit" | "E" |
| Info | button | "Info" | checked when open; "I" |
| Open with | button | "Open with" | has popup |
| Filmstrip | button | "Filmstrip" | checked; "F" |
| More | button | "More options" | has popup |
| Full screen | button | "Full screen" / "Leave full screen" | "F11" |
| Edge arrows | button | "Previous" / "Next" | "Left arrow" / "Right arrow" |
| Filmstrip list | list | "Filmstrip" | items: file name, "current" when selected |
| Seek bar | slider | "Seek" | "0:42 of 3:15" (not a percentage, change from today) |
| Play/pause | button | "Play" / "Pause" | "Space" |
| Skip back / forward | button | "Back 10 seconds" / "Forward 10 seconds" | "J" / "L" |
| Previous / next item | button | "Previous item" / "Next item" | |
| Mute | button | "Mute" / "Unmute" | checked when muted; "M" |
| Volume | slider | "Volume" | "80 %" |
| Speed | button | "Playback speed" | "1×" |
| Loop | button | "Loop this video" | checked |
| Subtitles / Audio | button | "Subtitles" / "Audio track" | current track name |
| Save frame | button | "Save current frame as image" | "S" |
| Error card | group | error title | description: message |
| Info panel | group | "Info" | sections as groups with their heading |
| Settings sections | tab / list | section name | selected |
| Tier card | group | "Your PC" | the card text |
| Dialog | dialog | dialog title | |
| Toast | (live region if available) | toast text | |

---

## 9. Translation

- All user-visible strings use `@tr("…")` in `.slint` and a `tr!`-style helper on the Rust side for strings built in Rust (error messages, toasts, info labels). Rust strings that reach the UI go through one function so they can be extracted.
- Plurals with `@tr("{n} item" | "{n} items" % n)` (Slint's plural syntax).
- Extraction: `slint-tr-extractor` (Slint's tool, a dev tool, not shipped) writes `translations/kinora.pot`; `xtask` gets `cargo xtask tr-extract` (Phase 4). The CLI tool is a new dev install — I'll ask before installing it.
- Text is never measured in code: buttons and rows grow with their text, so longer languages (German) don't clip; the Medium/Narrow overflow rules still apply.

---

## 10. What Phase 4 builds and what later phases fill in

| Built in Phase 4 | Laid out here, built later |
|---|---|
| Theme (light/dark/system, Lite variant, reduce motion) · Fluent icons · new top bar with overflow ⋯ · edge arrows · filmstrip (F) · auto-hide chrome (incl. backend B rules) · motion · info panel (I) · settings page incl. Performance tier card · shortcuts overlay (?) · slideshow (F5) · accessibility names · translation plumbing · empty screen with recent files · Ctrl+R, `[ ] Backspace S V A` video keys | Open with, Show in folder, Copy, Rename, Delete + Undo, Save as, wallpaper (Phase 5) · Edit crop/adjust and the unsaved-changes dialog (Phase 6) · app icon (Phase 7) |

Buttons for Phase 5/6 actions are **hidden** until they work (not greyed out), so the UI never offers something that does nothing.

---

## 11. How Phase 4 will be checked

The brief's "done when", turned into concrete checks (all scripted under Xvfb where possible, screenshots looked at by hand):

1. Screenshots of every screen in §3 at 1366 × 768 at scale 1.0 / 1.25 / 1.5 / 2.0 (`SLINT_SCALE_FACTOR`), in dark and light, Normal (femtovg) and Lite (software renderer) → contact sheets in `docs/manual-tests/phase4/`. Nothing clipped; overflow rules applied.
2. Keyboard-only run: every action in §4 reachable, focus ring visible everywhere.
3. Accessibility tree dump (AccessKit on Linux via AT-SPI, e.g. `accerciser`/`python3-pyatspi` if available in the container — otherwise owner check with Orca/NVDA) shows the names of §8.1.
4. Settings → Performance shows the right tier for `--lite`, forced software GL, and the normal run.
5. Budgets of §10 re-measured (first pixel, navigation, idle CPU ≈ 0 % with chrome shown and hidden) — the UI must not make them worse.
6. Owner checks on real hardware (Mint PC with Intel iGPU, Windows 11): scaling, screen reader (Orca, NVDA), reduce-motion, backend B on Windows.

---

## 12. Implementation notes (Phase 4, 2026-12-23)

Where the built UI differs from the draft above, and why:

1. **Backend B never auto-hides the bars**, not even in full screen (the draft let Rust grow the native window). mpv's child window receives the mouse moves, so Slint would never see the move that should bring the chrome back. Under B the bars stay; everything else matches §3.5.
2. **Click-to-hide in windowed mode:** after a click hides the chrome, it comes back when the pointer nears the top (bar + 40 px) or the bottom 160 px, on Tab, or on another click — not on every small move in the middle, which would undo the click at once. In full screen any move brings it back, and 2.5 s idle hides it.
3. **Menus are drawn inside the window** (a card under ⋯, or the side slot under B), not as `PopupWindow`s: one code path for all backends, and the window's key handler keeps working.
4. **Buttons for Phase 5/6 actions are hidden** (Delete, Edit, Open with, Copy, Rename…). The ⋯ menu shows Open…, Rotate counter-clockwise, Slideshow, Keyboard shortcuts and Settings, plus the overflow items of the width class.
5. **One tooltip and one clipboard helper per window.** Slint inlines every component instance, so a tooltip element per button, or a `TextInput` per Copy button, multiplied the generated code (binary budget, `docs/perf.md` Phase 4). Toolbar and transport buttons are drawn from models (`ButtonRow`) for the same reason, and the Settings page is one row template filled from Rust (`chrome.rs`).
6. **Settings controls are our own** (Toggle, ChoiceRow), not Slint's std-widgets: they follow the Lite rules and keep the binary small. Only `Palette` (the OS light/dark setting) is imported from std-widgets.
7. **Filmstrip video cells** show a ▶ badge on a grey cell; poster frames need mpv and are v1.x.
8. **Info panel:** the folder scan reads only names, so size and date are read for the one file shown. The colour profile name is not shown yet (decoders don't report it); planned with Phase 6's metadata work.
9. **Reduce motion:** read from GSettings (`org.gnome.desktop.interface enable-animations`, then Cinnamon's key) and Windows `SPI_GETCLIENTAREAANIMATION`; high contrast from `SPI_GETHIGHCONTRAST` (Windows only). macOS: not read yet.
10. **Translations:** all `.slint` strings use `@tr`; Rust strings go through `chrome::tr` (identity until a catalogue exists). Language follows the OS. See `docs/learning/19-translations.md`.

### Phase 5 additions (2026-12-24)

11. **Top bar:** Delete is shown for every file (photos and videos); **Open with** (icon + text) at the Wide width, otherwise in ⋯ ("Open with…" in the overflow group). Edit stays hidden until Phase 6.
12. **⋯ More** is built in Rust (`viewer/actions.rs`, `toggle_more_menu`) for the item and width class: overflow buttons · Open…, Rotate counter-clockwise · Copy, Copy file path, Rename, Show in folder, Save as / Convert…, Set as wallpaper (photo-only rows hidden for videos) · Slideshow, Keyboard shortcuts, Settings.
13. **Open with** is a second menu card (same component as ⋯; the side slot under B). Rows: remembered apps (newest first), a separator, the default (marked "Default" on the right) and the rest by name, then "Choose another app…" when the OS has a chooser. If no app is registered: one row "No apps found for this file type".
14. **Delete dialog:** the window's key handler drives it (Enter = the focused control, Esc = Cancel, Tab / arrows cycle Don't ask again → Cancel → Move to Trash). The focus marker is text-coloured with a 1-px gap so it shows on the accent button too. Under backend B it hides the native video and pauses playback (D9).
15. **Rename field:** clicking elsewhere **cancels** (nothing is renamed by accident); Enter renames; plain-words errors as toasts ("A file with that name already exists").
16. **Error card:** Enter opens "Open with…" (handled by the window, since an element created later can't take focus in its `init` here); both buttons are reachable with Tab. The buttons are hidden when the file itself is gone.
17. **Toasts with an action** ("Moved to Trash · Undo") stay 6 s; under backend B the text reads "Moved to Trash · Ctrl+Z to undo" in the top bar.
18. **Focus rule:** when a menu, the rename field or the dialog closes, keyboard focus returns to the viewer (otherwise the destroyed menu row kept it and shortcuts stopped working).

### Phase 6 additions (2026-12-24)

19. **Edit bar:** `[←] name … [↶][↷][Reset] [note] [Save] [Save a copy]`. "Save" is a plain button next to "Save a copy" (not the `Save ▾` menu): one click less, and it is hidden for formats that can only be saved as a copy (HEIC, AVIF, JPEG XL, TIFF, animations), where the note "Saved as a JPEG or PNG copy" takes its place. While saving the buttons become "Saving… 42 %" with a progress bar and Cancel.
20. **Side panel tabs** use the same segmented control as Settings; aspect presets are two rows of it. Sliders are one template filled from Rust (binary size); their values show signed ("+12").
21. **Crop frame:** the four dimmed rectangles are the same in Normal and Lite (60 % black; Slint's software renderer blends them fine). Arrow keys move the whole frame (there is no per-handle keyboard focus). Enter switches to Adjust to show the cropped result.
22. **After saving** edit mode closes and the saved file is shown (a copy is inserted into the folder list at once).
23. **Unsaved edits** dialog: Cancel · Discard · **Save a copy** (default). Closing the window or Ctrl+Q while editing asks the same and quits afterwards.
