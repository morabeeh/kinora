# 11 — `RefCell`, `thread_local!` and re-entrancy (≈ dispatcher-affine view-model)

**In plain words:** the viewer state belongs to the UI thread only. Many Slint callbacks need to change it, so it is shared (`Rc`) **and** mutable (`RefCell`), and it lives in a per-thread global so worker results can find it again.

| C# | Rust | In our code |
|---|---|---|
| a view-model only touched on the Dispatcher thread | `Rc<RefCell<Viewer>>` | `crates/kinora_app/src/viewer.rs` |
| `[ThreadStatic] static Viewer current;` | `thread_local! { static VIEWER: RefCell<Option<Rc<RefCell<Viewer>>>> }` | top of `viewer.rs` |
| `Dispatcher.BeginInvoke(() => vm.OnDecoded(r))` | `slint::invoke_from_event_loop(move \|\| with_viewer(\|v\| v.on_job(done)))` | `viewer::install` |

## `RefCell` = borrow rules checked at runtime
Rust normally proves at compile time that nobody reads a value while someone else changes it. With shared ownership it can't, so `RefCell` checks at runtime: `borrow_mut()` while another borrow is active **panics**.

That can happen through **re-entrancy**: a viewer method changes the window, and the window immediately fires a callback that wants the viewer again. C# would just run the nested call on a half-updated object; Rust refuses. Our `with_viewer` uses `try_borrow_mut()` and, if the viewer is busy, re-schedules the call for the next event-loop turn with `slint::Timer::single_shot(Duration::ZERO, …)`. So there is no panic and no half-updated state.
