# Translations

Kinora's UI strings are translated with gettext `.po` files that are **compiled into the
binary** (Slint "bundled translations", `build.rs`). No gettext runtime is needed.

- Layout: `translations/<lang>/LC_MESSAGES/kinora_app.po`, e.g. `de/LC_MESSAGES/kinora_app.po`.
- Language: picked at start from the OS locale (`main.rs`, `select_language`); English is the
  source language and needs no file.
- Extract the template: `cargo xtask tr-extract` (runs Slint's `slint-tr-extractor` over
  `ui/*.slint` and writes `translations/kinora_app.pot`). Rust-side strings are marked with
  `chrome::tr("…")`; add them to the template with `xgettext --keyword=tr` (see
  `docs/learning/19-translations.md`).
- v1 ships English only (brief §5.10); the plumbing is complete so adding a language is
  just a `.po` file.
