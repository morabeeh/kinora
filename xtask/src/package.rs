//! Packaging tasks (Phase 7): app icons, the Debian package, the macOS app bundle.
//! The Windows installer is an NSIS script (`packaging/windows/kinora.nsi`) built with
//! `makensis` in CI; `Flatpak` and `AppImage` have their own files under `packaging/`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const APP_ID: &str = "io.github.morabeeh.Kinora";
const HICOLOR_SIZES: &[u32] = &[16, 24, 32, 48, 64, 128, 256, 512];

fn root() -> PathBuf {
    super::workspace_root()
}

fn io(context: &str) -> impl Fn(std::io::Error) -> String + '_ {
    move |err| format!("{context}: {err}")
}

/// Renders the SVG icon at `size` × `size` pixels.
fn render(svg: &[u8], size: u32) -> Result<image::RgbaImage, String> {
    let resolvers = resvg::usvg::Resolvers::default();
    let tree = resvg::usvg::Tree::from_data(svg, &resvg::usvg::Options::default(), &resolvers)
        .map_err(|e| format!("icon SVG: {e}"))?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size).ok_or("icon size")?;
    let scale = f32::from(u16::try_from(size).map_err(|e| e.to_string())?) / tree.size().width();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    // tiny-skia stores premultiplied alpha; PNG wants straight alpha.
    let mut data = pixmap.take();
    for px in data.as_chunks_mut::<4>().0 {
        let [red, green, blue, alpha] = *px;
        if alpha > 0 && alpha < 255 {
            let a16 = u16::from(alpha);
            let straight =
                |c: u8| u8::try_from((u16::from(c) * 255 + a16 / 2) / a16).unwrap_or(255);
            *px = [straight(red), straight(green), straight(blue), alpha];
        }
    }
    image::RgbaImage::from_raw(size, size, data).ok_or_else(|| "icon buffer".to_owned())
}

fn png_bytes(img: &image::RgbaImage) -> Result<Vec<u8>, String> {
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// `cargo xtask icons`: PNGs for every hicolor size, `kinora.ico` (Windows), `kinora.icns`
/// (macOS) and the window icon, all from `packaging/icons/kinora.svg`.
pub fn icons() -> Result<(), String> {
    let root = root();
    let svg = fs::read(root.join("packaging/icons/kinora.svg")).map_err(io("kinora.svg"))?;
    for &size in HICOLOR_SIZES {
        let dir = root.join(format!("packaging/icons/hicolor/{size}x{size}/apps"));
        fs::create_dir_all(&dir).map_err(io("icon folder"))?;
        let png = png_bytes(&render(&svg, size)?)?;
        fs::write(dir.join(format!("{APP_ID}.png")), png).map_err(io("icon png"))?;
    }
    let scalable = root.join("packaging/icons/hicolor/scalable/apps");
    fs::create_dir_all(&scalable).map_err(io("scalable folder"))?;
    fs::write(scalable.join(format!("{APP_ID}.svg")), &svg).map_err(io("scalable svg"))?;

    // Windows .ico with 16…256 px frames (PNG-compressed entries).
    let frames: Vec<image::codecs::ico::IcoFrame<'static>> = [16, 24, 32, 48, 64, 256]
        .iter()
        .map(|&s| {
            let img = render(&svg, s)?;
            image::codecs::ico::IcoFrame::as_png(
                img.as_raw(),
                s,
                s,
                image::ExtendedColorType::Rgba8,
            )
            .map_err(|e| e.to_string())
        })
        .collect::<Result<_, _>>()?;
    let mut ico = Vec::new();
    image::codecs::ico::IcoEncoder::new(&mut ico)
        .encode_images(&frames)
        .map_err(|e| e.to_string())?;
    fs::write(root.join("packaging/windows/kinora.ico"), ico).map_err(io("kinora.ico"))?;

    // macOS .icns: a header and PNG entries (ic07 128, ic08 256, ic09 512, ic10 1024).
    let mut body = Vec::new();
    for (kind, size) in [
        (b"ic07", 128),
        (b"ic08", 256),
        (b"ic09", 512),
        (b"ic10", 1024),
    ] {
        let png = png_bytes(&render(&svg, size)?)?;
        body.extend_from_slice(kind);
        body.extend_from_slice(
            &u32::try_from(png.len() + 8)
                .map_err(|e| e.to_string())?
                .to_be_bytes(),
        );
        body.extend_from_slice(&png);
    }
    let mut icns = b"icns".to_vec();
    icns.extend_from_slice(
        &u32::try_from(body.len() + 8)
            .map_err(|e| e.to_string())?
            .to_be_bytes(),
    );
    icns.extend_from_slice(&body);
    fs::write(root.join("packaging/macos/kinora.icns"), icns).map_err(io("kinora.icns"))?;

    // The window/taskbar icon compiled into the binary.
    let window = png_bytes(&render(&svg, 128)?)?;
    fs::write(root.join("crates/kinora_app/ui/app-icon.png"), window)
        .map_err(io("app-icon.png"))?;
    println!("icons written under packaging/ and crates/kinora_app/ui/app-icon.png");
    Ok(())
}

fn copy(from: &Path, to: &Path) -> Result<(), String> {
    if let Some(dir) = to.parent() {
        fs::create_dir_all(dir).map_err(io("folder"))?;
    }
    fs::copy(from, to).map_err(|e| format!("copy {} → {}: {e}", from.display(), to.display()))?;
    Ok(())
}

/// The third-party licence notices must ship with every package (`cargo xtask licenses`
/// writes them; CI does it before packaging). `KINORA_ALLOW_NO_NOTICES=1` builds a local
/// test package without them.
fn copy_notices(root: &Path, to: &Path) -> Result<(), String> {
    let notices = root.join("THIRD_PARTY_NOTICES.md");
    if notices.is_file() {
        return copy(&notices, to);
    }
    if std::env::var_os("KINORA_ALLOW_NO_NOTICES").is_some() {
        println!("warning: THIRD_PARTY_NOTICES.md missing — test package only, don't publish it");
        return Ok(());
    }
    Err("THIRD_PARTY_NOTICES.md is missing: run `cargo xtask licenses` (needs cargo-about)".into())
}

fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// `cargo xtask deb`: `target/packages/kinora_<version>_amd64.deb` from the release binary.
pub fn deb() -> Result<(), String> {
    let root = root();
    let bin = root.join("target/release/kinora");
    if !bin.is_file() {
        return Err("build first: cargo build --release -p kinora_app".into());
    }
    let stage = root.join("target/deb/kinora");
    let _ = fs::remove_dir_all(&stage);
    copy(&bin, &stage.join("usr/bin/kinora"))?;
    copy(
        &root.join(format!("packaging/linux/{APP_ID}.desktop")),
        &stage.join(format!("usr/share/applications/{APP_ID}.desktop")),
    )?;
    copy(
        &root.join(format!("packaging/linux/{APP_ID}.metainfo.xml")),
        &stage.join(format!("usr/share/metainfo/{APP_ID}.metainfo.xml")),
    )?;
    for &size in HICOLOR_SIZES {
        let rel = format!("{size}x{size}/apps/{APP_ID}.png");
        copy(
            &root.join(format!("packaging/icons/hicolor/{rel}")),
            &stage.join(format!("usr/share/icons/hicolor/{rel}")),
        )?;
    }
    let svg = format!("scalable/apps/{APP_ID}.svg");
    copy(
        &root.join(format!("packaging/icons/hicolor/{svg}")),
        &stage.join(format!("usr/share/icons/hicolor/{svg}")),
    )?;
    let doc = stage.join("usr/share/doc/kinora");
    copy(
        &root.join("packaging/linux/copyright"),
        &doc.join("copyright"),
    )?;
    copy_notices(&root, &doc.join("THIRD_PARTY_NOTICES.md"))?;
    let installed_kb: u64 = walk_size(&stage) / 1024;
    let control = fs::read_to_string(root.join("packaging/linux/control"))
        .map_err(io("control"))?
        .replace("@VERSION@", version())
        .replace("@SIZE_KB@", &installed_kb.to_string())
        .replace("@GLIBC@", &glibc_needed(&bin));
    let debian = stage.join("DEBIAN");
    fs::create_dir_all(&debian).map_err(io("DEBIAN"))?;
    fs::write(debian.join("control"), control).map_err(io("control"))?;
    // No maintainer scripts: dpkg triggers of desktop-file-utils, hicolor-icon-theme and
    // shared-mime-info refresh the menus, the icon cache and the MIME database.
    set_mode(&stage.join("usr/bin/kinora"), 0o755)?;
    let out_dir = root.join("target/packages");
    fs::create_dir_all(&out_dir).map_err(io("packages folder"))?;
    let out = out_dir.join(format!("kinora_{}_amd64.deb", version()));
    let status = Command::new("dpkg-deb")
        .args(["--build", "--root-owner-group", "-Zxz"])
        .arg(&stage)
        .arg(&out)
        .status()
        .map_err(io("dpkg-deb (Debian/Ubuntu only)"))?;
    if !status.success() {
        return Err(format!("dpkg-deb failed ({status})"));
    }
    println!("{}", out.display());
    Ok(())
}

/// The newest `GLIBC_x.y` symbol version the binary needs (`objdump -T`), so the package
/// refuses to install on a system whose C library is too old. Ubuntu 24.04 builds need 2.39.
fn glibc_needed(bin: &Path) -> String {
    let output = Command::new("objdump").arg("-T").arg(bin).output();
    let text = output
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    let newest = text
        .split("GLIBC_")
        .skip(1)
        .filter_map(|rest| {
            let version: String = rest
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            let mut parts = version.split('.').map(str::parse::<u32>);
            match (parts.next(), parts.next()) {
                (Some(Ok(major)), Some(Ok(minor))) => Some((major, minor)),
                _ => None,
            }
        })
        .max();
    newest.map_or_else(
        || "2.35".to_owned(),
        |(major, minor)| format!("{major}.{minor}"),
    )
}

fn walk_size(dir: &Path) -> u64 {
    fs::read_dir(dir).map_or(0, |entries| {
        entries
            .filter_map(Result::ok)
            .map(|e| {
                let p = e.path();
                if p.is_dir() {
                    walk_size(&p)
                } else {
                    p.metadata().map_or(0, |m| m.len())
                }
            })
            .sum()
    })
}

/// Sets Unix permission bits (no-op elsewhere: Windows has no execute bit to set).
#[cfg_attr(
    not(unix),
    allow(
        clippy::unnecessary_wraps,
        reason = "same signature on every OS; only Unix can fail here"
    )
)]
fn set_mode(path: &Path, mode: u32) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).map_err(io("chmod"))
    }
    #[cfg(not(unix))]
    {
        let _ = (path, mode);
        Ok(())
    }
}

/// `cargo xtask macos-app`: `target/packages/Kinora.app` (unsigned) from the release binary.
/// libmpv and libheif come from Homebrew on the user's Mac for now (v1.1 bundles them).
pub fn macos_app() -> Result<(), String> {
    let root = root();
    let bin = root.join("target/release/kinora");
    if !bin.is_file() {
        return Err("build first: cargo build --release -p kinora_app".into());
    }
    let app = root.join("target/packages/Kinora.app/Contents");
    let _ = fs::remove_dir_all(root.join("target/packages/Kinora.app"));
    copy(&bin, &app.join("MacOS/kinora"))?;
    set_mode(&app.join("MacOS/kinora"), 0o755)?;
    copy(
        &root.join("packaging/macos/kinora.icns"),
        &app.join("Resources/kinora.icns"),
    )?;
    let plist = fs::read_to_string(root.join("packaging/macos/Info.plist"))
        .map_err(io("Info.plist"))?
        .replace("@VERSION@", version());
    fs::write(app.join("Info.plist"), plist).map_err(io("Info.plist"))?;
    copy_notices(&root, &app.join("Resources/THIRD_PARTY_NOTICES.md"))?;
    copy(&root.join("LICENSE"), &app.join("Resources/LICENSE"))?;
    println!(
        "{}",
        app.parent()
            .map_or(app.clone(), Path::to_path_buf)
            .display()
    );
    Ok(())
}
