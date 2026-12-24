# 28 — Freed is not returned: the allocator, RSS, and borrowing instead of cloning

**C# picture.** In .NET the GC owns the heap: it compacts the small-object heap, keeps
big arrays (≥ 85 KB) in the *Large Object Heap*, and decides when to give memory back to
the OS. Task Manager's "working set" can stay high after a burst of allocations until a
GC runs.

**Rust picture.** There is no GC. A `Vec<u8>` frees its buffer the moment it is dropped
(end of scope, or when the last `Arc` goes away) — deterministic, like `using`/`Dispose`
for every object. But "freed" means *handed back to the allocator*, which in a Linux
build is glibc's `malloc`. Whether the allocator returns the pages to the OS is its own
decision, and that is what RSS (`VmRSS`, the Linux working set) measures.

glibc serves big blocks with their own `mmap` (returned on free) and small ones from
*arenas* (kept for reuse). The size limit between the two starts at 128 KiB but **grows**
each time a big block is freed, up to 32 MiB. A photo viewer frees 4–48 MB images all
the time, so the limit grew, the images moved into the arenas, and the holes between
live blocks stayed resident: the Phase 8 soak test saw 1.17 GB RSS with only 290 MB in
use. No leak — every buffer was freed — but the memory never went back.

How we proved it (the method matters more than the numbers):
- `malloc_stats()` (via `gdb -p <pid>`) prints *system bytes* (taken from the OS) vs
  *in use bytes* (live blocks). A big gap = retention; a growing *in use* = a leak.
- `malloc_trim(0)` hands free pages back: RSS fell from 1,170 to 520 MB.
- Re-run with `MALLOC_MMAP_THRESHOLD_=1048576`: the same walk ended at 447 MB.

The fix pins the limit at 1 MiB with `mallopt` at start-up —
`crates/kinora_platform/src/alloc.rs`, called from `main.rs`. Behaviour is unchanged;
big pixel buffers simply get their own mapping, like .NET's LOH.

**Borrow instead of clone.** The same session found `render_image` copying the whole
decoded image for every frame (`Arc::new(image.clone())`, 12–48 MB) just to have a
uniform return type. Now the rotated copy is an `Option<Arc<RgbaImage>>`, and the code
borrows whichever exists (`crates/kinora_app/src/viewer.rs`, `render_image`):

```rust
let rotated = self.rotated_source(path, decoded, frame_index); // Option<Arc<RgbaImage>>
let source: &RgbaImage = rotated
    .as_deref()                                   // Option<&RgbaImage>
    .unwrap_or_else(|| frame_image(decoded, frame_index));
```

`as_deref()` turns `Option<Arc<T>>` into `Option<&T>` without copying — roughly C#'s
`ReadOnlySpan<T>` over an existing array instead of `.ToArray()`. The borrow checker
guarantees `source` can't outlive `rotated` or `decoded`.
