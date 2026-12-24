# 42 — Panic hooks, and why `catch_unwind` cannot catch everything (≈ `AppDomain.UnhandledException` + `Environment.FailFast`)

**In plain words:** a Rust panic normally *unwinds* like a .NET exception, and `catch_unwind` (note 12) turns it into an error. But a panic that tries to unwind out of an `extern "C"` function makes the runtime **abort the process** on the spot — like `Environment.FailFast`: no `catch`, no `finally`. rav1d (our AV1 decoder for AVIF) is called through such functions, so one flipped bit in an AVIF file closed Kinora (QA finding DEC-02).

| C# | Rust | In our code |
|---|---|---|
| `try { } catch (Exception)` | `std::panic::catch_unwind(…)` | `kinora_decode::decode` (`lib.rs`) |
| `Environment.FailFast` (uncatchable) | panic unwinding into `extern "C" fn` → abort | rav1d's `dav1d_send_data` |
| `AppDomain.CurrentDomain.UnhandledException += …` | `std::panic::set_hook(Box::new(\|info\| …))` | `crates/kinora_app/src/logging.rs` (logs), `crates/kinora_decode/src/guard.rs` |
| `[ThreadStatic]` | `thread_local! { static X: … }` (note 11) | `ON_PANIC` in `guard.rs` |

## The order of events matters
1. Code calls `panic!` / `unwrap()` on `None`.
2. **The panic hook runs first**, on the panicking thread, *before* any unwinding.
3. Only then does unwinding start — and hits the `extern "C"` frame → abort.

So the hook is our only chance. `guard::run` starts the AVIF decode on its own thread and marks it with a thread-local. If a panic raised in rav1d's source reaches the hook on a marked thread, the hook tells the waiting caller "failed" through a channel (note 07) and then calls `std::thread::park()` in a loop: the thread never returns from the hook, so step 3 never happens. The cost is one leaked thread per bad file (capped at 32 per run).

## Two catches
- The hook runs while std holds its panic-hook lock *for reading*; a parked thread keeps it. Other panics still work (readers share), but `set_hook`/`take_hook` would wait for ever — so hooks are installed at start-up only. libtest calls `take_hook` at exit, which is why that test is `tests/guard_abort.rs` with `harness = false` and its own `main`.
- A stack overflow is not a panic at all: no hook, no unwinding, instant abort. The only defence is not to recurse that deep — hence the SVG nesting limit (`SVG_MAX_DEPTH`, DEC-01).
