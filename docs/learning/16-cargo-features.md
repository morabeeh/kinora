# 16 — Cargo features and `cfg` (≈ `#if` symbols + optional package references)

**In plain words:** a *feature* is a compile-time switch that can also pull in an optional dependency. We use one so a build without the native HEIF library is still possible.

| C# | Rust | In our code |
|---|---|---|
| `<DefineConstants>HEIF</DefineConstants>` + `#if HEIF` | `[features] heif = ["dep:libheif-rs"]` + `#[cfg(feature = "heif")]` | `crates/kinora_decode/Cargo.toml`, `formats.rs` |
| conditional `<PackageReference Condition=…>` | `libheif-rs = { …, optional = true }` | same |
| `#if WINDOWS` / `RuntimeInformation.IsOSPlatform` | `#[cfg(windows)]`, `cfg!(target_os = "macos")` (the macro form is a plain `bool`, both branches still compile) | `kinora_platform/src/folder.rs`, `main.rs` (`open_dialog`) |
| per-RID package | `[target.'cfg(windows)'.dependencies]` | `kinora_app/Cargo.toml`: Skia renderer only on Windows/macOS |

## Defaults and turning them off
`heif` is on by default. `cargo build -p kinora_app --no-default-features` builds without libheif; HEIC files then show the friendly "not supported by this build" card (`DecodeError::NotCompiled`). Features are **additive**: if any crate in the build enables a feature, everyone gets it.
