//! Hardware profile → tier → budgets (brief §4.1 and §7.6).
//!
//! Detection itself (reading RAM, CPU features, the GL renderer string) is I/O and lives in
//! `kinora_platform`. This module holds only the **rules**, so they are unit-tested and
//! identical on every OS.

use serde::{Deserialize, Serialize};

const MIB: u64 = 1024 * 1024;
const GIB: u64 = 1024 * MIB;

/// What we know about the graphics stack.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GpuStatus {
    /// Not probed yet (first start before the window exists).
    #[default]
    Unknown,
    /// A hardware-accelerated renderer is working; the string is the renderer name.
    Hardware(String),
    /// Only a CPU rasteriser is available (llvmpipe, softpipe, WARP, GDI Generic…).
    Software(String),
    /// No GPU context could be created at all.
    Unavailable,
}

impl GpuStatus {
    /// Classifies an OpenGL `GL_RENDERER` string (or a D3D adapter name).
    ///
    /// ```
    /// use kinora_core::hardware::GpuStatus;
    /// assert!(matches!(GpuStatus::from_renderer_name("llvmpipe (LLVM 19.1.1, 256 bits)"), GpuStatus::Software(_)));
    /// assert!(matches!(GpuStatus::from_renderer_name("Mesa Intel(R) UHD Graphics 620"), GpuStatus::Hardware(_)));
    /// ```
    #[must_use]
    pub fn from_renderer_name(name: &str) -> Self {
        let lower = name.to_ascii_lowercase();
        let software = [
            "llvmpipe",
            "softpipe",
            "swrast",
            "software rasterizer",
            "microsoft basic render",
            "warp",
            "gdi generic",
            "lavapipe",
        ];
        if software.iter().any(|s| lower.contains(s)) {
            Self::Software(name.to_owned())
        } else {
            Self::Hardware(name.to_owned())
        }
    }

    /// `true` if a GPU actually accelerates rendering.
    #[must_use]
    pub fn is_hardware(&self) -> bool {
        matches!(self, Self::Hardware(_))
    }
}

/// Raw facts about the machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwareInfo {
    /// Logical CPU count (threads).
    pub logical_cores: usize,
    /// Physical cores, if the OS told us.
    pub physical_cores: Option<usize>,
    /// Installed RAM in bytes.
    pub total_ram: u64,
    /// x86-64 AVX2 support (runtime detection). Only used for classification, never assumed.
    pub avx2: bool,
    /// Graphics status.
    pub gpu: GpuStatus,
}

/// Hardware tier (brief §4.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tier {
    /// Old/cheap PC: 2 cores, ~2 GB RAM, no GPU acceleration.
    Lite,
    /// ~2015+ PC with working integrated graphics.
    Typical,
    /// Modern CPU, dedicated GPU, lots of RAM.
    High,
}

impl HardwareInfo {
    /// Cores we can count on: physical if known, else logical.
    #[must_use]
    pub fn cores(&self) -> usize {
        self.physical_cores.unwrap_or(self.logical_cores).max(1)
    }

    /// Classifies the machine. Unknown GPU status does not force Lite (it is probed once the
    /// window exists and cached for the next start).
    #[must_use]
    pub fn tier(&self) -> Tier {
        let no_gpu = matches!(self.gpu, GpuStatus::Software(_) | GpuStatus::Unavailable);
        if no_gpu || self.total_ram < 3 * GIB || self.cores() <= 2 {
            Tier::Lite
        } else if self.cores() >= 8 && self.total_ram >= 16 * GIB && self.gpu.is_hardware() {
            Tier::High
        } else {
            Tier::Typical
        }
    }
}

/// All the knobs that scale with the hardware. Nothing else in the app hard-codes these.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budgets {
    /// Decode worker threads.
    pub decode_workers: usize,
    /// Items to preload in the direction of travel.
    pub preload_ahead: usize,
    /// Items to preload behind.
    pub preload_behind: usize,
    /// Byte budget for decoded images in RAM.
    pub image_cache_bytes: u64,
    /// Byte budget for thumbnails in RAM.
    pub thumbnail_cache_bytes: u64,
    /// Cross-fades, translucency, shadows.
    pub effects: bool,
    /// Largest full-resolution decode we attempt (RGBA bytes); bigger images stay at a
    /// screen-sized version with a friendly note.
    pub max_full_decode_bytes: u64,
}

impl Budgets {
    /// Budgets for `info`. `lite` forces Lite budgets (software renderer or user setting).
    #[must_use]
    pub fn for_hardware(info: &HardwareInfo, lite: bool) -> Self {
        let cores = info.cores();
        let ram = info.total_ram.max(512 * MIB);
        if lite || info.tier() == Tier::Lite {
            Self {
                decode_workers: if cores <= 2 { 1 } else { (cores - 1).min(4) },
                preload_ahead: 1,
                preload_behind: 0,
                image_cache_bytes: (ram / 10).clamp(64 * MIB, 256 * MIB),
                thumbnail_cache_bytes: 32 * MIB,
                effects: false,
                // Never more than a third of RAM for one image.
                max_full_decode_bytes: (ram / 3).min(1_500_000_000),
            }
        } else {
            Self {
                decode_workers: cores.saturating_sub(1).clamp(1, 8),
                preload_ahead: 2,
                preload_behind: 1,
                // `/ 100` first: `ram * 15` overflows for a bogus RAM report (CORE-12).
                image_cache_bytes: (ram / 100 * 15).min(512 * MIB),
                thumbnail_cache_bytes: 64 * MIB,
                effects: true,
                max_full_decode_bytes: (ram / 3).min(1_500_000_000),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn machine(cores: usize, ram_gib: u64, gpu: GpuStatus) -> HardwareInfo {
        HardwareInfo {
            logical_cores: cores * 2,
            physical_cores: Some(cores),
            total_ram: ram_gib * GIB,
            avx2: true,
            gpu,
        }
    }

    #[test]
    fn classifies_tiers() {
        let hw = || GpuStatus::Hardware("Intel".into());
        assert_eq!(
            machine(2, 2, GpuStatus::Software("llvmpipe".into())).tier(),
            Tier::Lite
        );
        assert_eq!(machine(4, 8, GpuStatus::Unavailable).tier(), Tier::Lite);
        assert_eq!(machine(2, 8, hw()).tier(), Tier::Lite);
        assert_eq!(machine(4, 2, hw()).tier(), Tier::Lite);
        assert_eq!(machine(4, 8, hw()).tier(), Tier::Typical);
        assert_eq!(machine(4, 8, GpuStatus::Unknown).tier(), Tier::Typical);
        assert_eq!(machine(16, 32, hw()).tier(), Tier::High);
        assert_eq!(machine(16, 32, GpuStatus::Unknown).tier(), Tier::Typical);
    }

    #[test]
    fn renderer_names() {
        for soft in [
            "llvmpipe (LLVM 15)",
            "Microsoft Basic Render Driver",
            "GDI Generic",
            "softpipe",
        ] {
            assert!(!GpuStatus::from_renderer_name(soft).is_hardware(), "{soft}");
        }
        for hard in [
            "NVIDIA GeForce RTX 3060/PCIe/SSE2",
            "AMD Radeon Graphics (radeonsi)",
        ] {
            assert!(GpuStatus::from_renderer_name(hard).is_hardware(), "{hard}");
        }
    }

    #[test]
    fn lite_budgets_follow_the_brief() {
        let lite = Budgets::for_hardware(&machine(2, 2, GpuStatus::Unavailable), false);
        assert_eq!(lite.decode_workers, 1);
        assert_eq!((lite.preload_ahead, lite.preload_behind), (1, 0));
        assert_eq!(lite.image_cache_bytes, 2 * GIB / 10);
        assert_eq!(lite.thumbnail_cache_bytes, 32 * MIB);
        assert!(!lite.effects);
        let tiny = Budgets::for_hardware(&machine(2, 0, GpuStatus::Unavailable), false);
        assert_eq!(tiny.image_cache_bytes, 64 * MIB);
        let big = Budgets::for_hardware(&machine(8, 64, GpuStatus::Unavailable), true);
        assert_eq!(big.image_cache_bytes, 256 * MIB);
        assert_eq!(big.decode_workers, 4);
    }

    #[test]
    fn absurd_hardware_reports_do_not_overflow() {
        for (cores, ram) in [
            (0, 0),
            (usize::MAX, u64::MAX),
            (1, u64::MAX),
            (usize::MAX, 0),
        ] {
            let info = HardwareInfo {
                logical_cores: cores,
                physical_cores: None,
                total_ram: ram,
                avx2: false,
                gpu: GpuStatus::Hardware("x".into()),
            };
            for lite in [false, true] {
                let b = Budgets::for_hardware(&info, lite);
                assert!(b.decode_workers >= 1 && b.decode_workers <= 8);
                assert!(b.image_cache_bytes >= 64 * MIB || !lite);
                assert!(b.image_cache_bytes <= 512 * MIB);
            }
        }
    }

    #[test]
    fn typical_budgets() {
        let b = Budgets::for_hardware(&machine(4, 8, GpuStatus::Hardware("x".into())), false);
        assert_eq!(b.decode_workers, 3);
        assert_eq!((b.preload_ahead, b.preload_behind), (2, 1));
        assert_eq!(b.image_cache_bytes, 512 * MIB);
        assert!(b.effects);
        let forced = Budgets::for_hardware(&machine(4, 8, GpuStatus::Hardware("x".into())), true);
        assert!(!forced.effects);
    }
}
