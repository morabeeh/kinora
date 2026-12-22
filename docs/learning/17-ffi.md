# 17 — Our own libmpv bindings: handles, callbacks, threads (≈ a hand-written P/Invoke layer)

**In plain words:** in Phase 1 a crate (`libmpv2-sys`) generated the C declarations. In Phase 3 we write them ourselves in **one file**, `crates/kinora_video/src/ffi.rs`, and wrap them in safe types. That way we control exactly which libmpv we link (dynamically, LGPL) and which version we expect (client API 2.x, checked at start-up).

| C# | Rust | In Kinora |
|---|---|---|
| `[DllImport("libmpv-2")] static extern IntPtr mpv_create();` | `unsafe extern "C" { pub fn mpv_create() -> *mut MpvHandle; }` + `cargo:rustc-link-lib=dylib=mpv` in `build.rs` | `ffi.rs`, `crates/kinora_video/build.rs` |
| `[StructLayout(LayoutKind.Sequential)] struct mpv_event` | `#[repr(C)] pub struct MpvEvent { … }` (same field order as `client.h`) | `ffi::MpvEvent` |
| an opaque `IntPtr` handle | an empty `#[repr(C)]` type that is only used behind a pointer | `ffi::MpvHandle` |
| `SafeHandle` | `struct Handle(NonNull<MpvHandle>)` + `impl Drop` → `mpv_terminate_destroy` | `player.rs` |
| a delegate + `GCHandle.Alloc(state)` passed as `void*` | `Box::into_raw(Box::new(closure))` passed as `*mut c_void`, turned back with `&*ptr` in an `extern "C" fn`; freed with `Box::from_raw` in `Drop` | `render.rs`, `RenderContext::create` / `Drop` |
| "this object may be used from any thread" | `unsafe impl Send for Handle {}` / `unsafe impl Sync` — *we* promise it, because libmpv documents its client API as thread-safe | `player.rs` |
| `[ThreadStatic]` static field | `thread_local! { static LOADER: Cell<…> }` | `gl.rs` (the GL loader Slint lends us for one callback) |

## Rules we follow here
1. **One owner per C object.** `Handle` owns `mpv_handle`; `RenderContext` owns `mpv_render_context` *and* holds an `Arc<Handle>`, so mpv can never be destroyed before a render context that uses it (Rust's version of "dispose the child before the parent").
2. **Callbacks do almost nothing.** mpv calls ours on its own threads; we only notify a condition variable or post to the UI thread (`slint::invoke_from_event_loop`). libmpv forbids calling most mpv functions from the render thread, so sizes come in through events instead (`SoftwareOutput::set_video_size`).
3. **Strings:** Rust strings are not NUL-terminated. Outgoing: `CString::new(s)?` (fails on an inner NUL → `VideoError::Nul`). Incoming: `CStr::from_ptr(p).to_string_lossy()`, then `mpv_free` if mpv allocated it.
4. **No `transmute` any more.** Phase 1 stretched a borrowed loader to `'static`. Now the loader is stored as a plain pointer in a thread-local only while the call runs (`with_loader`), and reset by a guard even on early return.

## Where to look
`ffi.rs` (declarations) → `player.rs` (safe `Player`, event thread) → `render.rs` (render contexts, backend C) → `gl.rs` (backend A) → `window.rs` (backend B: X11 via x11rb, Win32 via windows-sys). The app uses only the safe API (`crates/kinora_app/src/video.rs`).
