# Icons

A subset of **Fluent UI System Icons**, MIT licence (`LICENSE` in this folder), © Microsoft Corporation.

- Source: npm package `@fluentui/svg-icons` **1.1.348** (repository https://github.com/microsoft/fluentui-system-icons).
- Files: `<name>.svg` = `ic_fluent_<name>_20_regular.svg` / `<name>_20_regular.svg` in the package; `<name>_filled.svg` = the `_20_filled` variant. Not modified.
- Each file holds only `<svg>` and `<path>` elements (checked when copied: no scripts, links or embedded images).
- The licence notice is also in `about.hbs`, so it lands in `THIRD_PARTY_NOTICES.md`.
- Adding an icon: copy it from the same release (`npm pack @fluentui/svg-icons@1.1.348`), check its elements, add it to `../icons.slint`.

Icon list and where each is used: `docs/design/UI_SPEC.md` §6.
