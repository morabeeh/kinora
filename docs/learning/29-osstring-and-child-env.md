# 29 — `OsString` / `OsStr` and a child process's environment (≈ `ProcessStartInfo.Environment`)

**In plain words:** in C#, an environment variable is a `string`. On Linux it is really just **bytes** (often UTF-8, but not always: a folder called `café` in Latin-1 is legal). Rust refuses to pretend: `std::env::vars_os()` gives `(OsString, OsString)` pairs, and `OsString`/`OsStr` are to `String`/`&str` what an owned/borrowed **byte buffer of the OS's native text** is to a .NET string. You can always look at it lossily (`to_string_lossy()`, like decoding with replacement characters), but to change a value *without* corrupting it you work on the bytes (`std::os::unix::ffi::OsStrExt::as_bytes` — an extension trait, like a C# extension method you `using` in).

| C# / .NET | Rust (Kinora) |
|---|---|
| `string` env value | `OsString` (owned) / `&OsStr` (borrowed) |
| `Encoding.UTF8.GetBytes(value)` | `value.as_bytes()` (Unix only; no copy, no decoding) |
| `new ProcessStartInfo { Environment = { ["X"] = v } }` | `command.env("X", v)` |
| `psi.Environment.Remove("X")` | `command.env_remove("X")` |
| Process inherits the parent's environment | same: `Command` inherits unless told otherwise |

## Why Kinora needs it
An **AppImage** is a single file that mounts itself and starts our binary with extra variables (`APPDIR`, `APPIMAGE`, and our `LIBHEIF_PLUGIN_PATH` pointing into the bundle; other AppImages also set `LD_LIBRARY_PATH`, `PATH`…). If "Open with → GIMP" passed those on, GIMP would load *our* bundled libraries. So before starting any program, Kinora computes the original environment:

- `crates/kinora_platform/src/open_with/child_env.rs` — `changes(vars)` is a **pure function**: environment in, list of `Set`/`Remove` changes out, so the unit tests feed it fake environments (including a non-UTF-8 value) instead of touching the real one. `clean(&mut Command)` applies the changes. Outside an AppImage the list is empty: nothing changes.
- `open_with::spawn_detached` (Open with, Show in folder) and the wallpaper/`gsettings` calls go through `clean_child_env`.
- The shell side is `packaging/appimage/apprun-hooks/kinora-env.sh`: it saves `KINORA_ORIG_<NAME>` before changing a variable.

Rule of thumb: keep `OsString` as long as the value only travels between OS calls; convert to `String` only to show it to a person or compare with a known ASCII name.
