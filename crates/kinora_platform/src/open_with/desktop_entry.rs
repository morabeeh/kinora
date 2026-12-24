//! freedesktop.org application entries (`.desktop` files) and `mimeapps.list`: which
//! installed applications can open a MIME type, and the command line that launches one.
//!
//! Specs: Desktop Entry Specification 1.5 (keys, escapes, `Exec` field codes) and the MIME
//! Applications Associations Specification 1.0.1 (`mimeapps.list` lookup order).
//!
//! The parsing is plain string work, compiled and unit-tested on every OS; only Linux
//! (and other freedesktop systems) uses it at run time. In C# terms this module is a small
//! INI reader plus a `ProcessStartInfo` builder.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// One application from a `.desktop` file (only what "Open with" needs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopEntry {
    /// Desktop file ID (`org.videolan.VLC.desktop`; sub-folders become `-`).
    pub id: String,
    /// Display name, localised when the file has a translation.
    pub name: String,
    /// The `Exec` command line, split into arguments (field codes still in place).
    pub exec: Vec<String>,
    /// `TryExec`: a program that must exist for the entry to be shown.
    pub try_exec: Option<String>,
    /// `MimeType` list.
    pub mime_types: Vec<String>,
    /// `NoDisplay=true` (exists, but not for menus).
    pub no_display: bool,
    /// `Terminal=true` (needs a terminal; not offered for photos and videos).
    pub terminal: bool,
    /// `OnlyShowIn` desktops.
    pub only_show_in: Vec<String>,
    /// `NotShowIn` desktops.
    pub not_show_in: Vec<String>,
    /// `Path`: working directory.
    pub work_dir: Option<PathBuf>,
    /// `Icon` (name or path), for `%i`.
    pub icon: Option<String>,
    /// Where the file was found, for `%k`.
    pub file: PathBuf,
}

impl DesktopEntry {
    /// Whether this entry should be offered on a desktop named by `XDG_CURRENT_DESKTOP`
    /// (`desktops`: its colon-separated parts, e.g. `["X-Cinnamon"]`).
    #[must_use]
    pub fn shown_in(&self, desktops: &[String]) -> bool {
        let matches = |list: &[String]| list.iter().any(|d| desktops.contains(d));
        if !self.only_show_in.is_empty() && !matches(&self.only_show_in) {
            return false;
        }
        !matches(&self.not_show_in)
    }

    /// Whether the entry declares `mime` (or one of its aliases).
    #[must_use]
    pub fn handles(&self, mimes: &[&str]) -> bool {
        self.mime_types.iter().any(|m| mimes.contains(&m.as_str()))
    }
}

/// Undoes the escapes of a `string`/`localestring` value: `\s \n \t \r \\`.
#[must_use]
pub fn unescape_value(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') | None => out.push('\\'),
            // Unknown escapes (and `\;` in lists) are kept for the next stage.
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
        }
    }
    out
}

/// Splits a `;`-separated list value (`\;` is a literal semicolon). Empty items dropped.
#[must_use]
pub fn split_list(raw: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut current = String::new();
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&';') => {
                current.push(';');
                chars.next();
            }
            ';' => items.push(std::mem::take(&mut current)),
            _ => current.push(c),
        }
    }
    items.push(current);
    items
        .into_iter()
        .map(|s| unescape_value(s.trim()))
        .filter(|s| !s.is_empty())
        .collect()
}

/// Splits an (already unescaped) `Exec` value into arguments. Arguments are separated by
/// spaces; double quotes group, and inside them `\"`, `` \` ``, `\$` and `\\` are literal.
/// `None` for an unterminated quote (the entry is then ignored, as the spec asks).
#[must_use]
pub fn split_exec(exec: &str) -> Option<Vec<String>> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_arg = false;
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                in_arg = true;
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => match chars.next()? {
                            e @ ('"' | '`' | '$' | '\\') => current.push(e),
                            other => {
                                current.push('\\');
                                current.push(other);
                            }
                        },
                        other => current.push(other),
                    }
                }
            }
            ' ' | '\t' | '\n' => {
                if in_arg {
                    args.push(std::mem::take(&mut current));
                    in_arg = false;
                }
            }
            _ => {
                in_arg = true;
                current.push(c);
            }
        }
    }
    if in_arg {
        args.push(current);
    }
    (!args.is_empty()).then_some(args)
}

/// Turns an entry's `Exec` into the program and arguments that open `file`.
///
/// `%f`/`%F` → the path, `%u`/`%U` → a `file://` URI, `%i` → `--icon <Icon>`, `%c` → the
/// name, `%k` → the `.desktop` file, `%%` → `%`; deprecated codes are dropped. An `Exec`
/// without a file code gets the path appended (as `GLib` does), so the file still opens.
#[must_use]
pub fn command_for(entry: &DesktopEntry, file: &Path) -> Vec<String> {
    let path = file.to_string_lossy().into_owned();
    let uri = file_uri(file);
    let mut out = Vec::with_capacity(entry.exec.len() + 1);
    let mut used_file = false;
    for arg in &entry.exec {
        match arg.as_str() {
            "%f" | "%F" => {
                out.push(path.clone());
                used_file = true;
            }
            "%u" | "%U" => {
                out.push(uri.clone());
                used_file = true;
            }
            "%i" => {
                if let Some(icon) = &entry.icon {
                    out.push("--icon".to_owned());
                    out.push(icon.clone());
                }
            }
            _ => {
                let mut expanded = String::with_capacity(arg.len());
                let mut chars = arg.chars();
                while let Some(c) = chars.next() {
                    if c != '%' {
                        expanded.push(c);
                        continue;
                    }
                    match chars.next() {
                        Some('%') => expanded.push('%'),
                        Some('f' | 'F') => {
                            expanded.push_str(&path);
                            used_file = true;
                        }
                        Some('u' | 'U') => {
                            expanded.push_str(&uri);
                            used_file = true;
                        }
                        Some('c') => expanded.push_str(&entry.name),
                        Some('k') => expanded.push_str(&entry.file.to_string_lossy()),
                        // %i inside a word, deprecated %d %D %n %N %v %m, unknown codes.
                        Some(_) | None => {}
                    }
                }
                if !expanded.is_empty() {
                    out.push(expanded);
                }
            }
        }
    }
    if !used_file {
        out.push(path);
    }
    out
}

/// `file:///…` URI for an absolute path, percent-encoding everything outside the
/// unreserved set (and keeping `/`).
#[must_use]
pub fn file_uri(path: &Path) -> String {
    let mut uri = String::from("file://");
    for byte in path.to_string_lossy().bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/') {
            uri.push(char::from(byte));
        } else {
            let _ = write!(uri, "%{byte:02X}");
        }
    }
    uri
}

/// Parses the `[Desktop Entry]` group of a `.desktop` file. `None` when it is not a
/// launchable application (wrong type, hidden, no or broken `Exec`).
///
/// `languages`: locale candidates in preference order (`["de_DE", "de"]`) for `Name[…]`.
#[must_use]
pub fn parse(id: &str, text: &str, file: &Path, languages: &[String]) -> Option<DesktopEntry> {
    let mut in_main = false;
    let mut values: HashMap<&str, &str> = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            in_main = line == "[Desktop Entry]";
            continue;
        }
        if !in_main {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            // The first occurrence of a key wins (duplicates are invalid anyway).
            values.entry(key.trim()).or_insert(value.trim());
        }
    }
    let get = |key: &str| values.get(key).copied();
    let flag = |key: &str| get(key).is_some_and(|v| v == "true");
    if get("Type") != Some("Application") || flag("Hidden") {
        return None;
    }
    let exec = split_exec(&unescape_value(get("Exec")?))?;
    let name = languages
        .iter()
        .find_map(|lang| get(&format!("Name[{lang}]")))
        .or_else(|| get("Name"))
        .map(unescape_value)?;
    Some(DesktopEntry {
        id: id.to_owned(),
        name,
        exec,
        try_exec: get("TryExec").map(unescape_value).filter(|s| !s.is_empty()),
        mime_types: get("MimeType").map(split_list).unwrap_or_default(),
        no_display: flag("NoDisplay"),
        terminal: flag("Terminal"),
        only_show_in: get("OnlyShowIn").map(split_list).unwrap_or_default(),
        not_show_in: get("NotShowIn").map(split_list).unwrap_or_default(),
        work_dir: get("Path")
            .map(unescape_value)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from),
        icon: get("Icon").map(unescape_value).filter(|s| !s.is_empty()),
        file: file.to_path_buf(),
    })
}

/// The three groups of one `mimeapps.list` file: MIME type → desktop file IDs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MimeApps {
    /// `[Default Applications]`.
    pub default: HashMap<String, Vec<String>>,
    /// `[Added Associations]`.
    pub added: HashMap<String, Vec<String>>,
    /// `[Removed Associations]`.
    pub removed: HashMap<String, Vec<String>>,
}

impl MimeApps {
    /// Parses one `mimeapps.list` file.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut apps = Self::default();
        let mut group: Option<&mut HashMap<String, Vec<String>>> = None;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line.starts_with('[') {
                group = match line {
                    "[Default Applications]" => Some(&mut apps.default),
                    "[Added Associations]" => Some(&mut apps.added),
                    "[Removed Associations]" => Some(&mut apps.removed),
                    _ => None,
                };
                continue;
            }
            if let (Some(map), Some((key, value))) = (group.as_deref_mut(), line.split_once('=')) {
                map.entry(key.trim().to_owned())
                    .or_default()
                    .extend(split_list(value));
            }
        }
        apps
    }
}

/// What "Open with" offers for one file: the apps in menu order and the default app's ID.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Associations {
    /// Applications that declared the type (or were added for it), default first.
    pub apps: Vec<DesktopEntry>,
    /// The default application, if one is set and installed.
    pub default: Option<String>,
}

/// Combines the installed entries and the `mimeapps.list` files (highest precedence
/// first) into the list for `mimes` (a type and its aliases).
///
/// Rules (MIME apps spec §3): the first *installed* default wins; added associations
/// count as declared; removed associations hide an app unless it is the default.
#[must_use]
pub fn associations(
    entries: &[DesktopEntry],
    lists: &[MimeApps],
    mimes: &[&str],
    desktops: &[String],
    exists: impl Fn(&DesktopEntry) -> bool,
) -> Associations {
    let usable = |e: &DesktopEntry| !e.terminal && e.shown_in(desktops) && exists(e);
    let by_id: HashMap<&str, &DesktopEntry> = entries
        .iter()
        .filter(|e| usable(e))
        .map(|e| (e.id.as_str(), e))
        .collect();
    let ids_in = |map: &HashMap<String, Vec<String>>| -> Vec<String> {
        mimes
            .iter()
            .filter_map(|m| map.get(*m))
            .flatten()
            .cloned()
            .collect()
    };
    let default = lists
        .iter()
        .flat_map(|l| ids_in(&l.default))
        .find(|id| by_id.contains_key(id.as_str()));
    let removed: HashSet<String> = lists.iter().flat_map(|l| ids_in(&l.removed)).collect();
    let mut order: Vec<String> = Vec::new();
    order.extend(default.clone());
    order.extend(lists.iter().flat_map(|l| ids_in(&l.added)));
    let mut declared: Vec<&DesktopEntry> = entries
        .iter()
        .filter(|e| e.handles(mimes) && !e.no_display)
        .collect();
    declared.sort_by_key(|e| e.name.to_lowercase());
    order.extend(declared.iter().map(|e| e.id.clone()));
    let mut seen = HashSet::new();
    let apps = order
        .into_iter()
        .filter(|id| Some(id) == default.as_ref() || !removed.contains(id))
        .filter(|id| seen.insert(id.clone()))
        .filter_map(|id| by_id.get(id.as_str()).map(|e| (*e).clone()))
        .collect();
    Associations { apps, default }
}

/// Locale candidates for `Name[…]` from a POSIX locale string (`de_DE.UTF-8@euro` →
/// `de_DE@euro`, `de_DE`, `de@euro`, `de`), as the spec's matching rules describe.
#[must_use]
pub fn language_candidates(locale: &str) -> Vec<String> {
    let (rest, modifier) = match locale.split_once('@') {
        Some((r, m)) => (r, Some(m)),
        None => (locale, None),
    };
    let rest = rest.split('.').next().unwrap_or("");
    let (lang, country) = match rest.split_once('_') {
        Some((l, c)) => (l, Some(c)),
        None => (rest, None),
    };
    if lang.is_empty() || lang == "C" || lang == "POSIX" {
        return Vec::new();
    }
    let mut out = Vec::new();
    if let (Some(c), Some(m)) = (country, modifier) {
        out.push(format!("{lang}_{c}@{m}"));
    }
    if let Some(c) = country {
        out.push(format!("{lang}_{c}"));
    }
    if let Some(m) = modifier {
        out.push(format!("{lang}@{m}"));
    }
    out.push(lang.to_owned());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const VLC: &str = r"[Desktop Entry]
Version=1.0
Name=VLC media player
Name[de]=VLC Media Player
GenericName=Media player
Exec=/usr/bin/vlc --started-from-file %U
TryExec=/usr/bin/vlc
Icon=vlc
Terminal=false
Type=Application
MimeType=video/mp4;video/x-matroska;image/jpeg;
Keywords=Player;Capture;DVD;Audio;Video;Server;Broadcast;

[Desktop Action play]
Exec=/usr/bin/vlc --play-and-exit %F
";

    fn entry(id: &str, text: &str) -> DesktopEntry {
        parse(
            id,
            text,
            Path::new("/usr/share/applications/x.desktop"),
            &[],
        )
        .unwrap()
    }

    #[test]
    fn parses_an_entry() {
        let e = parse(
            "vlc.desktop",
            VLC,
            Path::new("/usr/share/applications/vlc.desktop"),
            &["de_DE".into(), "de".into()],
        )
        .unwrap();
        assert_eq!(e.name, "VLC Media Player");
        assert_eq!(e.exec, ["/usr/bin/vlc", "--started-from-file", "%U"]);
        assert_eq!(e.try_exec.as_deref(), Some("/usr/bin/vlc"));
        assert_eq!(
            e.mime_types,
            ["video/mp4", "video/x-matroska", "image/jpeg"]
        );
        assert!(!e.no_display && !e.terminal);
        // The action group's Exec does not leak into the main entry.
        assert_eq!(entry("vlc.desktop", VLC).name, "VLC media player");
    }

    #[test]
    fn rejects_non_apps() {
        let link = "[Desktop Entry]\nType=Link\nName=x\nURL=http://example.com\n";
        assert!(parse("l.desktop", link, Path::new("/x"), &[]).is_none());
        let hidden = "[Desktop Entry]\nType=Application\nName=x\nExec=x\nHidden=true\n";
        assert!(parse("h.desktop", hidden, Path::new("/x"), &[]).is_none());
        let no_exec = "[Desktop Entry]\nType=Application\nName=x\n";
        assert!(parse("n.desktop", no_exec, Path::new("/x"), &[]).is_none());
        let bad_quote = "[Desktop Entry]\nType=Application\nName=x\nExec=\"x %f\n";
        assert!(parse("q.desktop", bad_quote, Path::new("/x"), &[]).is_none());
    }

    #[test]
    fn exec_quoting_and_escapes() {
        // In the file: Exec="/opt/My App/run" --title "a \\"b\\"" %f
        let raw = r#""/opt/My App/run" --title "a \\"b\\"" %f"#;
        let args = split_exec(&unescape_value(raw)).unwrap();
        assert_eq!(args, ["/opt/My App/run", "--title", "a \"b\"", "%f"]);
        // `\s` is a plain space at the string level, so it still separates arguments.
        assert_eq!(
            split_exec(&unescape_value(r"gimp-2.10\s--new %U")).unwrap(),
            ["gimp-2.10", "--new", "%U"]
        );
        assert_eq!(split_exec("  a   b  ").unwrap(), ["a", "b"]);
        assert!(split_exec("   ").is_none());
    }

    #[test]
    fn field_codes() {
        let mut e = entry("vlc.desktop", VLC);
        let file = Path::new("/home/me/My Videos/clip #1.mkv");
        assert_eq!(
            command_for(&e, file),
            [
                "/usr/bin/vlc",
                "--started-from-file",
                "file:///home/me/My%20Videos/clip%20%231.mkv"
            ]
        );
        e.exec = vec![
            "app".into(),
            "%i".into(),
            "--name=%c".into(),
            "%d".into(),
            "100%%".into(),
            "%F".into(),
        ];
        assert_eq!(
            command_for(&e, file),
            [
                "app",
                "--icon",
                "vlc",
                "--name=VLC media player",
                "100%",
                "/home/me/My Videos/clip #1.mkv"
            ]
        );
        // No file code: the path is appended.
        e.exec = vec!["viewer".into(), "--fullscreen".into()];
        assert_eq!(
            command_for(&e, file).last().unwrap(),
            file.to_str().unwrap()
        );
        // Code glued to an option.
        e.exec = vec!["app".into(), "--open=%f".into()];
        assert_eq!(
            command_for(&e, file),
            ["app", "--open=/home/me/My Videos/clip #1.mkv"]
        );
    }

    #[test]
    fn uri_encoding_keeps_utf8_and_slashes() {
        assert_eq!(
            file_uri(Path::new("/tmp/Ström ø.jpg")),
            "file:///tmp/Str%C3%B6m%20%C3%B8.jpg"
        );
    }

    #[test]
    fn lists_and_escapes() {
        assert_eq!(split_list("a;b\\;c;;d;"), ["a", "b;c", "d"]);
        assert_eq!(unescape_value(r"a\sb\\c\n"), "a b\\c\n");
    }

    fn app(id: &str, name: &str, mimes: &[&str]) -> DesktopEntry {
        DesktopEntry {
            id: id.into(),
            name: name.into(),
            exec: vec![id.into(), "%f".into()],
            try_exec: None,
            mime_types: mimes.iter().map(|m| (*m).to_owned()).collect(),
            no_display: false,
            terminal: false,
            only_show_in: Vec::new(),
            not_show_in: Vec::new(),
            work_dir: None,
            icon: None,
            file: PathBuf::from("/x"),
        }
    }

    #[test]
    fn associations_follow_mimeapps_rules() {
        let entries = vec![
            app("eog.desktop", "Image Viewer", &["image/jpeg"]),
            app("gimp.desktop", "GIMP", &["image/jpeg"]),
            app("vlc.desktop", "VLC", &["video/mp4"]),
            app("pix.desktop", "Pix", &["image/jpg"]),
            app("old.desktop", "Old", &["image/jpeg"]),
        ];
        let user = MimeApps::parse(
            "[Default Applications]\nimage/jpeg=missing.desktop;gimp.desktop;\n\
             [Added Associations]\nimage/jpeg=vlc.desktop;\n\
             [Removed Associations]\nimage/jpeg=old.desktop;\n",
        );
        let system = MimeApps::parse("[Default Applications]\nimage/jpeg=eog.desktop\n");
        let a = associations(
            &entries,
            &[user, system],
            &["image/jpeg", "image/jpg"],
            &["X-Cinnamon".into()],
            |_| true,
        );
        assert_eq!(a.default.as_deref(), Some("gimp.desktop"));
        let ids: Vec<&str> = a.apps.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(
            ids,
            ["gimp.desktop", "vlc.desktop", "eog.desktop", "pix.desktop"]
        );
    }

    #[test]
    fn desktop_filters_and_missing_programs() {
        let mut gnome_only = app("g.desktop", "G", &["image/png"]);
        gnome_only.only_show_in = vec!["GNOME".into()];
        let mut not_cinnamon = app("n.desktop", "N", &["image/png"]);
        not_cinnamon.not_show_in = vec!["X-Cinnamon".into()];
        let mut terminal = app("t.desktop", "T", &["image/png"]);
        terminal.terminal = true;
        let mut hidden = app("h.desktop", "H", &["image/png"]);
        hidden.no_display = true;
        let ok = app("ok.desktop", "Ok", &["image/png"]);
        let gone = app("gone.desktop", "Gone", &["image/png"]);
        let entries = vec![gnome_only, not_cinnamon, terminal, hidden, ok, gone];
        let a = associations(&entries, &[], &["image/png"], &["X-Cinnamon".into()], |e| {
            e.id != "gone.desktop"
        });
        let ids: Vec<&str> = a.apps.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["ok.desktop"]);
        // A NoDisplay app is still offered when it is the default.
        let list = MimeApps::parse("[Default Applications]\nimage/png=h.desktop\n");
        let a = associations(&entries, &[list], &["image/png"], &[], |_| true);
        assert_eq!(a.apps.first().map(|e| e.id.as_str()), Some("h.desktop"));
    }

    #[test]
    fn locale_candidates() {
        assert_eq!(
            language_candidates("de_DE.UTF-8@euro"),
            ["de_DE@euro", "de_DE", "de@euro", "de"]
        );
        assert_eq!(language_candidates("fr"), ["fr"]);
        assert_eq!(language_candidates("C.UTF-8"), Vec::<String>::new());
    }
}
