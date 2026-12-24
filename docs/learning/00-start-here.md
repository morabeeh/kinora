# 00 — Start here

These notes explain each Rust concept the first time Kinora uses it. Each note compares it with C# and points at the real code. Read them in order. Each one takes about 5 minutes.

| # | Note | C# idea it maps to |
|---|---|---|
| 01 | [Cargo workspace](01-cargo-workspace.md) | `.sln` + `.csproj` + `Directory.Build.props` |
| 02 | [`Result`, `?` and `anyhow`](02-result-and-anyhow.md) | exceptions, `try/catch`, rethrow |
| 03 | [Slint basics](03-slint-basics.md) | XAML, bindings, source generators |
| 04 | [Lints and clippy](04-lints-and-clippy.md) | Roslyn analyzers, `.editorconfig`, `TreatWarningsAsErrors` |
| 05 | [FFI and `unsafe`](05-ffi-and-unsafe.md) | P/Invoke, `SafeHandle`, `unsafe` blocks |
| 06 | [Traits and `dyn`](06-traits-and-dyn.md) | interfaces, DI, generics constraints |
| 07 | [Threads, channels, `Send`/`Sync`](07-threads-channels-send-sync.md) | `Thread`, `BlockingCollection`, `Dispatcher.Invoke` |
| 08 | [Build scripts and linking](08-build-scripts-and-linking.md) | `NativeLibrary`, import `.lib` files, NuGet native assets |
| 09 | [Closures and `move`](09-closures-and-move.md) | lambdas, `Func<>`/`Action<>`, captured variables |
| 10 | [Generics and bounds](10-generics-and-bounds.md) | generic constraints, `IComparable<T>` |
| 11 | [`RefCell`, `thread_local!`, re-entrancy](11-refcell-and-thread-local.md) | dispatcher-affine view-model, `[ThreadStatic]` |
| 12 | [`Mutex` + `Condvar`, `catch_unwind`](12-mutex-condvar-catch-unwind.md) | `Monitor.Wait/Pulse`, try/catch in workers |
| 13 | [`serde` and derives](13-serde-and-derive.md) | System.Text.Json + attributes, records |
| 14 | [Property tests (`proptest`)](14-property-tests.md) | FsCheck |
| 15 | [Slice patterns, `let … else`](15-patterns-let-else.md) | C# list patterns, `is not … return` |
| 16 | [Cargo features and `cfg`](16-cargo-features.md) | `#if`, conditional package references |
| 17 | [Our own libmpv bindings](17-ffi.md) | hand-written P/Invoke, `SafeHandle`, `GCHandle` callbacks |
| 18 | [`Rc` and drop order](18-rc-and-drop-order.md) | `IDisposable` and dispose order |
| 19 | [Translations with `@tr` and `.po`](19-translations.md) | `.resx` resources |
| 20 | [Slint models and globals](20-slint-models-and-globals.md) | `ObservableCollection<T>`, `App.xaml` resources |
| 21 | [Why a closure can't be generic](21-closures-cannot-be-generic.md) | generic local functions |
| 22 | [`#[cfg]` modules per OS](22-cfg-per-platform.md) | `#if WINDOWS` + partial classes |
| 23 | [Windows COM from Rust](23-com-with-the-windows-crate.md) | the RCW |
| 24 | [Work off the UI thread, then update the UI](24-background-work-ui-continuation.md) | `await Task.Run(...)` on the dispatcher |
| 25 | [A newest-request-wins worker](25-latest-wins-worker.md) | `Channel.CreateBounded(1, DropOldest)` |
| 26 | [Packaging with `cargo xtask`](26-xtask-packaging.md) | MSBuild targets / a `dotnet` tool |
| 27 | [Fuzzing with cargo-fuzz](27-fuzzing.md) | SharpFuzz / AFL for .NET |
| 29 | [`OsString` and a child process's environment](29-osstring-and-child-env.md) | `ProcessStartInfo.Environment` |
| 30 | [Scoped threads and a cancel flag](30-scoped-threads.md) | `Parallel.For`, `CancellationToken` |
| 31 | [Drop guards and the atomic save](31-drop-guards-atomic-save.md) | `using` / `finally`, `File.Replace` |
| 32 | [Parsing binary formats safely](32-byte-parsing.md) | `ReadOnlySpan<byte>` + `BinaryPrimitives` |
| 33 | [`Copy` value types and snapshot undo](33-copy-snapshots-undo.md) | `readonly record struct` + `with` |
| 34 | [Accessibility properties in Slint](34-slint-accessibility.md) | WPF `AutomationProperties` |

## Where to start reading the code
1. [`crates/kinora_app/src/main.rs`](../../crates/kinora_app/src/main.rs) is the entry point, like `Program.cs`.
2. [`crates/kinora_app/ui/app_window.slint`](../../crates/kinora_app/ui/app_window.slint) is the window, like `MainWindow.xaml`.
3. [`Cargo.toml`](../../Cargo.toml) (root) is the workspace, its shared dependencies and the lint rules.

## Daily commands
```
cargo check                 # fast "does it compile?"  (≈ dotnet build without output)
cargo run -p kinora_app     # build + run               (≈ dotnet run --project)
cargo test --workspace      # all tests                 (≈ dotnet test)
cargo xtask check-all       # everything CI checks
```
Also see `RUST_FOR_DOTNET_DEVS.md` in the repo root for the big-picture comparison table.
