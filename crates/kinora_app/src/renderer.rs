//! UI renderer selection with automatic fallback (ADR 0004, brief §7.6).
//!
//! Chain: hardware renderer (Skia on Windows/macOS, FemtoVG/OpenGL on Linux — provisional
//! until the Mint PC measurements) → Slint's CPU software renderer. The choice can be
//! forced with Settings → `renderer`, `--renderer=software|hardware`, or `SLINT_BACKEND`.

use kinora_core::hardware::GpuStatus;
use kinora_core::settings::{RendererChoice, Settings};

/// The hardware renderer for this OS.
pub const HARDWARE: &str = if cfg!(target_os = "linux") {
    "femtovg"
} else {
    "skia"
};
/// Slint's CPU renderer.
pub const SOFTWARE: &str = "software";

/// What was selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selected {
    /// Renderer name passed to Slint (`None` = left to `SLINT_BACKEND`).
    pub name: Option<&'static str>,
    /// `true` when the CPU renderer is in use.
    pub software: bool,
}

/// Decides which renderer to try first.
#[must_use]
pub fn choose(settings: &Settings, forced: Option<RendererChoice>) -> RendererChoice {
    let choice = forced.unwrap_or(settings.renderer);
    if choice != RendererChoice::Auto {
        return choice;
    }
    let gpu_known_bad = settings.last_gpu_version == env!("CARGO_PKG_VERSION")
        && matches!(
            settings.last_gpu,
            GpuStatus::Software(_) | GpuStatus::Unavailable
        );
    let env_software =
        std::env::var("LIBGL_ALWAYS_SOFTWARE").is_ok_and(|v| v == "1" || v == "true");
    if gpu_known_bad || env_software {
        RendererChoice::Software
    } else {
        RendererChoice::Hardware
    }
}

/// Selects the Slint backend + renderer. Falls back to software if the hardware renderer
/// can't be selected.
pub fn select(choice: RendererChoice) -> Selected {
    if let Ok(env) = std::env::var("SLINT_BACKEND") {
        tracing::info!(%env, "renderer chosen by SLINT_BACKEND");
        return Selected {
            name: None,
            software: env.contains("software"),
        };
    }
    let first = if choice == RendererChoice::Software {
        SOFTWARE
    } else {
        HARDWARE
    };
    for name in [first, SOFTWARE] {
        match slint::BackendSelector::new()
            .backend_name("winit".into())
            .renderer_name(name.into())
            .select()
        {
            Ok(()) => {
                tracing::info!(renderer = name, "UI renderer selected");
                return Selected {
                    name: Some(name),
                    software: name == SOFTWARE,
                };
            }
            Err(err) => {
                tracing::warn!(renderer = name, %err, "renderer unavailable, trying the next one");
            }
        }
    }
    Selected {
        name: None,
        software: false,
    }
}
