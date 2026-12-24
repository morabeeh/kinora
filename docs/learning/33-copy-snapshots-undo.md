# 33 — `Copy` value types and snapshot undo (≈ `readonly record struct` + `with`)

**In plain words:** the whole edit (rotation, straighten, crop, seven sliders) is one small value. Undo keeps a list of those values and moves a cursor — no "inverse operations" to get wrong.

| C# | Rust | In our code |
|---|---|---|
| `readonly record struct EditState(...)` | `#[derive(Clone, Copy, PartialEq)] struct EditState` | `crates/kinora_edit/src/stack.rs` |
| `state with { Crop = rect }` | `state.with(Op::Crop(rect))` returns a new value | `EditState::with` |
| `==` on records (value equality) | `#[derive(PartialEq)]` | "did this change anything?" in `EditStack::push` |
| Command pattern + memento list | `Vec<EditState>` + `cursor` | `EditStack` |

## `Copy` vs `Clone`
A `Copy` type is duplicated by a plain bit copy on assignment, like a C# struct; nothing is moved or shared. Only types made of other `Copy` types (numbers, `bool`, small arrays, other `Copy` structs) may be `Copy` — a `Vec` can't, because copying it would need a heap allocation (that's `Clone`, an explicit `.clone()`).

## Merging a drag into one undo step
Dragging a slider produces dozens of values. `EditStack::apply_dragging` replaces the top snapshot while the same slider keeps moving, and `end_drag()` (mouse released) closes the step — like coalescing `TextChanged` events into one undo unit in a text box.

## Orientation as a tiny group
Rotate and flip combine into one of only eight values (`Orient` in `crates/kinora_edit/src/orient.rs`), so pressing "rotate right" four times is the identity, not four stored operations. A property test checks that combining two values gives the same pixels as applying them one after another.
