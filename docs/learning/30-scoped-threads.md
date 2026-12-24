# 30 — Scoped threads and a cancel flag (≈ `Parallel.For` over a `Span<T>`, `CancellationToken`)

**In plain words:** an export splits the output image into horizontal bands and renders them on several threads at once; the UI can cancel it at any time.

| C# | Rust | In our code |
|---|---|---|
| `Parallel.For(0, bands, i => Render(span.Slice(...)))` | `std::thread::scope(\|s\| for band in pixels.chunks_mut(n) { s.spawn(…) })` | `render_with` in `crates/kinora_edit/src/render.rs` |
| `CancellationTokenSource.Cancel()` / `token.IsCancellationRequested` | `Arc<AtomicBool>`: `store(true)` / `load()` | `CancelToken` in `crates/kinora_edit/src/cancel.rs` |
| `IProgress<float>` | `&(dyn Fn(f32) + Sync)` — a callback that may be called from several threads | `progress` parameter of `render_with` / `export` |
| `Interlocked.Add(ref done, n)` | `AtomicUsize::fetch_add(n, Ordering::Relaxed)` | rows-done counter in `render_with` |

## Why *scoped* threads
`std::thread::spawn` needs `'static` data (it could outlive the caller), so you would have to clone or `Arc` the image. `thread::scope` guarantees every thread it starts has finished when the scope ends, so threads may **borrow** local data — here the source image and disjoint `&mut` bands of the output. The borrow checker proves the bands don't overlap: `chunks_mut` hands out non-overlapping mutable slices, the same way `Span<T>.Slice` would, but checked at compile time. No locks are needed.

## `Sync` on the callback
`dyn Fn(f32) + Sync` means "a closure that is safe to call from several threads at the same time" (C# has no such marker; you'd just hope). A closure that mutates a plain variable is not `Sync` and won't compile there; use an atomic or a `Mutex` inside it.
