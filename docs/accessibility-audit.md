# Accessibility audit (Phase 8, 2026-12-24)

Scope: every interactive element in `crates/kinora_app/ui/*.slint`, checked against
`docs/design/UI_SPEC.md` §8 / §8.1 and `PROJECT_BRIEF.md` §5.10 (fully keyboard-operable,
visible focus, an accessible name on every control, reduce motion, high contrast, text
contrast ≥ 4.5:1, scaling).

**How it was checked**
- **AT-SPI tree of the real release app** under Xvfb in the cloud container (Linux, no GPU):
  `xtask/scripts/headless-a11y.sh`. This is the first time Kinora was seen on the AT-SPI bus
  (Phase 4 couldn't) — see §1. The tree is exactly what Orca reads; **no screen reader
  was run** (no Orca/NVDA in the container, no audio). Orca and NVDA are the owner's checklist:
  `docs/manual-tests/phase8-accessibility.md`.
- Keyboard focus order: Tab / Shift+Tab with xdotool, the focused node read back over AT-SPI,
  cross-checked with screenshots and a debug build that logged every focus change.
- Contrast: WCAG 2.x relative luminance of every text/UI token pair in `theme.slint` (light,
  dark, translucent bars composited over the canvas `#1c1c1c`) — table in §4.
- Code review of every `.slint` file.

Severity: **High** = a keyboard or screen-reader user can't do something; **Medium** = can do
it but it's announced wrong or is hard to find; **Low** = polish / spec deviation.

## 1. AT-SPI registration (works)

Kinora (Slint 1.18 → AccessKit → `accesskit_unix` → AT-SPI over D-Bus) registers as soon as
an assistive technology is "enabled". What it needs, in order (done by `headless-a11y.sh`):

1. a session D-Bus (`dbus-run-session -- …`);
2. the AT-SPI bus in that session: `/usr/libexec/at-spi-bus-launcher --launch-immediately`
   (`at-spi2-core`; the registry daemon is D-Bus-activated);
3. `org.a11y.Status.IsEnabled = true` (and `ScreenReaderEnabled`) on `org.a11y.Bus`
   `/org/a11y/bus` **before or after** Kinora starts (`accesskit_unix` watches the property);
4. `NO_AT_BRIDGE` unset.

Then `pyatspi` (`python3.12` here) lists the app `kinora` with its window and full tree.
Phase 4 most likely missed step 2 or 3 (with no AT-SPI bus, or `IsEnabled` false, AccessKit
stays dormant by design). Slint 1.18 exposes roles, names, descriptions, checked/selected/
expanded states, slider values and `accessible-live-region`.

## 2. Findings

| # | Sev | Where | Finding | Status |
|---|---|---|---|---|
| F1 | **High** | Top bar, transport bar (real app) | **Tab stops after the zoom group**: Fit to window → (Move to Trash) → the canvas → back to Previous. Delete, Edit, Info, Open with, Filmstrip, More, Full screen are never reached with Tab; in a video Tab stops after Mute (Volume, Speed, Loop, Subtitles, Audio, Save frame, Full screen and the whole top bar are skipped). Shift+Tab reaches "Full screen" and then gets stuck. Deterministic under Xvfb with both renderers (software: stops right after Fit; FemtoVG: one button later). **Not reproducible** with the same `.slint` files under Slint's interpreter or the compiled code on Slint's testing backend (no renderer), where Tab visits every button — so it depends on the windowing/rendering runtime, most likely Slint 1.18.1's Tab visibility test (`ItemRc::is_visible_or_clipped_by_flickable`) or its focus walk over repeaters (`ItemRc::move_focus`). Root cause **not found** (time-boxed). Every skipped action has a keyboard shortcut (Del, E, I, F, F11, M, [ ], V, A, S, Ctrl+O…), so nothing is unreachable from the keyboard, but Tab-only users and screen-reader users browsing with Tab can't get there. | **Open** — see §5 |
| F2 | **High** | Settings page | Opening Settings left keyboard focus on the viewer control behind the page (the zoom slider): Tab moved through the hidden viewer chrome, never into the page; the covered viewer (top bar, edge arrows, filmstrip, info panel) stayed in the accessibility tree next to the page. | **Fixed**: focus moves into the page on open (a ring-less focus anchor before Back) and back to the canvas on close; the covered viewer chrome gets `visible: false` while Settings or edit mode covers it (both are opaque: no visual change). |
| F3 | **High** | Settings section list | The five section tabs (General … About) were not focusable: no keyboard way to switch sections. | **Fixed**: `SectionTab` is a `FocusScope` (Enter/Space), focus ring on keyboard focus only (`focus-on-click: false`). |
| F4 | **High** | Edit mode | The viewer chrome under the edit view stayed in the Tab order and the tree. | **Fixed** with F2 (`covered`). |
| F5 | Medium | Transport: seek bar, volume | Not focusable (plain `Rectangle`), so the sliders' accessible values were unreachable by keyboard. | **Fixed**: focusable, ←/→ change them by 5 % when focused (window shortcuts still work otherwise), focus ring on keyboard focus only. |
| F6 | Medium | Transport inline menus (speed, audio, subtitles, ⋯ chips) | Chips were not focusable; selected state not exposed as checkable. | **Fixed**: `Chip` is a `FocusScope` (Enter/Space), selected chip = checkable + checked. |
| F7 | Medium | Stutter hint buttons ("Open with VLC", ✕) | Not focusable. | **Fixed** (`TopBarHintButton` is a `FocusScope`). |
| F8 | Medium | Texts with a label: narrow-width position counter, video Elapsed / Duration, Info → Location, About → Diagnostics, edit-mode Size | `accessible-label` replaced the text, so a screen reader read "Elapsed" instead of the time (AT-SPI name was the label only). | **Fixed**: `accessible-value` carries the text (as the wide counter and the info rows already did). Over AT-SPI the node's name is then the value ("0:42"); the label isn't spoken separately — same as the existing position counter. |
| F9 | Medium | Delete / Discard dialog | Focus inside the dialog is virtual (`focused` index; the buttons don't take focus so Enter/Esc work from anywhere): AT-SPI saw only an unnamed focus holder, so Tab between Cancel / Move to Trash / the check box was silent. | **Fixed**: the focus holder presents itself as the selected control (role button, its label; the check box as a checkable button with its state; description = dialog title). Whether Orca/NVDA announce the label change on Tab is in the owner checklist. |
| F10 | Low | ⋯ More, Open with, Speed, Subtitles, Audio, ⋯ (video) | "Has popup" (UI_SPEC §8.1) not exposed. | **Fixed**: `accessible-expandable` / `accessible-expanded` (new `expandable`/`expanded` fields of `ToolButton`). |
| F11 | Low | Volume slider | Value was "80", spec says "80 %". | **Fixed** (`@tr("{} %")`). |
| F12 | Low | Edit-mode save progress bar | No role/value. | **Fixed**: `progress-indicator`, "Saving…", "42 %". |
| F13 | Low | Dialog, menus | Slint 1.18 has no `dialog`, `menu` or `menu-item` roles; dialog = groupbox (title + message as description), menus = list of buttons. | Limitation (Slint). |
| F14 | Low | Filmstrip thumbnails | List items (name, selected, index, "click" action) but not focusable; the strip's ‹ › buttons are. ←/→ on the canvas do the same. | Accepted (spec D-level: arrows navigate). |
| F15 | Low | Toast "Undo" action | Not focusable (it disappears after a few seconds); Ctrl+Z does the same and the toast is a polite live region, so "Moved to Trash" is announced. | Accepted. |
| F16 | Low | Shortcuts overlay (?) | The viewer behind the translucent scrim stays in the Tab order. Esc / ? closes. | Open (minor; same fix as F2 would hide the chrome but it is visible through the scrim). |
| F17 | Low | Contrast (non-text) | See §4: several UI boundary pairs below 3:1. No colour was changed. | **Owner decisions** (§4.1). |
| F18 | Medium | Text scaling | Font sizes are fixed px tokens (14/12/18/24 px). They scale with the display scale factor (`SLINT_SCALE_FACTOR`, the OS scale, checked at 1.25/1.5/2 in Phase 4) but **not** with a separate "text size" setting (GNOME/Cinnamon "Text scaling factor", Windows "Text size"). | Owner decision (needs Rust: read the OS text factor, multiply the font tokens). |
| F19 | — | Reduce motion | All three animations (`EdgeArrow` opacity, `Toggle` knob, top-bar slide) use `Theme.motion*`, which is 0 with `reduce-motion` or Lite. | Pass |
| F20 | — | High contrast | `Theme.high-contrast` (Windows): Lite fills, pure text, 2-px borders. | Pass (Windows only; not detectable on Linux — as spec'd). |
| F21 | — | Names & roles | Every shown interactive control on 15 screens has a non-empty name (checked by the script, before and after the fixes). Shortcuts are in the descriptions ("Ctrl+0"). Toggle buttons expose checked; tabs selected; radio groups their value; sliders min/max/value text. | Pass |
| F22 | — | Live regions | Toast and the video stutter hint are `accessible-live-region: polite` (Slint 1.18 supports it; UI_SPEC §8 asked to check). | Pass |
| F23 | — | Translations | Every accessible string is `@tr(…)`; remaining literals are shortcuts ("Ctrl+Z", "F11", "4:3") and the product name. | Pass |
| F24 | — | Visible focus | 2-px accent ring on every focusable control (ButtonBase, Toggle, ChoiceRow, sliders, the new ones); the dialog uses a text-coloured ring. Rename field: accent border. | Pass (but see §4: light-theme ring on the dark canvas is 2.7:1) |

## 3. Element inventory

| Element (file) | Role | Name | Focusable | Ring | Notes |
|---|---|---|---|---|---|
| `ButtonBase` / `IconButton` / `TextButton` / `MenuRow` (widgets) | button / toggle button | `label` (tooltip text) | yes | yes | description = shortcut; checkable/checked; expandable/expanded (new) |
| `ButtonRow` (widgets) | — | per `ToolButton.label` | yes | yes | model-driven rows: top bar, transport, edit bar |
| `EdgeArrow` (widgets) | button | Previous / Next | yes | yes | description ← / → |
| `Toggle` (widgets) | switch → AT-SPI "toggle button" | setting label | yes (Tab) | yes | AT-SPI doesn't list the "focusable" state, but Tab reaches it and it reports focus (☁️ verified after F2) |
| `ChoiceRow` (widgets) | radio-group / radio-button | setting label / choice | yes | yes | value = selected |
| `MiniSlider` (topbar) | slider | Zoom | yes | yes | value "27 %"; ←/→ |
| Rename field (topbar) | text input | New file name | yes | accent border | |
| File name / position texts (topbar) | text | File name / Position in folder | — | — | value carries the text |
| `SeekBar`, `VolumeSlider` (transport) | slider | Seek / Volume | **yes (new)** | yes (new) | value "0:42 / 3:15" / "80 %" |
| `Chip` (transport) | button | track / speed / Loop… | **yes (new)** | yes (new) | checked when selected |
| `TopBarHintButton` (app_window) | button | Open with VLC / Dismiss | **yes (new)** | yes (new) | |
| `Filmstrip` (filmstrip) | list + list items | Filmstrip / file names | ‹ › only | yes | item count, index, selected |
| `InfoPanel` (panels) | groupbox per section | section titles | Close, Copy | yes | rows: label + value |
| `MoreMenu` (panels) | list | More options | rows yes | yes | |
| `SettingsPage` (settings_page) | groupbox, tab-list, tabs | Settings / section names | **tabs yes (new)** | yes (new) | focus moves in on open (new) |
| `ConfirmDialog` (overlays) | groupbox + focus holder | title / selected control | holder | text-coloured ring | see F9 |
| `ErrorCard` (overlays) | groupbox | error title | buttons | yes | description = message |
| `ShortcutsOverlay` (overlays) | groupbox | Keyboard shortcuts | Close | yes | |
| `Toast` (overlays) | text, live region polite | toast text | Undo: no | — | F15 |
| `EmptyScreen` (overlays) | groupbox | Start | Open…, recent files | yes | |
| `EditView` (edit) | groupbox | Edit | bar buttons, ChoiceRows, sliders | yes | sliders: value text, ←/→ (Shift ×10), Home resets |
| Canvas image / video (app_window) | image | file name | — | — | description "12 / 240" / "0:42 / 3:15" |

## 4. Contrast (WCAG 2.x; text AA 4.5:1, UI components 3:1)

Translucent bars are composited over the canvas `#1c1c1c` (the usual case; over a bright photo
the light bar gets lighter, the dark bar darker — both raise contrast). "flat" = Lite / high
contrast. All **text** pairs pass except the two marked.

| Theme | Foreground | Background | Use | Ratio | Result |
|---|---|---|---|---|---|
| dark | text `#f2f2f2` / dim `#b8b8b8` / accent `#4cc2ff` | bar `#1f1f1f` | text | 14.7 / 8.3 / 8.2 | pass |
| dark | text / dim / accent | panel `#272727`, card `#2d2d2d`, menu, toast | text | ≥ 6.9 | pass |
| dark | on-accent `#000000` | accent / hover | text | 10.5 / 8.7 | pass |
| dark | accent (selected choice) | toggle-on over panel `#2e4652` | text | 4.95 | pass |
| dark | error `#ff99a4` / warning `#fce100` | card / bar-solid | text | 6.8 / 10.7 | pass |
| dark | focus ring `#4cc2ff` | bar / panel / canvas | UI | 8.2 / 7.5 / 8.5 | pass |
| dark | seek fill `#4cc2ff` | seek track | UI | 4.49 | pass |
| dark | seek track `#ffffff30` → `#494949` | bar | UI | 1.83 | **fail** |
| dark | seek track flat `#5a5a5a` | bar flat `#2b2b2b` | UI | 2.05 | **fail** |
| dark | bar-border `#ffffff1a` / flat `#3d3d3d` | bar / panel | UI (outline of unselected choices, text buttons) | 1.30–1.39 | **fail** |
| light | text `#1a1a1a` / dim `#5c5c5c` | bar over canvas `#d8d8d8` | text | 12.2 / 4.69 | pass |
| light | accent `#005fb8` | bar over canvas `#d8d8d8` | text (selected chip in the transport menu row) | 4.43 | **fail (marginal)** |
| light | text / dim / accent | bar flat, panel, card, menu, toast | text | ≥ 5.7 | pass |
| light | on-accent `#ffffff` | accent / hover | text | 6.3 / 5.1 | pass |
| light | accent (selected choice) | toggle-on over panel `#d9e7f4` / flat `#d6e6f5` | text | 5.01 / 4.96 | pass |
| light | error `#c42b1c` / warning `#9d5d00` | card / bar-solid | text | 5.7 / 4.7 | pass |
| light | text-disabled `#a0a0a0` | panel | text (disabled: exempt in WCAG) | 2.61 | exempt |
| light | focus ring `#005fb8` | bar / panel | UI | 4.43 / 6.31 | pass |
| light | focus ring `#005fb8` | **canvas `#1c1c1c`** (edge arrows, start screen, error card) | UI | 2.70 | **fail** |
| light | seek fill `#005fb8` | seek track `#00000030` → `#afafaf` | UI | 2.88 | **fail** |
| light | seek track | bar / bar flat | UI | 1.54 / 1.57 | fail (decorative, see below) |
| light | bar-border `#0000001a` / flat `#d1d1d1` | bar / panel | UI | 1.26–1.53 | **fail** |
| both | canvas-text / dim / canvas-error | canvas | text | 15.2 / 8.6 / 8.4 | pass |
| both | edge-arrow icon `#f2f2f2` | arrow fill | UI | 14.7 | pass |
| both | edge-arrow fill / border (Lite) | canvas | UI | 1.20 / 2.47 | fail (the icon identifies the control: OK) |

### 4.1 Owner decisions (proposed token values; nothing changed)

| # | Token / use | Today | Proposal | Effect |
|---|---|---|---|---|
| C1 | Focus ring on the always-dark canvas in the **light** theme (edge arrows, start screen and error-card buttons) | `focus-ring: accent` = `#005fb8` → 2.70:1 | new token `focus-ring-canvas: #4cc2ff` (the dark accent; 8.5:1), used where `on-canvas` / EdgeArrow | Visible only on keyboard focus. **Recommended.** |
| C2 | Seek bar fill vs track, light theme (thumb only shows on hover, so the fill is the position) | `seek-track` light `#00000030` → 2.88:1 | `#00000020` → 3.36:1 (track a bit lighter) | Slightly lighter track in the light theme. **Recommended.** |
| C3 | Unselected choice outline / text-button outline (`bar-border`) | 1.3–1.5:1 | a new `control-border` token `#858585` (dark: 3.8:1 on `#2b2b2b`, light: 3.3:1 on `#f3f3f3`) for ChoiceRow / TextButton outlines only | Stronger outlines (Windows 11 uses faint ones; the labels identify the controls, so WCAG 1.4.11 arguably doesn't require it). Optional. |
| C4 | Selected chip text on the translucent light bar | 4.43:1 | light `bar-background` alpha `d9` → `e6` (`#f9f9f9e6` → 4.92:1, dim text 5.21:1) | A little less translucency of the light bars. Optional. |
| C5 | Dark seek / slider track vs bar | 1.83:1 | leave: raising it lowers fill-vs-track (4.49:1 today); the track is decorative, the fill and thumb carry the value | No change recommended. |

## 5. Verification (cloud container, 2026-12-24)

- `headless-a11y.sh` (release, before and after): 15 screens, every shown interactive control
  named, PASS both times. Focus order after the fixes: Settings — Back → 5 tabs → radio
  buttons → switches → buttons (before: Tab never entered the page); dialog — check box →
  Cancel → Move to Trash, each with its name (before: an unnamed panel); edit mode — every
  enabled control; video — Seek and Volume now in the order; F1 unchanged (top bar after
  Fit, transport after Volume).
- Screenshots (`headless-ui-shots.sh`, Normal dark `--renderer=hardware` and Lite light
  `--renderer=software`, 19 screens each), pixel diff `compare -metric AE` against the
  baseline binary: 0 px on every screen except the two video frames (they differ as much
  between two baseline runs: playback position) and filmstrip thumbnails that were still
  loading in one run (a repeat run was 0 px). **No visual change.**
- Release `kinora` size: 34,411,296 → 34,462,240 bytes (+50,944 B; budget 35 MB).
- `headless-smoke.sh`, `headless-edit.sh` (9 checks), `headless-file-actions.sh` (21 checks):
  pass. File actions failed once out of six runs ("Open with from the error card": Enter on
  the error card did nothing in that run); the next five runs passed, the baseline passed 4/4.
  Cause not found — watch it in CI.

## 6. What remains (for the orchestrator / owner)

- **F1 (Tab skips most of the top bar and transport bar)**: needs a dedicated investigation
  with Slint: reproduce in a minimal winit app (the testing backend hides it), try Slint
  1.18.x patch releases / 1.19, then report upstream. A Kinora-side workaround (e.g. a
  custom Tab handler that moves focus through a known list) is possible but not minimal —
  decide after the upstream check. The headless script records the order
  (`focus-order.txt`), so a fix can be verified.
- F16, F18 and the contrast decisions C1–C4.
- Real screen readers: `docs/manual-tests/phase8-accessibility.md` (Orca on Mint 22, NVDA on
  Windows 11, keyboard only).
