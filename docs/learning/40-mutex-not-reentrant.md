# 40 — `Mutex` is not re-entrant, and `Drop` runs where a value dies

**In plain words:** C#'s `lock` lets the same thread enter the same lock again. Rust's `std::sync::Mutex` does not: a thread that locks a mutex it already holds **hangs forever** (or panics). And Rust runs destructors (`Drop`) exactly where a value goes out of scope — so if that happens while you hold a lock, the destructor runs *inside* the lock.

| C# | Rust (`crates/kinora_cache/src/pool.rs`) |
|---|---|
| `lock (q) { lock (q) { … } }` works (Monitor is re-entrant) | `let a = m.lock(); let b = m.lock();` deadlocks |
| finalizers run later, on the finalizer thread | `Drop` runs right now, on this thread |
| `queue.RemoveAll(j => j.Stale)` inside `lock` is harmless | `heap.retain(...)` inside the lock drops the removed jobs — and their captured data — while still locked |

## What went wrong (CACHE-02)
`WorkerPool::advance_generation` removed stale jobs with `retain` while holding the queue lock. Each job is a closure; dropping it drops everything it captured. If one of those values touches the pool in its `Drop` (e.g. calls `queued()`), it locks the same mutex again → deadlock on the UI thread.

## The fix pattern
Move the values out under the lock, release the lock, *then* let them drop:

```rust
let mut queue = shared.queue.lock()…;
let (keep, stale): (Vec<_>, Vec<_>) = std::mem::take(&mut queue.heap).into_vec().into_iter().partition(…);
queue.heap = BinaryHeap::from(keep);
drop(queue); // unlock
drop(stale); // destructors run here, lock-free
```

`drop(x)` is just "end `x`'s lifetime now" (C#: calling `Dispose()` early). The regression test `stale_jobs_are_dropped_outside_the_lock` hangs on the old code and is wrapped in a 5-second timeout so it fails instead.
