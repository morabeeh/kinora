//! Packaging tasks (Phase 7/8): app icons, the Debian package, the `AppImage`, the macOS app
//! bundle. The Windows installer is an NSIS script (`packaging/windows/kinora.nsi`) built
//! with `makensis` in CI; the Flatpak manifest lives in `packaging/flatpak/`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const APP_ID: &str = "io.github.morabeeh.Kinora";
/// Debian's library folder name for the `AppImage`'s architecture (`/usr/lib/<this>/`).
const MULTIARCH: &str = "x86_64-linux-gnu";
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

/// The release binary, or an error that says how to build it.
fn release_binary(root: &Path) -> Result<PathBuf, String> {
    let bin = root.join("target/release/kinora");
    if bin.is_file() {
        Ok(bin)
    } else {
        Err("build first: cargo build --release -p kinora_app".into())
    }
}

/// What every Linux package installs under `usr/`: the binary, the menu entry, the
/// `AppStream` data, the icons, and `share/doc/kinora/` (copyright, third-party notices).
fn stage_linux(root: &Path, bin: &Path, usr: &Path) -> Result<(), String> {
    copy(bin, &usr.join("bin/kinora"))?;
    set_mode(&usr.join("bin/kinora"), 0o755)?;
    copy(
        &root.join(format!("packaging/linux/{APP_ID}.desktop")),
        &usr.join(format!("share/applications/{APP_ID}.desktop")),
    )?;
    copy(
        &root.join(format!("packaging/linux/{APP_ID}.metainfo.xml")),
        &usr.join(format!("share/metainfo/{APP_ID}.metainfo.xml")),
    )?;
    for &size in HICOLOR_SIZES {
        let rel = format!("{size}x{size}/apps/{APP_ID}.png");
        copy(
            &root.join(format!("packaging/icons/hicolor/{rel}")),
            &usr.join(format!("share/icons/hicolor/{rel}")),
        )?;
    }
    let svg = format!("scalable/apps/{APP_ID}.svg");
    copy(
        &root.join(format!("packaging/icons/hicolor/{svg}")),
        &usr.join(format!("share/icons/hicolor/{svg}")),
    )?;
    let doc = usr.join("share/doc/kinora");
    copy(
        &root.join("packaging/linux/copyright"),
        &doc.join("copyright"),
    )?;
    copy_notices(root, &doc.join("THIRD_PARTY_NOTICES.md"))
}

/// `cargo xtask deb`: `target/packages/kinora_<version>_amd64.deb` from the release binary.
pub fn deb() -> Result<(), String> {
    let root = root();
    let bin = release_binary(&root)?;
    let stage = root.join("target/deb/kinora");
    let _ = fs::remove_dir_all(&stage);
    stage_linux(&root, &bin, &stage.join("usr"))?;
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

/// `cargo xtask appimage`: `target/packages/Kinora-<version>-x86_64.AppImage` from the same
/// release binary as the `.deb`. linuxdeploy copies libmpv, libheif, libde265 and their
/// libraries into the bundle as separate `.so` files (dynamic linking, as everywhere) and
/// sets their `RUNPATH`; the system's C library, graphics drivers, X11/Wayland and
/// fontconfig stay outside (its exclude list). Needs Debian/Ubuntu (`dpkg-query` finds the
/// licence of every bundled library) and linuxdeploy with its `AppImage` plugin:
/// `bash packaging/appimage/fetch-tools.sh` downloads the pinned versions, or set
/// `LINUXDEPLOY=/path/to/linuxdeploy`.
pub fn appimage() -> Result<(), String> {
    let root = root();
    let bin = release_binary(&root)?;
    let linuxdeploy = std::env::var_os("LINUXDEPLOY").map_or_else(
        || root.join("target/tools/linuxdeploy-x86_64.AppImage"),
        PathBuf::from,
    );
    if !linuxdeploy.is_file() {
        return Err(format!(
            "linuxdeploy not found at {}: run `bash packaging/appimage/fetch-tools.sh` or set LINUXDEPLOY",
            linuxdeploy.display()
        ));
    }
    let appdir = root.join("target/appimage/AppDir");
    let _ = fs::remove_dir_all(&appdir);
    let usr = appdir.join("usr");
    stage_linux(&root, &bin, &usr)?;
    let doc = usr.join("share/doc/kinora");
    copy(&root.join("LICENSE"), &doc.join("LICENSE"))?;
    // The bundled C libraries are LGPL/GPL: their licence texts travel with them.
    for licence in ["LGPL-2.1", "LGPL-3", "GPL-2", "GPL-3"] {
        copy(
            &Path::new("/usr/share/common-licenses").join(licence),
            &doc.join("licenses").join(licence),
        )?;
    }
    // Sourced by linuxdeploy's AppRun: points libheif at the bundled plugin and saves the
    // original environment for the programs Kinora starts.
    copy(
        &root.join("packaging/appimage/apprun-hooks/kinora-env.sh"),
        &appdir.join("apprun-hooks/kinora-env.sh"),
    )?;
    // libheif finds its HEVC decoder (libde265) as a plugin loaded at run time, which
    // linuxdeploy can't see in the binary's dependencies.
    let plugins = usr.join("lib/libheif/plugins");
    copy(
        &heif_plugin_dir()?.join("libheif-libde265.so"),
        &plugins.join("libheif-libde265.so"),
    )?;

    let version = version();
    let out_dir = root.join("target/packages");
    fs::create_dir_all(&out_dir).map_err(io("packages folder"))?;
    let out = out_dir.join(format!("Kinora-{version}-x86_64.AppImage"));
    let _ = fs::remove_file(&out);
    let deploy = |output: bool| -> Result<(), String> {
        let mut cmd = Command::new(&linuxdeploy);
        cmd.arg("--appdir")
            .arg(&appdir)
            .arg("--executable")
            .arg(usr.join("bin/kinora"))
            .arg("--desktop-file")
            .arg(usr.join(format!("share/applications/{APP_ID}.desktop")))
            .arg("--icon-file")
            .arg(usr.join(format!("share/icons/hicolor/256x256/apps/{APP_ID}.png")))
            .arg("--deploy-deps-only")
            .arg(&plugins);
        if output {
            cmd.args(["--output", "appimage"]);
        }
        // The tools are AppImages themselves: run them without FUSE (CI, containers).
        let tools = linuxdeploy
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut paths = vec![tools];
        paths.extend(std::env::split_paths(&path));
        cmd.env("APPIMAGE_EXTRACT_AND_RUN", "1")
            .env(
                "PATH",
                std::env::join_paths(paths).map_err(|e| e.to_string())?,
            )
            .env("ARCH", "x86_64")
            .env("LINUXDEPLOY_OUTPUT_VERSION", version)
            .env("LDAI_OUTPUT", &out);
        let status = cmd.status().map_err(io("linuxdeploy"))?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("linuxdeploy failed ({status})"))
        }
    };
    deploy(false)?;
    bundled_licences(&appdir)?;
    deploy(true)?;
    if !out.is_file() {
        return Err(format!("linuxdeploy did not write {}", out.display()));
    }
    println!("{}", out.display());
    Ok(())
}

/// Where the system's libheif looks for its decoder plugins (`<libdir>/libheif/plugins`).
fn heif_plugin_dir() -> Result<PathBuf, String> {
    let output = Command::new("pkg-config")
        .args(["--variable=libdir", "libheif"])
        .output()
        .map_err(io("pkg-config"))?;
    let libdir = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if !output.status.success() || libdir.is_empty() {
        return Err("pkg-config does not know libheif (install libheif-dev)".into());
    }
    let dir = Path::new(&libdir).join("libheif/plugins");
    if dir.join("libheif-libde265.so").is_file() {
        Ok(dir)
    } else {
        Err(format!(
            "no libheif-libde265.so in {} (install libheif-plugin-libde265)",
            dir.display()
        ))
    }
}

/// Copies the Debian `copyright` file of the package behind every library linuxdeploy
/// bundled to `usr/share/doc/<package>/copyright`, and lists library → package → version in
/// `usr/share/doc/kinora/BUNDLED_LIBRARIES.txt` (what a source request needs).
fn bundled_licences(appdir: &Path) -> Result<(), String> {
    let mut libs: Vec<PathBuf> = Vec::new();
    collect_libs(&appdir.join("usr/lib"), &mut libs);
    libs.sort();
    let mut listing = String::from(
        "Libraries bundled in this AppImage (dynamically linked), with the Ubuntu package\n\
         they come from. Their licences are in usr/share/doc/<package>/copyright and\n\
         usr/share/doc/kinora/licenses/; sources: `apt-get source <package>=<version>`.\n\n",
    );
    for lib in &libs {
        let Some(name) = lib.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        // Only the system's library folders: other packages (browsers…) ship private
        // copies of the same libraries elsewhere. linuxdeploy flattens subfolders such as
        // `x86_64-linux-gnu/pulseaudio/` into `usr/lib/`, hence the second pattern.
        let owner = Command::new("dpkg-query")
            .args([
                "--search",
                &format!("*/{MULTIARCH}/{name}"),
                &format!("*/{MULTIARCH}/*/{name}"),
            ])
            .output()
            .map_err(io("dpkg-query (Debian/Ubuntu only)"))?;
        let text = String::from_utf8_lossy(&owner.stdout);
        let Some(package) = text
            .lines()
            .next()
            .and_then(|line| line.split(':').next())
            .map(str::trim)
            .filter(|p| !p.is_empty())
        else {
            return Err(format!("no Debian package owns {name}: licence unknown"));
        };
        let version = Command::new("dpkg-query")
            .args(["--show", "--showformat=${Version}", package])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();
        // Multi-arch packages are queried as `name:amd64`; their doc folder has no suffix.
        let base = package.split(':').next().unwrap_or(package);
        let to = appdir.join(format!("usr/share/doc/{base}/copyright"));
        if !to.is_file() {
            copy(
                &Path::new("/usr/share/doc").join(base).join("copyright"),
                &to,
            )?;
        }
        for field in [name, "\t", base, "\t", version.as_str(), "\n"] {
            listing.push_str(field);
        }
    }
    fs::write(
        appdir.join("usr/share/doc/kinora/BUNDLED_LIBRARIES.txt"),
        listing,
    )
    .map_err(io("BUNDLED_LIBRARIES.txt"))
}

fn collect_libs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            collect_libs(&path, out);
        } else if path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.contains(".so"))
        {
            out.push(path);
        }
    }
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
