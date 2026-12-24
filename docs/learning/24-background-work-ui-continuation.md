# 24 — "Do it off the UI thread, then update the UI" (≈ `await Task.Run(...)` on the dispatcher)

**In plain words:** Slint, like WPF, must only be touched from the UI thread. Slow work (asking the shell for apps, moving a file to the Recycle Bin, decoding a 24 MP photo for the clipboard) runs on a helper thread; its result is posted back with `slint::invoke_from_event_loop`, which is Slint's `Dispatcher.InvokeAsync`.

```rust
// crates/kinora_app/src/viewer/actions.rs
run_off_ui(
    "trash",
    move || trash::trash(&path),               // ≈ Task.Run(() => Trash(path))
    move |v, result| v.on_trashed(item, result) // ≈ the code after `await`, on the UI thread
);
```

| C# | Rust |
|---|---|
| `var r = await Task.Run(Work); Update(r);` | `run_off_ui(name, work, done)` |
| the compiler checks nothing about thread safety | `work` must be `Send` (safe to move to another thread); the compiler refuses to capture a UI object (`Rc`, `slint::Weak`) in it |
| `Dispatcher.InvokeAsync(() => …)` | `slint::invoke_from_event_loop(move \|\| …)` |

## Two details that bite
- **The user may have moved on.** When the "Open with" list comes back, `show_open_with` first checks that the same file is still shown; otherwise it drops the result (C#: check a `CancellationToken` or a version number after `await`). The folder watcher does the same with `watch_generation`.
- **Private fields from a child module.** `viewer/actions.rs` is declared inside `viewer.rs` (`mod actions;`), so it may read `Viewer`'s private fields: Rust privacy is per module tree, similar to a C# nested class seeing its outer class's privates. That let Phase 5 add a whole file of features without making fields `pub`.
