# Kinora architecture

> State: v1 feature set implemented (Phases 2–7; Phase 8, hardening for 1.0, in progress). The design comes from PROJECT_BRIEF.md §7;
> details of later phases are in the ADRs (`docs/adr/`), `docs/design/UI_SPEC.md` and the crate docs.

## Crates

```mermaid
graph TD
    app[kinora_app<br/>binary · Slint UI · wiring]
    core[kinora_core<br/>pure logic, no I/O]
    decode[kinora_decode<br/>sniffing · decoding]
    cache[kinora_cache<br/>byte-budgeted LRU]
    video[kinora_video<br/>libmpv FFI · backends A/B/C]
    edit[kinora_edit<br/>edit pipeline · atomic save]
    platform[kinora_platform<br/>OS integration · hardware]

    app --> core & decode & cache & video & edit & platform
    decode --> core
    edit --> core & decode
    video --> core
    platform --> core
```

Rules: `kinora_core` depends on no other Kinora crate, and there are no cycles. Platform-specific code lives only in `kinora_platform`, plus the GL parts of `kinora_video`. `unsafe` is allowed only in those two crates. The arrows are the actual dependencies; `kinora_cache` is generic and depends on no other Kinora crate.

## Threading model (images: implemented in Phase 2; mpv: Phase 3)

```mermaid
graph LR
    UI[UI thread<br/>Slint event loop] -- jobs with priority + generation id --> Pool[decode pool<br/>N-1 workers]
    Pool -- results via slint::invoke_from_event_loop --> UI
    UI -- commands --> MPV[libmpv<br/>one lazy instance]
    MPV -- typed events --> UI
    Scan[directory scan thread] -- sibling list --> UI
```

- The UI thread never blocks on disk, decoding or mpv.
- When the user navigates, stale decode jobs are dropped before they start (by generation id).
- Pool sizes, cache budgets and preload distances all come from the hardware profile (Lite/Typical/High).

## Image path (Phase 2)
1. **Open:** `main.rs` parses arguments → single instance (`kinora_platform::single_instance`: a second launch sends its paths over a local socket and exits) → hardware profile + renderer choice (`renderer.rs`, ADR 0004) → `viewer::install`.
2. **Scan:** a background thread lists the folder (`kinora_platform::folder::scan`, names only: no metadata up front). Meanwhile the opened file is already decoding. `kinora_core::folder::FolderModel` holds the naturally sorted list and the current position.
3. **Decode:** `viewer.rs` asks `kinora_core::preload::plan` which neighbours to prepare, bumps the pool's generation (stale jobs are dropped before they start) and submits jobs: `Current` first, then `Ahead`/`Neighbour`. Workers call `kinora_decode::decode`, which sniffs the format and decodes **screen-sized** (JPEG via DCT scaling) unless the user zoomed past 100 %. Panics are caught per job. For JPEG/TIFF an embedded EXIF thumbnail is shown first.
4. **Cache:** results land in `kinora_cache::ByteLru` (byte budget from the hardware tier). The current image is protected from eviction.
5. **Present:** `kinora_core::geometry::plan` turns view state (fit or zoom + centre, rotation) into a crop and an output size in *physical* pixels. `kinora_decode::viewport::Scaler` renders exactly that rectangle (`fast_image_resize`), `frame.rs` flattens alpha onto the checkerboard, and Slint shows the buffer 1:1. The same pixels are produced with every renderer, so GPU and software modes look identical.
