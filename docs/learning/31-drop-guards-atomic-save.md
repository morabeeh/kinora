# 31 — Drop guards and the atomic save (≈ `using` / `try … finally`, `File.Replace`)

**In plain words:** saving writes a hidden temp file next to the target, flushes it to disk, then renames it over the target. If anything fails first, the temp file is deleted and the original is untouched.

| C# | Rust | In our code |
|---|---|---|
| `try { … } finally { File.Delete(temp); }` | a small struct whose `Drop` deletes the file (`TempFile`) | `write_atomic_with` in `crates/kinora_edit/src/save.rs` |
| setting a `committed = true` flag before `finally` | `guard.disarm()` consumes the guard after the rename | same |
| `FileMode.CreateNew` | `OpenOptions::new().write(true).create_new(true)` | same |
| `stream.Flush(flushToDisk: true)` | `file.sync_all()` | same |
| `File.Move(temp, target, overwrite: true)` | `std::fs::rename(temp, target)` (replaces the target; atomic on Linux, `MoveFileExW(REPLACE_EXISTING)` on Windows) | same |

## Why `Drop` instead of `finally`
`Drop::drop` runs whenever the value goes out of scope: on a normal return, on every early `?` return, and while a panic unwinds. So one guard covers all the error paths without repeating cleanup code — like `using var guard = …;` in C# 8. The test `interrupted_write_never_damages_the_original` (`crates/kinora_edit/src/save_tests.rs`) fails a write half-way and even panics inside it, then checks that the original's bytes are unchanged and no temp file is left.

## The steps, and why each one matters
1. **Same folder** for the temp file: a rename is only atomic within one file system.
2. **`sync_all` before rename**: otherwise a power cut could leave a renamed but empty file.
3. **Rename**: readers see either the whole old file or the whole new one, never half.
4. **fsync the folder** (Unix): makes the rename itself survive a power cut.
