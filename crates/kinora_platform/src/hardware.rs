//! Cheap hardware detection (< 20 ms): core counts, RAM and CPU features.
//! The GPU part is filled in later by [`crate::gl`] once a window exists.

use kinora_core::hardware::{GpuStatus, HardwareInfo};

/// Detects CPU and RAM. `gpu` is passed in (cached from the previous run, or `Unknown`).
#[must_use]
pub fn detect(gpu: GpuStatus) -> HardwareInfo {
    let logical_cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let physical_cores = sysinfo::System::physical_core_count()
        .ok()
        .filter(|n| *n > 0);
    let total_ram = sysinfo::System::new().map_or(0, |mut system| {
        system.refresh_memory();
        system.total_memory()
    });
    HardwareInfo {
        logical_cores,
        physical_cores,
        total_ram,
        avx2: has_avx2(),
        gpu,
    }
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
fn has_avx2() -> bool {
    std::arch::is_x86_feature_detected!("avx2")
}

#[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
fn has_avx2() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_something_plausible() {
        let start = std::time::Instant::now();
        let info = detect(GpuStatus::Unknown);
        assert!(info.logical_cores >= 1);
        assert!(info.total_ram > 64 * 1024 * 1024, "{}", info.total_ram);
        assert!(start.elapsed().as_millis() < 500, "detection must be cheap");
    }
}
