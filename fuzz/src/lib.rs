//! Shared set-up for the fuzz targets.
//!
//! **Panic policy.** libFuzzer treats every panic as a crash (its hook aborts before the
//! panic can unwind). Kinora's contract is weaker on purpose: `kinora_decode::decode` wraps
//! each third-party decoder in `catch_unwind`, so a panic *inside a dependency* becomes a
//! `DecodeError::Panicked`, not a crash. [`init`] therefore installs a hook that
//!
//! - always aborts (= libFuzzer crash) for a panic located in our own crates (`kinora_*`)
//!   or in a fuzz target's own assertions,
//! - lets a panic located in a dependency unwind (it is caught by our `catch_unwind`; if
//!   nothing catches it, libFuzzer still reports it as a crash) and prints its location
//!   once, so it can be reported upstream,
//! - aborts for every panic when `KINORA_FUZZ_STRICT=1` is set (to hunt upstream bugs).

use std::collections::HashSet;
use std::panic::{self, PanicHookInfo};
use std::sync::{Mutex, OnceLock};

/// Image buffer limit used by the decode targets: 64 MB of RGBA (16 megapixels). The real
/// app uses 1.5 GB, but a fuzz input must never get close to libFuzzer's 2 GB RSS limit.
pub const MAX_BYTES: u64 = 64 * 1024 * 1024;

fn is_ours(info: &PanicHookInfo<'_>) -> bool {
    info.location().is_some_and(|l| {
        let file = l.file();
        // Our crates, and the fuzz targets' own invariant checks.
        (file.contains("kinora_") || file.starts_with("fuzz_targets/") || file.contains("/fuzz/"))
            && !file.contains(".cargo")
            && !file.contains("/rustc/")
    })
}

/// Installs the panic policy described in the module docs. Call it from `init:`.
pub fn init() {
    static SEEN: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    let strict = std::env::var_os("KINORA_FUZZ_STRICT").is_some_and(|v| v == "1");
    let libfuzzer_hook = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        if strict || is_ours(info) {
            libfuzzer_hook(info);
            return;
        }
        let at = info
            .location()
            .map_or_else(|| "?".to_owned(), ToString::to_string);
        let seen = SEEN.get_or_init(|| Mutex::new(HashSet::new()));
        if seen.lock().is_ok_and(|mut s| s.insert(at.clone())) {
            eprintln!("kinora-fuzz: tolerated dependency panic at {at}: {info}");
        }
    }));
}

/// A deterministic choice derived from the input, so seed files stay plain image files
/// (no option header that the mutator would have to learn first).
#[must_use]
pub fn pick(data: &[u8], salt: u64) -> u64 {
    // FNV-1a over the length and the last 8 bytes: cheap and stable under mutation.
    let mut hash = 0xcbf2_9ce4_8422_2325_u64 ^ salt;
    let tail = &data[data.len().saturating_sub(8)..];
    for &b in (data.len() as u64).to_le_bytes().iter().chain(tail) {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// `KINORA_FUZZ_SKIP_AVIF=1`: skip AVIF inputs in the decode target (known rav1d abort,
/// see README.md "Findings"; remove once rav1d is fixed).
#[must_use]
pub fn skip_avif() -> bool {
    static SKIP: OnceLock<bool> = OnceLock::new();
    *SKIP.get_or_init(|| std::env::var_os("KINORA_FUZZ_SKIP_AVIF").is_some_and(|v| v == "1"))
}
