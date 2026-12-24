# 19 — Translations: `@tr`, gettext `.po` files and "bundled" catalogues (≈ `.resx` resources in C#)

**In plain words:** every text the user sees is written in English in the code and wrapped in a marker. A translator later writes a catalogue (a `.po` file) that maps each English text to another language, and the app picks the catalogue that matches the OS language.

| C# / .NET | Kinora (Slint + Rust) | In our code |
|---|---|---|
| `Resources.resx` + `Resources.de.resx` | `translations/de/LC_MESSAGES/kinora_app.po` (gettext format, one per language) | `crates/kinora_app/translations/README.md` |
| `Properties.Resources.OpenFile` | `@tr("Open…")` in `.slint` files — the English text *is* the key | every `.slint` file |
| satellite assemblies loaded at run time | **bundled**: `slint-build` compiles the `.po` files into the binary (`with_bundled_translations`) | `crates/kinora_app/build.rs` |
| `CultureInfo.CurrentUICulture = …` | `slint::select_bundled_translation("de")` | `select_language()` in `main.rs` |
| string formatting `string.Format("{0} s", n)` | `@tr("Back {} seconds", n)` | `ui/transport.slint` |
| — | Rust-side strings: `chrome::tr("…")` (identity today, a marker for the extractor) | `crates/kinora_app/src/chrome.rs` |

## Why "bundled" instead of runtime gettext
Runtime gettext needs `libintl` and `.mo` files next to the program — fine on Linux, awkward on Windows. Bundling puts everything in the one binary, so the Windows and Linux builds behave the same.

## Contexts
Slint uses the **component name** as the gettext *context* (`msgctxt "EmptyScreen"`). The same English word can then be translated differently in two places (e.g. "Open" as a button vs. as a state).

## Test it (done in Phase 4)
1. Create `translations/de/LC_MESSAGES/kinora_app.po` with one entry:
   ```
   msgctxt "EmptyScreen"
   msgid "Open a photo or video"
   msgstr "Foto oder Video öffnen"
   ```
2. `cargo run -p kinora_app` with `LANG=de_DE.UTF-8` → the start screen shows the German text.
3. Delete the file again (v1 ships English only). Slint refuses an *empty* translations folder, so `build.rs` only turns bundling on when a `.po` file exists.
