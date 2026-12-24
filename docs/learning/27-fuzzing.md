# 27 — Fuzzing with cargo-fuzz (≈ SharpFuzz / AFL for .NET)

**In plain words:** a fuzzer is a test that writes its own inputs. libFuzzer (built into
LLVM) calls one function, our *fuzz target*, millions of times with bytes it mutates
from a seed corpus. The compiler instruments every branch, so the fuzzer knows which
inputs reach new code and keeps those (*coverage-guided*). It stops at the first crash
and saves the input. In .NET you'd use SharpFuzz, which instruments IL for AFL or
libFuzzer. `cargo fuzz` is the Rust equivalent, and it needs a nightly compiler for the
sanitizer flags.

| C# / .NET | Kinora |
|---|---|
| `Fuzzer.LibFuzzer.Run(span => Parse(span))` | `fuzz_target!(|data: &[u8]| { … })` in `fuzz/fuzz_targets/*.rs` |
| a `[Theory]` with hand-picked bytes | `fuzz/corpus/<target>/seed-*` (from `fuzz/make-seeds.py`) |
| an unhandled exception = finding | a panic, an abort, a hang (`-timeout`) or a huge allocation (`-rss_limit_mb`) |
| `Debug.Assert` that runs in the test | `assert!` in a target, e.g. "a rebuilt JPEG parses again" |
| AddressSanitizer in C++ interop | on by default: catches out-of-bounds access and **leaks** (`fuzz/lsan.supp`) |

## Things that differ from .NET
- **Panic vs. exception.** `catch_unwind` (≈ `catch (Exception)`) only catches panics
  that *unwind*. A panic inside an `extern "C"` function cannot unwind and **aborts the
  process**, whatever the caller does. That is the rav1d find in `fuzz/README.md`.
  libFuzzer's own panic hook aborts at *any* panic, so `fuzz/src/lib.rs` installs a policy:
  panics in our code abort, panics in dependencies unwind into our `catch_unwind` (the
  product's contract) and are logged once.
- **Out of memory isn't an exception.** When a big allocation fails, Rust aborts instead
  of throwing `OutOfMemoryException`. So "a 300-byte file claims a 3 GB chunk" is a crash
  on Windows (no overcommit). Hence `kinora_decode::webp_metadata_in_bounds`.
- **Private parsers.** Integration code can't call `pub(crate)` functions (≈ `internal`
  without `InternalsVisibleTo`). `kinora_edit::fuzz_api` is a `#[doc(hidden)] pub`
  module that only forwards to them.

## Where to look
- `fuzz/fuzz_targets/decode.rs`: one target for every format the sniffer knows. Options
  such as the screen target and the extension hint come from a hash of the input
  (`kinora_fuzz::pick`), so seeds stay plain image files.
- `fuzz/fuzz_targets/edit_metadata.rs`: a *differential* check. Our own EXIF reader must
  agree with the `image` crate's reader, or a lossless rotation would start from an
  orientation the user never saw.
- Every finding becomes an ordinary unit test (`test_data/corrupt/`), so `cargo test`
  guards it without nightly.
