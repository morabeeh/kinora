# 13 — `serde` and derive macros (≈ System.Text.Json + attributes)

**In plain words:** `#[derive(Serialize, Deserialize)]` generates the (de)serialisation code at compile time, like a System.Text.Json source generator. `#[serde(...)]` attributes play the role of `[JsonPropertyName]` and friends.

| C# | Rust | In our code |
|---|---|---|
| `[JsonPropertyName("wrap-around")]` on each property | `#[serde(rename_all = "kebab-case")]` on the struct | `Settings` in `crates/kinora_core/src/settings.rs` |
| default values for missing JSON members | `#[serde(default)]` + `impl Default for Settings` | same |
| `JsonSerializer.Deserialize<T>(text)` | `toml::from_str::<Settings>(text)` | `Settings::from_toml` |
| `enum` stored as string | enums serialise as `"zoom"`, `"navigate"`, … | `WheelAction`, `SortKey` |

## Never crash on a bad settings file
`Settings::from_toml` returns the settings **and** an optional error message. A broken file means defaults plus a log warning, never a dialog or crash (`crates/kinora_app/src/settings_store.rs`). Saving goes through `kinora_platform::fs::atomic_write`: write a temp file, `fsync`, then rename, so a power cut can't leave half a file.

## Other derives you'll see
`Debug` (≈ a generated `ToString()` for logging), `Clone` (explicit deep copy; Rust never copies heap data silently), `Copy` (cheap bitwise copy for small values like `Size`), `PartialEq/Eq/Hash` (≈ records' generated equality, needed for `HashMap` keys).
