# 34 — Accessibility properties in Slint (≈ WPF AutomationProperties)

**C# analogy.** In WPF you write `AutomationProperties.Name="Zoom in"` and
`AutomationProperties.HelpText="Ctrl+="`, pick a control type (Button, Slider…) and UI
Automation hands that to Narrator/NVDA. Slint has the same idea as plain properties on any
element, `accessible-*`, and its AccessKit layer translates them to UI Automation on Windows
and to AT-SPI (Orca) on Linux.

| WPF / UIA | Slint |
|---|---|
| ControlType (Button, Slider, CheckBox, Tab…) | `accessible-role: button;` (must be a **constant**) |
| `AutomationProperties.Name` | `accessible-label` |
| `AutomationProperties.HelpText` | `accessible-description` (we put the shortcut there) |
| `IValueProvider` / `IRangeValueProvider` | `accessible-value`, `-value-minimum`, `-value-maximum` |
| `IToggleProvider` | `accessible-checkable`, `accessible-checked` |
| `IExpandCollapseProvider` | `accessible-expandable`, `accessible-expanded` |
| `IInvokeProvider.Invoke` | `accessible-action-default => { … }` |
| `AutomationProperties.LiveSetting="Polite"` | `accessible-live-region: polite;` |
| `Focusable="True"` | the element must be (or inherit) a `FocusScope` |
| `FocusVisualStyle` only for keyboard | `focus-on-click: false;` + draw the ring from `has-focus` |

```slint
component Chip inherits FocusScope {          // FocusScope = can take keyboard focus
    focus-on-click: false;                     // a mouse click doesn't show the ring
    accessible-role: button;
    accessible-label: root.item.label;         // the name a screen reader reads
    accessible-checkable: root.item.selected;
    accessible-checked: root.item.selected;
    accessible-action-default => { root.chosen(root.item.command); }
    key-pressed(event) => {                    // Enter / Space = click (like a WPF Button)
        if (event.text == Key.Return || event.text == " ") { root.chosen(root.item.command); return accept; }
        reject                                 // other keys bubble up to the window's shortcuts
    }
    …
}
```

**Gotchas we hit**
- A `Text` gets its text as the accessible name automatically. If you set
  `accessible-label` on it, the label *replaces* the text — add `accessible-value: <the text>`
  too, or the screen reader says "Elapsed" instead of "0:42".
- `visible: false` removes an element (and its children) from the Tab order and from the
  accessibility tree; something merely *covered* by another element stays in both. We hide
  the viewer chrome while Settings or edit mode covers it (`covered` in `app_window.slint`).
- On Linux nothing is published until an assistive technology is "enabled" on the AT-SPI
  bus (`org.a11y.Status.IsEnabled`). `xtask/scripts/headless-a11y.sh` sets that up and dumps
  the tree, like Accessibility Insights / Inspect.exe would on Windows.

**In our code:** `ButtonBase` in `crates/kinora_app/ui/widgets.slint` (every button),
`Chip`/`SeekBar`/`VolumeSlider` in `transport.slint`, `SectionTab` and the `page-focus`
anchor in `settings_page.slint`, the dialog's focus holder in `overlays.slint`. Audit:
`docs/accessibility-audit.md`.
