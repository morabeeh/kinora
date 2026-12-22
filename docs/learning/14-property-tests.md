# 14 — Property-based tests with `proptest` (≈ FsCheck / CsCheck)

**In plain words:** instead of writing five examples, you state a rule that must hold for **every** input, and the library tries hundreds of random inputs. On a failure, it *shrinks* the input to the smallest one that still fails.

| C# (FsCheck) | Rust (`proptest`) | In our code |
|---|---|---|
| `Prop.ForAll(Arb.Default.String(), s => …)` | `proptest! { #[test] fn name(s in "\\PC{0,12}") { … } }` | `natural_sort.rs` tests |
| generators | strategies: ranges (`0u32..30_000`), regexes, `prop::collection::vec(any::<u8>(), 0..512)` | `geometry.rs`, `kinora_decode/tests/decode.rs` |
| `Assert` | `prop_assert!`, `prop_assert_eq!` | same |

## Rules we check
- Natural sort is a **total order**: antisymmetric, transitive, and equal only for identical names. A sort comparator that breaks these can make sorting misbehave.
- The zoom/pan **crop rectangle is always inside the image**, for any image size, window size, zoom and centre (`geometry.rs`).
- The byte-budgeted LRU **never exceeds its budget** (`kinora_cache/src/lru.rs`).
- "Fuzz-lite": random bytes behind real magic numbers **never panic** the decoder (`kinora_decode/tests/decode.rs`). Real fuzzing with `cargo-fuzz` comes in Phase 8.
