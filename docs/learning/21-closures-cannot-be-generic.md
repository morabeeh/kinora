# 21 — Why a closure can't be generic (≈ C# lambdas vs. generic local functions)

**In plain words:** in Rust a closure has one fixed parameter type. If you need "the same little helper for several types", write a small generic **function** instead.

| C# | Rust |
|---|---|
| `Func<string, T> parse = …` — not possible either: lambdas can't introduce `T` | `let parse = \|v\| …;` — one concrete type, decided by the first call |
| generic local function `T Parse<T>(string v) { … }` | `fn choice<T: DeserializeOwned>(key: &str, value: &str) -> Result<T, …>` |

## Where we hit it
`kinora_core::settings_ui::set` first had `let choice = || parse_word(value)…;` and used it for `ThemeChoice`, `SortKey`, `WheelAction`… The compiler fixed the closure's return type to the **first** use (`ThemeChoice`) and rejected the others ("expected `SortKey`, found `ThemeChoice`"). The fix is the generic function `choice::<T>()` in `crates/kinora_core/src/settings_ui.rs`; the compiler picks `T` from the field being assigned.

## Rule of thumb
Closures: capture local state, one shape. Generic `fn`: no captured state, many types. If you need both, pass the state in as arguments.
