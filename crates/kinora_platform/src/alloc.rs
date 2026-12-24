//! Memory allocator tuning (Phase 8 soak test, `docs/perf.md`).
//!
//! glibc's `malloc` serves blocks above its *mmap threshold* with their own `mmap`, which
//! goes back to the OS on `free`. The threshold starts at 128 KiB but grows (up to 32 MiB)
//! every time such a block is freed. A viewer frees decoded images of 4–48 MB all the
//! time, so after the first few images they were carved out of the arenas instead, and
//! the freed holes stayed resident: walking 1,000 photos on simulated Lite ended at
//! 1.17 GB RSS with only 290 MB in use (`malloc_stats`). A fixed threshold keeps every
//! large pixel buffer in its own mapping: 447 MB for the same walk.
//! (C#: comparable to the Large Object Heap, which .NET also keeps separate.)
//! Windows and macOS allocators release large blocks on their own; nothing to do there.

/// Pixel buffers at or above this size get their own mapping.
pub const MMAP_THRESHOLD: usize = 1024 * 1024;

/// Applies [`MMAP_THRESHOLD`] once at start-up. Does nothing if the user set
/// `MALLOC_MMAP_THRESHOLD_` (glibc's own variable) or the C library is not glibc.
/// Returns `true` when the setting was applied.
#[must_use]
pub fn tune_allocator() -> bool {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        if std::env::var_os("MALLOC_MMAP_THRESHOLD_").is_some() {
            return false;
        }
        let Ok(value) = libc::c_int::try_from(MMAP_THRESHOLD) else {
            return false;
        };
        #[allow(
            unsafe_code,
            reason = "glibc mallopt through libc; the block has a SAFETY comment"
        )]
        // SAFETY: `mallopt` only changes a malloc parameter; it is thread-safe in glibc
        // and takes plain integers. A rejected value returns 0 and changes nothing.
        let applied = unsafe { libc::mallopt(libc::M_MMAP_THRESHOLD, value) };
        applied == 1
    }
    #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    fn applies_on_glibc() {
        if std::env::var_os("MALLOC_MMAP_THRESHOLD_").is_none() {
            assert!(tune_allocator());
        }
        // Allocations still work on both sides of the threshold.
        let big = vec![7_u8; MMAP_THRESHOLD * 4];
        let small = vec![1_u8; 1000];
        assert_eq!(
            big.iter().map(|&b| usize::from(b)).sum::<usize>(),
            7 * MMAP_THRESHOLD * 4
        );
        assert_eq!(small.len(), 1000);
    }
}
