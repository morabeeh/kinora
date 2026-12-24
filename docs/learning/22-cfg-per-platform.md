# 22 — One API, three operating systems: `#[cfg]` modules (≈ `#if WINDOWS` + partial classes)

**In plain words:** Rust compiles only the code whose `#[cfg(...)]` condition matches the target. We write one public function and, behind it, one private `imp` module per OS. Callers never see the OS.

| C# | Rust |
|---|---|
| `#if WINDOWS … #elif LINUX … #endif` | `#[cfg(windows)] mod imp { … }`, `#[cfg(all(unix, not(target_os = "macos")))] mod imp { … }` |
| `OperatingSystem.IsWindows()` at run time | `cfg!(windows)`: a compile-time `true`/`false` you can use in normal `if`s |
| platform-specific NuGet package | `[target.'cfg(windows)'.dependencies]` in `Cargo.toml`: the crate isn't even downloaded on Linux |

## Where we use it
- `crates/kinora_platform/src/trash.rs`: `pub fn trash(path)` calls `imp::trash`. Linux's `imp` is our own freedesktop Trash code; the Windows/macOS `imp` calls the `trash` crate, which is only a dependency on those targets.
- `crates/kinora_platform/src/open_with/mod.rs`: `apps_for`, `launch` and `choose_other` each have a `#[cfg]` block per OS; the `.desktop` parser itself (`desktop_entry.rs`) is **not** behind `cfg`, so its unit tests run on Windows and macOS CI too.
- `const fn can_undo() -> bool { !cfg!(target_os = "macos") }` lets the UI hide "Undo" where it can't work.

## Rules of thumb
- Keep the `cfg` at the edge (one `imp` module), not sprinkled through the logic.
- Every OS must still compile: an item used on only one OS gets the same `cfg`, or the compiler warns "never used" there (we hit this with `spawn_detached`, which Windows doesn't need).
- Check other targets from Linux: `cargo clippy -p kinora_platform --target x86_64-pc-windows-msvc` (works for every crate except the app, whose AVIF decoder needs MSVC's assembler).
