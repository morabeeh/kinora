# 12 — `Mutex` + `Condvar`, poisoning and `catch_unwind` (≈ `Monitor.Wait/Pulse`, try/catch in a worker)

**In plain words:** the decode workers sleep until a job arrives, take the most urgent one, and survive a crashing decoder.

| C# | Rust | In our code |
|---|---|---|
| `lock (queue) { … }` | `let mut q = queue.lock()…;` the guard unlocks when it goes out of scope | `worker_loop` in `crates/kinora_cache/src/pool.rs` |
| `Monitor.Wait(queue)` / `Monitor.Pulse(queue)` | `condvar.wait(guard)` / `condvar.notify_one()` | same |
| `PriorityQueue<Job, int>` | `std::collections::BinaryHeap<Job>` (max-heap; our `Ord` makes "urgent" the max) | `Queue::heap` |
| `try { job(); } catch (Exception) { … }` around a worker | `std::panic::catch_unwind(AssertUnwindSafe(work))` | `worker_loop`, and `kinora_decode::decode` |

## Poisoned locks
If a thread panics while holding a `Mutex`, Rust marks it *poisoned*, and `lock()` then returns `Err`. Our queue holds plain data that is always consistent between statements, so we take the data anyway: `.lock().unwrap_or_else(PoisonError::into_inner)`. No `unwrap()`, no cascade of panics.

## Why `catch_unwind` needs `panic = "unwind"`
A Rust panic is not an exception you're meant to use for control flow. But a buggy third-party decoder may panic on a hostile file, and `catch_unwind` turns that into a `JobPanicked` result instead of killing the app. It only works if panics *unwind* the stack, which is why `Cargo.toml` keeps `panic = "unwind"` in the release profile.
