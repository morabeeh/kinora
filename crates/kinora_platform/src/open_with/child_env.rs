//! The environment for programs Kinora starts ("Open with", "Show in folder", wallpaper
//! tools) when Kinora itself runs from an **`AppImage`**.
//!
//! The `AppImage` runtime sets `APPIMAGE`, `APPDIR`, `ARGV0` and `OWD`, and our `AppRun` hook
//! (`packaging/appimage/apprun-hooks/kinora-env.sh`) points `LIBHEIF_PLUGIN_PATH` into the
//! bundle. Other `AppRun` scripts and linuxdeploy plugin hooks prepend bundle folders to
//! `PATH`, `LD_LIBRARY_PATH`, `XDG_DATA_DIRS`, `GST_PLUGIN_*`, `GIO_MODULE_DIR` and so on.
//! A system app started with those would load *our* bundled libraries and plugins and
//! could crash, so its environment is put back the way the desktop gave it to us:
//!
//! 1. Variables our hook changed are restored from the copies it saved
//!    (`KINORA_APPIMAGE_SAVED` lists them; `KINORA_ORIG_<NAME>` holds each original
//!    value, absent when the variable was unset before).
//! 2. Every other variable loses the `:`-separated entries inside the bundle (`$APPDIR`);
//!    a variable left empty that way is removed. This catches what other hooks prepend
//!    without saving the original.
//! 3. The runtime's own variables and our saved copies are removed.
//!
//! Outside an `AppImage` (no `APPIMAGE` and no `APPDIR`) nothing changes.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt as _;

/// Names (space-separated) of the variables our `AppRun` hook saved before changing them.
const SAVED_LIST: &str = "KINORA_APPIMAGE_SAVED";
/// Prefix of the saved original values: `KINORA_ORIG_PATH` is the original `PATH`.
const ORIG_PREFIX: &str = "KINORA_ORIG_";
/// Set by the `AppImage` runtime; meaningless (or harmful) for other programs.
const RUNTIME_VARS: &[&str] = &["APPIMAGE", "APPDIR", "ARGV0", "OWD"];

/// One change to apply to a child's environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum EnvChange {
    /// Set the variable to this value.
    Set(OsString, OsString),
    /// Remove the variable.
    Remove(OsString),
}

/// The changes that turn `vars` (our own environment) into the environment a program
/// started by us should get. Empty when we are not running from an `AppImage`.
pub(crate) fn changes<I>(vars: I) -> Vec<EnvChange>
where
    I: IntoIterator<Item = (OsString, OsString)>,
{
    let vars: Vec<(OsString, OsString)> = vars.into_iter().collect();
    let get = |name: &str| {
        vars.iter()
            .find(|(k, _)| k.as_os_str() == OsStr::new(name))
            .map(|(_, v)| v.clone())
    };
    let appdir = get("APPDIR").filter(|d| !d.is_empty());
    if appdir.is_none() && get("APPIMAGE").is_none() {
        return Vec::new();
    }
    let saved: Vec<String> = get(SAVED_LIST)
        .map(|list| {
            list.to_string_lossy()
                .split_ascii_whitespace()
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();

    let mut out = Vec::new();
    // 1. Restore what our hook saved.
    for name in &saved {
        match get(&format!("{ORIG_PREFIX}{name}")) {
            Some(original) => out.push(EnvChange::Set(name.into(), original)),
            None => out.push(EnvChange::Remove(name.into())),
        }
    }
    // 2. Strip bundle entries from everything else.
    if let Some(appdir) = appdir.as_deref() {
        for (name, value) in &vars {
            let name_str = name.to_string_lossy();
            if saved.iter().any(|s| *s == name_str)
                || name_str.starts_with(ORIG_PREFIX)
                || name_str == SAVED_LIST
                || RUNTIME_VARS.contains(&name_str.as_ref())
            {
                continue;
            }
            match strip_entries(value, appdir) {
                Stripped::Unchanged => {}
                Stripped::Empty => out.push(EnvChange::Remove(name.clone())),
                Stripped::Kept(kept) => out.push(EnvChange::Set(name.clone(), kept)),
            }
        }
    }
    // 3. Drop the runtime's variables and our bookkeeping.
    for (name, _) in &vars {
        let name_str = name.to_string_lossy();
        if name_str.starts_with(ORIG_PREFIX)
            || name_str == SAVED_LIST
            || RUNTIME_VARS.contains(&name_str.as_ref())
        {
            out.push(EnvChange::Remove(name.clone()));
        }
    }
    out
}

/// Applies [`changes`] for the current process environment to `command`.
pub(crate) fn clean(command: &mut std::process::Command) {
    let changes = changes(std::env::vars_os());
    if !changes.is_empty() {
        tracing::debug!(
            count = changes.len(),
            "AppImage: restoring the child environment"
        );
    }
    for change in changes {
        match change {
            EnvChange::Set(name, value) => {
                command.env(name, value);
            }
            EnvChange::Remove(name) => {
                command.env_remove(name);
            }
        }
    }
}

enum Stripped {
    Unchanged,
    Empty,
    Kept(OsString),
}

/// Removes the `:`-separated entries of `value` that are `appdir` or lie inside it.
/// Works on bytes: environment values need not be UTF-8 on Linux.
fn strip_entries(value: &OsStr, appdir: &OsStr) -> Stripped {
    let root = appdir.as_bytes();
    let root = root.strip_suffix(b"/").unwrap_or(root);
    if root.is_empty() {
        return Stripped::Unchanged;
    }
    let inside = |entry: &[u8]| {
        entry
            .strip_prefix(root)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(b"/"))
    };
    let entries: Vec<&[u8]> = value.as_bytes().split(|&b| b == b':').collect();
    if !entries.iter().any(|e| inside(e)) {
        return Stripped::Unchanged;
    }
    let kept: Vec<&[u8]> = entries.into_iter().filter(|e| !inside(e)).collect();
    if kept.iter().all(|e| e.is_empty()) {
        return Stripped::Empty;
    }
    Stripped::Kept(OsStr::from_bytes(&kept.join(&b':')).to_os_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        pairs.iter().map(|(k, v)| (k.into(), v.into())).collect()
    }

    fn set(k: &str, v: &str) -> EnvChange {
        EnvChange::Set(k.into(), v.into())
    }

    fn remove(k: &str) -> EnvChange {
        EnvChange::Remove(k.into())
    }

    #[test]
    fn nothing_changes_outside_an_appimage() {
        let vars = env(&[
            ("PATH", "/usr/bin:/bin"),
            ("LD_LIBRARY_PATH", "/opt/x/lib"),
            ("KINORA_APPIMAGE_SAVED", "PATH"),
            ("KINORA_ORIG_PATH", "/bin"),
        ]);
        assert_eq!(changes(vars), Vec::new());
    }

    #[test]
    fn saved_originals_are_restored_and_unset_ones_removed() {
        let vars = env(&[
            ("APPIMAGE", "/home/u/Kinora.AppImage"),
            ("APPDIR", "/tmp/.mount_KinoraX"),
            ("KINORA_APPIMAGE_SAVED", "LIBHEIF_PLUGIN_PATH PATH"),
            ("KINORA_ORIG_PATH", "/usr/bin:/bin"),
            ("PATH", "/tmp/.mount_KinoraX/usr/bin:/usr/bin:/bin"),
            (
                "LIBHEIF_PLUGIN_PATH",
                "/tmp/.mount_KinoraX/usr/lib/libheif/plugins",
            ),
            ("HOME", "/home/u"),
        ]);
        let got = changes(vars);
        assert_eq!(
            got,
            vec![
                remove("LIBHEIF_PLUGIN_PATH"),
                set("PATH", "/usr/bin:/bin"),
                remove("APPIMAGE"),
                remove("APPDIR"),
                remove("KINORA_APPIMAGE_SAVED"),
                remove("KINORA_ORIG_PATH"),
            ]
        );
    }

    #[test]
    fn bundle_entries_are_stripped_from_unsaved_variables() {
        let vars = env(&[
            ("APPDIR", "/tmp/.mount_abc/"),
            (
                "LD_LIBRARY_PATH",
                "/tmp/.mount_abc/usr/lib:/tmp/.mount_abc/usr/lib/x86_64",
            ),
            (
                "XDG_DATA_DIRS",
                "/tmp/.mount_abc/usr/share:/usr/local/share:/usr/share",
            ),
            ("GST_PLUGIN_SYSTEM_PATH", "/tmp/.mount_abc"),
            // A sibling folder whose name merely starts the same way is not ours.
            ("SOME_PATH", "/tmp/.mount_abcdef/lib:/opt/lib"),
            ("ARGV0", "./Kinora.AppImage"),
            ("OWD", "/home/u"),
        ]);
        let got = changes(vars);
        assert_eq!(
            got,
            vec![
                remove("LD_LIBRARY_PATH"),
                set("XDG_DATA_DIRS", "/usr/local/share:/usr/share"),
                remove("GST_PLUGIN_SYSTEM_PATH"),
                remove("APPDIR"),
                remove("ARGV0"),
                remove("OWD"),
            ]
        );
    }

    #[test]
    fn non_utf8_values_survive() {
        use std::os::unix::ffi::OsStringExt as _;
        let odd = OsString::from_vec(b"/data/caf\xe9:/tmp/.mount_q/usr/bin".to_vec());
        let vars = vec![
            (OsString::from("APPDIR"), OsString::from("/tmp/.mount_q")),
            (OsString::from("PATH"), odd),
        ];
        let got = changes(vars);
        assert_eq!(
            got.first(),
            Some(&EnvChange::Set(
                "PATH".into(),
                OsString::from_vec(b"/data/caf\xe9".to_vec())
            ))
        );
    }

    #[test]
    fn empty_entries_and_appimage_without_appdir() {
        // Only APPIMAGE (unusual): no folder to strip, but the runtime variables go.
        let got = changes(env(&[("APPIMAGE", "/a/K.AppImage"), ("PATH", "/bin")]));
        assert_eq!(got, vec![remove("APPIMAGE")]);
        // Empty entries that were there stay (only bundle entries are dropped).
        let got = changes(env(&[("APPDIR", "/m"), ("X", "/m/a::/b")]));
        assert_eq!(got.first(), Some(&set("X", ":/b")));
    }

    #[test]
    fn clean_applies_to_a_command() {
        // Smoke test on the real environment: never panics, and outside an AppImage it
        // leaves the command's environment untouched.
        let mut cmd = std::process::Command::new("true");
        clean(&mut cmd);
        if std::env::var_os("APPIMAGE").is_none() && std::env::var_os("APPDIR").is_none() {
            assert_eq!(cmd.get_envs().count(), 0);
        }
    }
}
