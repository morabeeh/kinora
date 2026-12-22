//! Links libmpv **dynamically** (LGPL: never statically, brief §9).
//! Linux/macOS: the system library (`libmpv-dev` / Homebrew `mpv`).
//! Windows: `mpv.lib` (import library for `libmpv-2.dll`) from `KINORA_MPV_DIR`,
//! default `%USERPROFILE%\dev\kinora-tools\mpv` (docs/setup-windows.md).

fn main() {
    println!("cargo:rerun-if-env-changed=KINORA_MPV_DIR");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "windows" {
        let dir = std::env::var("KINORA_MPV_DIR").ok().or_else(|| {
            std::env::var("USERPROFILE")
                .ok()
                .map(|home| format!("{home}\\dev\\kinora-tools\\mpv"))
        });
        if let Some(dir) = dir {
            println!("cargo:rustc-link-search=native={dir}");
        }
    } else if target_os == "macos" {
        for dir in ["/opt/homebrew/lib", "/usr/local/lib"] {
            if std::path::Path::new(dir).is_dir() {
                println!("cargo:rustc-link-search=native={dir}");
            }
        }
    }
    println!("cargo:rustc-link-lib=dylib=mpv");
}
