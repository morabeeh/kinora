//! Linux (freedesktop) side of "Open with": finds the `.desktop` files and `mimeapps.list`
//! files in the XDG directories, launches an entry, and asks the desktop portal for the
//! system's own app chooser ("Choose another app…").

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::desktop_entry::{self, Associations, DesktopEntry, MimeApps};
use super::{App, AppList, OpenWithError};

/// The XDG directories that matter here, read once from the environment.
#[derive(Debug, Clone)]
pub struct XdgDirs {
    /// `$XDG_DATA_HOME` then `$XDG_DATA_DIRS` (highest precedence first).
    pub data: Vec<PathBuf>,
    /// `$XDG_CONFIG_HOME` then `$XDG_CONFIG_DIRS`.
    pub config: Vec<PathBuf>,
    /// `$XDG_CURRENT_DESKTOP`, split at `:`.
    pub desktops: Vec<String>,
    /// Locale candidates for `Name[…]`.
    pub languages: Vec<String>,
}

fn env_paths(var: &str, default: &[&str]) -> Vec<PathBuf> {
    let value = std::env::var(var).unwrap_or_default();
    let list: Vec<PathBuf> = value
        .split(':')
        .filter(|s| s.starts_with('/'))
        .map(PathBuf::from)
        .collect();
    if list.is_empty() {
        default.iter().map(PathBuf::from).collect()
    } else {
        list
    }
}

impl XdgDirs {
    /// Reads the environment (spec defaults when a variable is unset).
    #[must_use]
    pub fn from_env() -> Self {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        let home_dir = |var: &str, rel: &str| {
            std::env::var_os(var)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.join(rel))
        };
        let mut data = vec![home_dir("XDG_DATA_HOME", ".local/share")];
        data.extend(env_paths(
            "XDG_DATA_DIRS",
            &["/usr/local/share", "/usr/share"],
        ));
        let mut config = vec![home_dir("XDG_CONFIG_HOME", ".config")];
        config.extend(env_paths("XDG_CONFIG_DIRS", &["/etc/xdg"]));
        let desktops = std::env::var("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .split(':')
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|v| std::env::var(v).ok())
            .find(|v| !v.is_empty())
            .unwrap_or_default();
        Self {
            data,
            config,
            desktops,
            languages: desktop_entry::language_candidates(&locale),
        }
    }

    /// All application entries, the first of each desktop file ID winning.
    #[must_use]
    pub fn entries(&self) -> Vec<DesktopEntry> {
        let mut seen = HashSet::new();
        let mut entries = Vec::new();
        for dir in &self.data {
            let apps = dir.join("applications");
            let mut files = Vec::new();
            collect_desktop_files(&apps, &apps, 0, &mut files);
            for (id, file) in files {
                if !seen.insert(id.clone()) {
                    continue;
                }
                let Ok(text) = std::fs::read_to_string(&file) else {
                    continue;
                };
                if let Some(entry) = desktop_entry::parse(&id, &text, &file, &self.languages) {
                    entries.push(entry);
                }
            }
        }
        entries
    }

    /// The `mimeapps.list` files in lookup order (MIME apps spec §2), parsed.
    #[must_use]
    pub fn mimeapps(&self) -> Vec<MimeApps> {
        let prefixed: Vec<String> = self
            .desktops
            .iter()
            .map(|d| format!("{}-mimeapps.list", d.to_lowercase()))
            .collect();
        let mut files = Vec::new();
        let dirs = self
            .config
            .iter()
            .cloned()
            .chain(self.data.iter().map(|d| d.join("applications")));
        for dir in dirs {
            for name in &prefixed {
                files.push(dir.join(name));
            }
            files.push(dir.join("mimeapps.list"));
        }
        files
            .iter()
            .filter_map(|f| std::fs::read_to_string(f).ok())
            .map(|text| MimeApps::parse(&text))
            .collect()
    }
}

/// Walks `dir` (at most 3 levels deep) for `*.desktop`; IDs use `-` for sub-folders.
fn collect_desktop_files(root: &Path, dir: &Path, depth: u8, out: &mut Vec<(String, PathBuf)>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut items: Vec<_> = read.filter_map(Result::ok).map(|e| e.path()).collect();
    items.sort();
    for path in items {
        if path.is_dir() {
            if depth < 3 {
                collect_desktop_files(root, &path, depth + 1, out);
            }
        } else if path.extension().is_some_and(|e| e == "desktop")
            && let Ok(rel) = path.strip_prefix(root)
        {
            let id = rel.to_string_lossy().replace('/', "-");
            out.push((id, path));
        }
    }
}

/// Whether the entry's program exists (`TryExec`, else the first `Exec` word), looked up
/// in `PATH` when it is not an absolute path.
#[must_use]
pub fn program_exists(entry: &DesktopEntry) -> bool {
    let program = entry
        .try_exec
        .as_deref()
        .or_else(|| entry.exec.first().map(String::as_str));
    let Some(program) = program else {
        return false;
    };
    if program.contains('/') {
        return is_executable(Path::new(program));
    }
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|dir| is_executable(&dir.join(program)))
    })
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Kinora's own entries are never offered in its own "Open with".
fn is_ours(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    lower.starts_with("kinora") || lower.starts_with(&super::APP_ID.to_ascii_lowercase())
}

/// The associations for `mimes`, with Kinora itself left out.
#[must_use]
pub fn associations_for(dirs: &XdgDirs, mimes: &[&str]) -> Associations {
    let entries = dirs.entries();
    let lists = dirs.mimeapps();
    let mut found =
        desktop_entry::associations(&entries, &lists, mimes, &dirs.desktops, program_exists);
    found.apps.retain(|e| !is_ours(&e.id));
    if found.default.as_deref().is_some_and(is_ours) {
        found.default = None;
    }
    found
}

pub(super) fn apps_for(mimes: &[&str]) -> AppList {
    let found = associations_for(&XdgDirs::from_env(), mimes);
    AppList {
        apps: found
            .apps
            .into_iter()
            .map(|e| App {
                id: e.id,
                name: e.name,
            })
            .collect(),
        default: found.default,
        can_choose_other: true,
    }
}

/// Launches entry `id` for `file`.
pub(super) fn launch(id: &str, file: &Path) -> Result<(), OpenWithError> {
    let dirs = XdgDirs::from_env();
    let entry = dirs
        .entries()
        .into_iter()
        .find(|e| e.id == id)
        .ok_or(OpenWithError::NotInstalled)?;
    let command = desktop_entry::command_for(&entry, file);
    let (program, args) = command.split_first().ok_or(OpenWithError::NotInstalled)?;
    let mut cmd = std::process::Command::new(program);
    cmd.args(args);
    if let Some(dir) = entry.work_dir.as_ref().filter(|d| d.is_dir()) {
        cmd.current_dir(dir);
    } else if let Some(home) = std::env::var_os("HOME") {
        cmd.current_dir(home);
    }
    tracing::info!(app = id, ?command, "open with");
    super::spawn_detached(cmd)
}

/// "Choose another app…": the desktop portal's own chooser (`OpenFile` with `ask`).
/// `parent`: the X11 window ID, so the chooser is placed over Kinora.
pub(super) fn choose_other(file: &Path, parent: Option<u64>) -> Result<(), OpenWithError> {
    use std::collections::HashMap;
    use zbus::zvariant::{Fd, Value};

    let portal = |e: zbus::Error| OpenWithError::Portal(e.to_string());
    let handle = std::fs::File::open(file).map_err(OpenWithError::Launch)?;
    let connection = zbus::blocking::Connection::session().map_err(portal)?;
    let parent = parent.map_or_else(String::new, |xid| format!("x11:{xid:x}"));
    let mut options: HashMap<&str, Value<'_>> = HashMap::new();
    options.insert("ask", Value::from(true));
    connection
        .call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.OpenURI"),
            "OpenFile",
            &(parent.as_str(), Fd::from(&handle), options),
        )
        .map_err(portal)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kinora-ow-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn app_text(name: &str, exec: &str, mime: &str) -> String {
        format!("[Desktop Entry]\nType=Application\nName={name}\nExec={exec}\nMimeType={mime};\n")
    }

    #[test]
    fn scans_xdg_dirs_with_precedence_and_mimeapps() {
        let root = temp_dir("scan");
        let home = root.join("home");
        let system = root.join("usr");
        let config = root.join("config");
        // The user's copy of an entry overrides the system one.
        write(
            &home.join("applications/vlc.desktop"),
            &app_text("VLC (user)", "sh %U", "video/mp4"),
        );
        write(
            &system.join("applications/vlc.desktop"),
            &app_text("VLC (system)", "sh %U", "video/mp4"),
        );
        write(
            &system.join("applications/kde/mpv.desktop"),
            &app_text("mpv", "sh %f", "video/mp4"),
        );
        write(
            &system.join("applications/missing.desktop"),
            &app_text("Missing", "/nonexistent/program %f", "video/mp4"),
        );
        write(
            &system.join("applications/io.github.morabeeh.Kinora.desktop"),
            &app_text("Kinora", "sh %f", "video/mp4"),
        );
        write(
            &config.join("x-cinnamon-mimeapps.list"),
            "[Default Applications]\nvideo/mp4=kde-mpv.desktop\n",
        );
        let dirs = XdgDirs {
            data: vec![home, system],
            config: vec![config],
            desktops: vec!["X-Cinnamon".into()],
            languages: Vec::new(),
        };
        let found = associations_for(&dirs, &["video/mp4"]);
        let names: Vec<&str> = found.apps.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["mpv", "VLC (user)"]);
        assert_eq!(found.default.as_deref(), Some("kde-mpv.desktop"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn finds_programs_in_path() {
        let entry = desktop_entry::parse(
            "sh.desktop",
            "[Desktop Entry]\nType=Application\nName=Sh\nExec=sh -c true\n",
            Path::new("/x"),
            &[],
        )
        .unwrap();
        assert!(program_exists(&entry));
    }

    /// `cargo test -p kinora_platform --release open_with_timing -- --ignored --nocapture`
    #[test]
    #[ignore = "timing, run by hand"]
    fn open_with_timing() {
        let root = temp_dir("timing");
        for i in 0..400 {
            let mime = if i % 10 == 0 {
                "image/jpeg"
            } else {
                "text/plain"
            };
            write(
                &root.join(format!("usr/applications/app{i}.desktop")),
                &app_text(&format!("App {i}"), "sh %f", mime),
            );
        }
        let dirs = XdgDirs {
            data: vec![root.join("usr")],
            config: vec![root.join("config")],
            desktops: vec!["X-Cinnamon".into()],
            languages: vec!["de_DE".into(), "de".into()],
        };
        let started = std::time::Instant::now();
        let found = associations_for(&dirs, &["image/jpeg", "image/jpg"]);
        println!(
            "400 entries: {} apps in {:?}",
            found.apps.len(),
            started.elapsed()
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
