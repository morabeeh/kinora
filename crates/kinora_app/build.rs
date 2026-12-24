//! Build script: compiles the `.slint` UI files into Rust code at build time
//! (similar to how XAML is compiled into generated C# partial classes).
//!
//! Translations (`translations/<lang>/LC_MESSAGES/kinora_app.po`) are bundled into the
//! binary, so no gettext runtime is needed on any OS. Slint refuses an empty folder, so
//! bundling switches on with the first `.po` file (v1 ships English only).

use std::path::Path;

fn has_translations(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|langs| {
        langs.filter_map(Result::ok).any(|lang| {
            lang.path()
                .join("LC_MESSAGES")
                .join("kinora_app.po")
                .is_file()
        })
    })
}

fn main() -> Result<(), slint_build::CompileError> {
    println!("cargo:rerun-if-changed=translations");
    // Windows (MSVC): load libmpv only when the first video plays (delay-load), so
    // Kinora starts and shows photos even where libmpv or its imports (`vulkan-1.dll`)
    // can't load; kinora_video probes the DLL first and reports a normal error.
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os == "windows" && target_env == "msvc" {
        println!("cargo:rustc-link-arg=/DELAYLOAD:libmpv-2.dll");
        println!("cargo:rustc-link-arg=delayimp.lib");
    }
    let mut config = slint_build::CompilerConfiguration::new();
    if has_translations(Path::new("translations")) {
        config = config.with_bundled_translations("translations");
    }
    slint_build::compile_with_config("ui/app_window.slint", config)
}
