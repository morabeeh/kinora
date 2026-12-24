# 23 — Calling Windows COM from Rust (≈ the RCW you never see in C#)

**In plain words:** in C# a COM interface (say `IShellItem`) is wrapped in a Runtime Callable Wrapper that calls `AddRef`/`Release` for you. Microsoft's `windows` crate does the same in Rust: an `IShellItem` value *is* a ref-counted pointer, and dropping it calls `Release`. What C# does implicitly you do explicitly here: initialise COM on the thread, and mark each call `unsafe`.

| C# | Rust (`windows` crate) |
|---|---|
| `[STAThread]` / `Thread.SetApartmentState` | `CoInitializeEx(None, COINIT_APARTMENTTHREADED)`, balanced by `CoUninitialize` (we wrap both in a guard struct, `Com`, whose `Drop` uninitialises) |
| `foreach (var h in handlers)` | `loop { list.Next(&mut slot, Some(&mut fetched)) … }` |
| `string name = handler.UIName;` (marshalled for you) | `handler.GetUIName()` returns a `PWSTR` you must copy and then free with `CoTaskMemFree` |
| `COMException` | `windows::core::Result<T>` (`Err` carries the `HRESULT`) |

## Where we use it
`crates/kinora_platform/src/open_with/win.rs`: `SHAssocEnumHandlers(".jpg", ASSOC_FILTER_RECOMMENDED)` lists the same apps as Explorer's "Open with" submenu; launching one is `SHCreateItemFromParsingName` → `BindToHandler(BHID_DataObject)` → `IAssocHandler::Invoke`. `take_string` shows the copy-then-free pattern. "Choose another app…" is `SHOpenWithDialog`.

## Rules of thumb
- Every `unsafe { … }` gets a `// SAFETY:` comment saying why the pointers are valid (CLAUDE.md).
- COM objects are tied to the thread that created them: create, use and drop them on the same helper thread (we never send them to the UI thread).
- Prefer the high-level crate (`windows`) for COM; for plain C functions (`SystemParametersInfoW`, registry) the lighter `windows-sys` is enough. Both were already in our tree through Slint, so they cost no new dependency.
