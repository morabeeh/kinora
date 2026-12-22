# 15 — Pattern matching on slices, `let … else`, `if let` chains (≈ C# list patterns)

**In plain words:** `match` can look *inside* data (arrays, enums, tuples) and bind the pieces, much like C# 11 list patterns. That keeps byte-level parsing short and safe, with no index can go out of bounds.

| C# | Rust | In our code |
|---|---|---|
| `bytes is [0xFF, 0xD8, 0xFF, ..]` | `match bytes { [0xFF, 0xD8, 0xFF, ..] => Format::Jpeg, … }` | `crates/kinora_decode/src/sniff.rs` |
| `if (x is not Foo f) return;` | `let Some(item) = self.folder.current() else { return };` | `viewer.rs` (many) |
| `if (a is Loading l && isCurrent)` | `if let Shown::Loading { placeholder, .. } = &mut self.shown && is_current { … }` (edition 2024 "let chains") | `Viewer::on_job` |
| deconstruction `var (r, g, b) = px;` | `.as_chunks::<3>().0.iter().flat_map(\|&[r, g, b]\| [r, g, b, 255])` | `formats.rs` (RGB → RGBA) |

## Why we avoid `bytes[0]`
Indexing panics when out of range, and our lints forbid it outside tests (`indexing_slicing`). Slice patterns and `.get(range)` express "if there are at least N bytes…" without any possible panic. That matters, because every file is treated as hostile.
