# 18 — `Rc`, `drop` order and "dispose this before that" (≈ `IDisposable` ordering in C#)

**In plain words:** Rust frees things at the end of their scope, in a fixed order, so most of the time you never think about cleanup. When two native objects depend on each other, you **choose the order** with explicit `drop(x)` calls, like calling `Dispose()` yourself instead of relying on the GC.

| C# | Rust | In Kinora |
|---|---|---|
| a reference shared by several owners (any class) | `Rc<T>` (one thread) / `Arc<T>` (many threads); `Rc::clone(&p)` copies the pointer, not the object | `Rc<Player>` shared by the video controller and backend A's GL slot (`crates/kinora_app/src/video.rs`) |
| `Dispose()` runs when *you* call it | `Drop::drop` runs when the last owner goes away; `drop(x)` ends `x` now | `Video::drop_backend` |
| fields disposed in declaration order (if you write it that way) | struct fields are dropped **top to bottom**; locals in **reverse** order | `RenderContext` frees the context, then the boxed callback |
| `using (var a = …) using (var b = …)` | destructure, then drop in the order you need | `let Active { output, player, .. } = active;` |

## The two orders we need (found by testing, Phase 3)
- **Backends A and C:** the *render context* must be freed **before** the player (libmpv requires it).
- **Backend B:** mpv draws into our *child window*, so the **player goes first**; destroying the window first made X log `BadDrawable` at exit.

`drop_backend` writes both orders explicitly, with a comment, instead of relying on field order that someone could reshuffle later.

## Why `Rc` and not `Arc` here
Everything in `kinora_app/src/video.rs` runs on the UI thread, so `Rc` (no atomic counter) is enough, and the compiler **refuses** to send an `Rc` to another thread (it isn't `Send`). Work from mpv's threads comes back as messages through `slint::invoke_from_event_loop`. In C# nothing stops you from touching a UI object from a worker thread; here it doesn't compile.
