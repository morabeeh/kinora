# 25 — A "newest request wins" worker (≈ `Channel.CreateBounded(1, DropOldest)`)

**In plain words:** while you drag a slider, the UI produces a new edit state every few milliseconds. Rendering each one would queue up work on a slow PC and the preview would lag behind your hand. So the preview thread keeps **one slot**: a new request overwrites the old one, and the thread always renders the newest.

| C# | Rust (`crates/kinora_app/src/viewer/edit.rs`, `PreviewWorker`) |
|---|---|
| `Channel.CreateBounded<Job>(new BoundedChannelOptions(1) { FullMode = DropOldest })` | `Mutex<PreviewSlot { job: Option<Job>, stop: bool }>` + `Condvar` |
| `await reader.ReadAsync()` | `while slot.job.is_none() { slot = wake.wait(slot)? }` |
| `writer.TryWrite(job)` | `slot.job = Some(job); wake.notify_one();` |
| `CancellationToken` to stop the loop | `slot.stop = true` set in `Drop for PreviewWorker` |

## Details
- `Condvar::wait` gives the lock back while sleeping and takes it again on wake-up — the same contract as `Monitor.Wait` in C#.
- Results carry a **generation number**; the UI ignores a result older than the one it already shows (a slow render can finish after a faster, newer one).
- The thread owns only `Arc`s (shared, read-only proxy image) and `Copy` values (`EditState`), so the compiler accepts it as `Send` without locks around the pixels.
- Dropping the edit session drops the worker, which sets `stop` and wakes the thread: no thread outlives edit mode.

## A Slint detail found on the way
Replacing a `for` model (`ModelRc::new(VecModel::from(...))`) recreates every row, including the slider under the mouse — the drag ended after one step. Keep one `Rc<VecModel<…>>` for the session and change rows with `set_row_data` (C#: update an item of an `ObservableCollection` instead of assigning a new collection).
