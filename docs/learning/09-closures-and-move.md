# 09 — Closures, `move` and `Box<dyn FnOnce>` (≈ lambdas, `Func<>`/`Action<>`, captured variables)

**In plain words:** a closure is a lambda. Rust makes you say *how* it holds the variables it uses, because the compiler must know who owns them and how long they live.

| C# | Rust | In our code |
|---|---|---|
| `x => x * 2` | `\|x\| x * 2` | everywhere |
| lambda capturing locals (by reference, always) | captures by reference by default; `move \|\| …` **moves** the captured values into the closure | `move \|\| run_job(&path, kind, …)` in `Viewer::submit` (`crates/kinora_app/src/viewer.rs`) |
| `Action` / `Func<T>` | `Fn` (call many times), `FnMut` (may change its captures), `FnOnce` (may be called once, consumes captures) | `WorkerPool::submit(…, work: impl FnOnce() -> R + Send + 'static)` (`crates/kinora_cache/src/pool.rs`) |
| storing a `Func<R>` in a field/queue | `Box<dyn FnOnce() -> R + Send>`: a heap-allocated closure of unknown concrete type | `type Work<R>` in `pool.rs` |

## Why `move` so often?
A job runs **later, on another thread**. If it only borrowed `path`, the borrow could outlive the original (a dangling reference, which C# hides behind the GC). `move` gives the closure its own copy, so it is self-contained. `'static` in the bound says "contains no borrowed references", and `Send` says "may cross threads" (note 07).

## Pattern used in `main.rs`
```rust
window.on_drag_move(|x, y| {
    let at = (f64::from(x), f64::from(y));
    with_viewer(move |v| v.drag_move(at));   // `at` is moved into the inner closure
});
```
Slint keeps the outer closure (an `Fn`, called on every mouse move); the inner one is an `FnOnce` run immediately or retried on the next event-loop turn.
