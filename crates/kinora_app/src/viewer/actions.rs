//! Phase 5 file actions on the viewer (brief §5.6, `UI_SPEC.md` §2.3, §3.6, §3.12):
//! Open with, Show in folder, Copy, Copy path, Rename (F2), Delete → Trash with Undo,
//! Set as wallpaper, the default-viewer helper and live folder updates.
//!
//! The OS work (`kinora_platform`) runs on short-lived helper threads; results come back
//! to the UI thread through [`run_off_ui`] (C#: `Task.Run(...)` followed by a
//! continuation on the dispatcher).

use std::path::{Path, PathBuf};
use std::time::Duration;

use kinora_core::file_actions::{self, NameError};
use kinora_core::folder::MediaItem;
use kinora_core::media::MediaKind;
use kinora_platform::open_with::{self, AppList};
use kinora_platform::trash::{self, Trashed};
use kinora_platform::watch::{Change, FolderWatcher};
use slint::ComponentHandle as _;

use super::{Shown, Viewer, with_viewer};
use crate::chrome::tr;
use crate::ui::MenuEntry;

/// How long the "Moved to Trash · Undo" toast stays (`UI_SPEC` §3.12).
const UNDO_TOAST: Duration = Duration::from_secs(6);

/// State of the file actions, kept in the viewer.
#[derive(Debug, Default)]
pub struct FileActions {
    /// The apps of the open "Open with" menu, and the file they are for.
    open_with: Option<(PathBuf, AppList)>,
    /// The last trashed item, for Undo (Ctrl+Z / the toast's button).
    last_trashed: Option<(Trashed, MediaItem)>,
    /// A trash or restore is running (ignore repeated Del presses meanwhile).
    busy: bool,
    /// The file being renamed.
    renaming: Option<PathBuf>,
    /// Watches the open folder for files added/removed/renamed elsewhere.
    watcher: Option<FolderWatcher>,
    /// Bumped when the watched folder changes (drops stale batches).
    watch_generation: u64,
    /// Clipboard thread (started on the first Copy).
    clipboard: Option<kinora_platform::clipboard::Clipboard>,
}

/// Runs `work` on a helper thread, then `done` with its result on the UI thread.
pub(crate) fn run_off_ui<T: Send + 'static>(
    name: &str,
    work: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(&mut Viewer, T) + Send + 'static,
) {
    let spawned = std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || {
            let out = work();
            let _ = slint::invoke_from_event_loop(move || with_viewer(move |v| done(v, out)));
        });
    if let Err(err) = spawned {
        tracing::error!(%err, name, "could not start a helper thread");
    }
}

fn entry(label: &str, command: &str, shortcut: &str, separator_before: bool) -> MenuEntry {
    MenuEntry {
        label: label.into(),
        command: command.into(),
        shortcut: shortcut.into(),
        separator_before,
    }
}

fn mime_of(path: &Path) -> &'static str {
    path.extension()
        .and_then(|e| e.to_str())
        .and_then(file_actions::mime_type)
        .unwrap_or("application/octet-stream")
}

impl Viewer {
    /// The current item, if it is a file on disk that actions can work on.
    fn action_item(&self) -> Option<MediaItem> {
        let item = self.folder.current()?.clone();
        item.path.is_file().then_some(item)
    }

    /// The native window ID (X11 XID / HWND) for dialogs owned by Kinora's window.
    fn native_window(&self) -> Option<u64> {
        use slint::winit_030::WinitWindowAccessor as _;
        use slint::winit_030::winit::raw_window_handle::{HasWindowHandle as _, RawWindowHandle};
        let ui = self.ui()?;
        let raw = ui
            .window()
            .with_winit_window(|w| w.window_handle().ok().map(|h| h.as_raw()))
            .flatten()?;
        match raw {
            // An X11 XID is 32-bit; `h.window` is a C `unsigned long` (Linux only).
            #[cfg(not(windows))]
            RawWindowHandle::Xlib(h) => u32::try_from(h.window).ok().map(u64::from),
            RawWindowHandle::Xcb(h) => Some(u64::from(h.window.get())),
            RawWindowHandle::Win32(h) => u64::try_from(h.hwnd.get()).ok(),
            _ => None,
        }
    }

    /// Shows a toast with a button ("Undo") for `duration`.
    fn toast_with_action(&mut self, text: &str, action: &str, duration: Duration) {
        self.toast(text);
        let Some(ui) = self.ui() else { return };
        ui.set_toast_action(action.into());
        let weak = self.window.clone();
        self.toast_timer
            .start(slint::TimerMode::SingleShot, duration, move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_toast(slint::SharedString::new());
                    ui.set_toast_action(slint::SharedString::new());
                }
            });
    }

    // ------------------------------------------------------------------ menus

    /// ⋯ More: builds the entries for the current item and width class (`UI_SPEC` §2.3).
    pub fn toggle_more_menu(&mut self) {
        let Some(ui) = self.ui() else { return };
        if ui.get_more_open() {
            ui.set_more_open(false);
            return;
        }
        ui.set_open_with_open(false);
        let wide = ui.get_topbar_wide();
        let image = matches!(self.shown, Shown::Image { .. });
        let file = self.action_item().is_some();
        let mut entries = Vec::new();
        if !wide && self.folder.current().is_some() {
            if image {
                entries.push(entry(tr("Rotate clockwise"), "rotate", "R", false));
            }
            if file {
                entries.push(entry(tr("Open with…"), "open-with", "", false));
            }
            entries.push(entry(tr("Filmstrip"), "filmstrip", "F", false));
        }
        let sep = !entries.is_empty();
        entries.push(entry(tr("Open…"), "open", "Ctrl+O", sep));
        if image {
            entries.push(entry(
                tr("Rotate counter-clockwise"),
                "rotate-ccw",
                "Shift+R",
                false,
            ));
        }
        if file {
            let mut first = true;
            let mut push = |entries: &mut Vec<MenuEntry>, label, command, shortcut| {
                entries.push(entry(label, command, shortcut, first));
                first = false;
            };
            if image {
                push(&mut entries, tr("Copy"), "copy", "Ctrl+C");
            }
            push(
                &mut entries,
                tr("Copy file path"),
                "copy-path",
                "Ctrl+Shift+C",
            );
            push(&mut entries, tr("Rename"), "rename", "F2");
            push(&mut entries, tr("Show in folder"), "show-in-folder", "");
            if image {
                push(&mut entries, tr("Save as / Convert…"), "save-as", "Ctrl+S");
                push(&mut entries, tr("Set as wallpaper"), "wallpaper", "");
            }
        }
        entries.push(entry(tr("Slideshow"), "slideshow", "F5", true));
        entries.push(entry(tr("Keyboard shortcuts"), "shortcuts", "?", false));
        entries.push(entry(tr("Settings"), "settings", "Ctrl+,", false));
        ui.set_more_entries(slint::ModelRc::new(slint::VecModel::from(entries)));
        ui.set_more_open(true);
    }

    /// "Open with" button / menu entry: lists the apps (off the UI thread), then opens
    /// the menu.
    pub fn open_with_menu(&mut self) {
        let Some(ui) = self.ui() else { return };
        if ui.get_open_with_open() {
            ui.set_open_with_open(false);
            return;
        }
        ui.set_more_open(false);
        let Some(item) = self.action_item() else {
            return;
        };
        let path = item.path.clone();
        run_off_ui(
            "open-with",
            move || {
                let list = open_with::apps_for(&path);
                (path, list)
            },
            |v, (path, list)| v.show_open_with(path, list),
        );
    }

    fn show_open_with(&mut self, path: PathBuf, mut list: AppList) {
        let Some(ui) = self.ui() else { return };
        if self.folder.current().map(|i| &i.path) != Some(&path) {
            return; // the user moved on meanwhile
        }
        let mime = mime_of(&path);
        let pinned = self.settings.open_with.order(
            mime,
            &mut list.apps,
            |a| a.id.as_str(),
            list.default.as_deref(),
        );
        let mut entries: Vec<MenuEntry> = list
            .apps
            .iter()
            .enumerate()
            .map(|(i, app)| {
                let is_default = list.default.as_deref() == Some(app.id.as_str());
                entry(
                    &app.name,
                    &format!("app:{i}"),
                    if is_default { tr("Default") } else { "" },
                    pinned > 0 && i == pinned,
                )
            })
            .collect();
        if entries.is_empty() {
            entries.push(entry(tr("No apps found for this file type"), "", "", false));
        }
        if list.can_choose_other {
            entries.push(entry(
                tr("Choose another app…"),
                "open-with-other",
                "",
                true,
            ));
        }
        ui.set_open_with_entries(slint::ModelRc::new(slint::VecModel::from(entries)));
        ui.set_open_with_open(true);
        self.actions.open_with = Some((path, list));
    }

    /// An app in the "Open with" menu was chosen.
    pub fn open_with_app(&mut self, index: usize) {
        let Some((path, list)) = self.actions.open_with.take() else {
            return;
        };
        let Some(app) = list.apps.get(index).cloned() else {
            return;
        };
        self.settings.open_with.record(mime_of(&path), &app.id);
        crate::settings_store::save(&self.settings_with_video());
        self.pause_video();
        let name = app.name.clone();
        run_off_ui(
            "open-with",
            move || open_with::launch(&app.id, &path),
            move |v, result| match result {
                Ok(()) => v.toast(&format!("{} {name}", tr("Opening in"))),
                Err(err) => {
                    tracing::warn!(%err, "open with failed");
                    v.toast(&format!("{} {name}", tr("Couldn't start")));
                }
            },
        );
    }

    /// "Choose another app…": the OS's own chooser.
    pub fn open_with_other(&mut self) {
        let path = match self.actions.open_with.take() {
            Some((path, _)) => path,
            None => match self.action_item() {
                Some(item) => item.path,
                None => return,
            },
        };
        self.pause_video();
        let parent = self.native_window();
        run_off_ui(
            "open-with",
            move || open_with::choose_other(&path, parent),
            |v, result| {
                if let Err(err) = result {
                    tracing::warn!(%err, "app chooser failed");
                    v.toast(tr("The system app chooser isn't available"));
                }
            },
        );
    }

    /// The stutter hint's "Open with VLC": the VLC entry of "Open with", if installed.
    pub fn open_with_vlc(&mut self) {
        let Some(item) = self.action_item() else {
            return;
        };
        self.pause_video();
        let path = item.path;
        run_off_ui(
            "open-with",
            move || {
                let list = open_with::apps_for(&path);
                let vlc = list
                    .apps
                    .into_iter()
                    .find(|a| a.name.to_ascii_lowercase().contains("vlc"))?;
                Some(open_with::launch(&vlc.id, &path).is_ok())
            },
            |v, started| {
                if started != Some(true) {
                    v.toast(tr("VLC doesn't seem to be installed"));
                }
            },
        );
    }

    fn pause_video(&mut self) {
        if self.video.is_playing() {
            let _ = self.video.command("play-pause");
        }
    }

    // ------------------------------------------------------------------ simple actions

    /// Show in folder (Nemo / Explorer / Finder with the file selected).
    pub fn show_in_folder(&mut self) {
        let Some(item) = self.folder.current().cloned() else {
            return;
        };
        run_off_ui(
            "show-in-folder",
            move || kinora_platform::shell::show_in_folder(&item.path),
            |v, result| {
                if let Err(err) = result {
                    tracing::warn!(%err, "show in folder failed");
                    v.toast(tr("Couldn't open the file manager"));
                }
            },
        );
    }

    /// Ctrl+Shift+C: the full path as text.
    pub fn copy_path(&mut self) {
        let (Some(ui), Some(item)) = (self.ui(), self.folder.current()) else {
            return;
        };
        ui.invoke_copy_text(item.path.to_string_lossy().as_ref().into());
    }

    /// Ctrl+C: the image itself, at full resolution and with its orientation applied.
    pub fn copy_image(&mut self) {
        let Some(item) = self.action_item() else {
            return;
        };
        if item.kind != MediaKind::Image {
            return;
        }
        if self.actions.clipboard.is_none() {
            match kinora_platform::clipboard::Clipboard::start() {
                Ok(c) => self.actions.clipboard = Some(c),
                Err(err) => {
                    tracing::warn!(%err, "no clipboard thread");
                    return;
                }
            }
        }
        let Some(clipboard) = self.actions.clipboard.clone() else {
            return;
        };
        let max_bytes = self.budgets.max_full_decode_bytes;
        let path = item.path;
        let spawned = std::thread::Builder::new()
            .name("copy-image".into())
            .spawn(move || {
                let report = |ok: bool| {
                    let _ = slint::invoke_from_event_loop(move || {
                        with_viewer(move |v| {
                            v.toast(if ok {
                                tr("Copied")
                            } else {
                                tr("Couldn't copy the image")
                            });
                        });
                    });
                };
                let Some(image) = decode_full(&path, max_bytes) else {
                    report(false);
                    return;
                };
                let (Ok(width), Ok(height)) =
                    (usize::try_from(image.width), usize::try_from(image.height))
                else {
                    report(false);
                    return;
                };
                clipboard.copy_image(
                    kinora_platform::clipboard::ClipImage {
                        width,
                        height,
                        rgba: image.pixels,
                    },
                    move |result| {
                        if let Err(err) = &result {
                            tracing::warn!(%err, "copy image failed");
                        }
                        report(result.is_ok());
                    },
                );
            });
        if let Err(err) = spawned {
            tracing::error!(%err, "could not start the copy");
        }
    }

    /// Set as desktop wallpaper (photos). Formats the desktop can't read, and rotated
    /// JPEGs, are converted to a JPEG first.
    pub fn set_wallpaper(&mut self) {
        let Some(item) = self.action_item() else {
            return;
        };
        if item.kind != MediaKind::Image {
            return;
        }
        let max_bytes = self.budgets.max_full_decode_bytes;
        let temp_dir = kinora_platform::paths::data_dir();
        run_off_ui(
            "wallpaper",
            move || wallpaper_job(&item.path, max_bytes, temp_dir),
            |v, result| match result {
                Ok(()) => v.toast(tr("Set as wallpaper")),
                Err(err) => {
                    tracing::warn!(%err, "wallpaper failed");
                    v.toast(tr("Couldn't set the wallpaper on this desktop"));
                }
            },
        );
    }

    /// Settings → "Set Kinora as default viewer…".
    pub fn make_default_viewer() {
        run_off_ui(
            "default-viewer",
            kinora_platform::default_app::make_default,
            |v, result| {
                use kinora_platform::default_app::DefaultOutcome;
                match result {
                    Ok(DefaultOutcome::Done) => v.toast(tr("Kinora now opens your photos")),
                    Ok(DefaultOutcome::SettingsOpened) => {
                        v.toast(tr("Choose Kinora in the Settings window that opened"));
                    }
                    Err(err) => {
                        tracing::warn!(%err, "default viewer failed");
                        v.toast(tr("Couldn't change the default viewer"));
                    }
                }
            },
        );
    }

    // ------------------------------------------------------------------ rename (F2)

    /// F2: the file name in the top bar becomes a text field, the name without its
    /// extension selected.
    pub fn start_rename(&mut self) {
        let (Some(ui), Some(item)) = (self.ui(), self.action_item()) else {
            return;
        };
        self.stop_slideshow();
        let select = i32::try_from(file_actions::stem_len(&item.name)).unwrap_or(0);
        ui.set_rename_text(item.name.as_str().into());
        ui.set_rename_select(select);
        ui.set_more_open(false);
        ui.set_renaming(true);
        self.actions.renaming = Some(item.path);
    }

    /// The rename field closed: Enter (`accepted`) or Esc / focus lost.
    pub fn finish_rename(&mut self, accepted: bool, new_name: &str) {
        let Some(from) = self.actions.renaming.take() else {
            return;
        };
        if let Some(ui) = self.ui() {
            ui.set_renaming(false);
            ui.invoke_focus_canvas();
        }
        let new_name = new_name.trim();
        let old_name = from.file_name().map(|n| n.to_string_lossy().into_owned());
        if !accepted || old_name.as_deref() == Some(new_name) {
            return;
        }
        if let Err(err) = file_actions::check_file_name(new_name, cfg!(windows)) {
            self.toast(&rename_error_text(err));
            return;
        }
        let to = from.with_file_name(new_name);
        // Case-only renames on case-insensitive file systems are fine: `to` is the same file.
        if to.exists() && !same_file(&from, &to) {
            self.toast(tr("A file with that name already exists"));
            return;
        }
        if let Err(err) = std::fs::rename(&from, &to) {
            tracing::warn!(%err, from = %from.display(), "rename failed");
            self.toast(tr("Couldn't rename the file"));
            return;
        }
        tracing::info!(from = %from.display(), to = %to.display(), "renamed");
        self.path_renamed(&from, &to);
    }

    /// Moves everything we know about `from` to `to` (list, caches, what is shown).
    fn path_renamed(&mut self, from: &Path, to: &Path) {
        let item = kinora_platform::folder::item_for(to).unwrap_or_else(|| MediaItem {
            path: to.to_path_buf(),
            name: to
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            kind: MediaKind::Image,
            size: 0,
            modified: None,
            taken: None,
        });
        self.folder.rename(from, item);
        if let Some(decoded) = self.cache.remove(&from.to_path_buf()) {
            let bytes = decoded.byte_size();
            self.cache
                .insert(to.to_path_buf(), decoded, bytes, &self.protected());
        }
        if let Some(error) = self.errors.remove(from) {
            self.errors.insert(to.to_path_buf(), error);
        }
        // A decode of the old name would land under the old name: ask again for the new one.
        self.pending.forget_where(|key| key.path == from);
        match &mut self.shown {
            Shown::Loading { path, .. }
            | Shown::Image { path, .. }
            | Shown::Error { path, .. }
            | Shown::Video { path }
                if path.as_path() == from =>
            {
                *path = to.to_path_buf();
            }
            _ => {}
        }
        if let (Some(old), Some(new)) = (from.to_str(), to.to_str()) {
            for recent in &mut self.settings.recent {
                if recent == old {
                    new.clone_into(recent);
                }
            }
        }
        self.sync_film();
        self.push_state();
        if matches!(self.shown, Shown::Loading { .. }) {
            self.preload();
        }
        self.refresh_info();
    }

    // ------------------------------------------------------------------ delete + undo

    /// Del: move the current item to the Trash (asking first if the setting says so).
    pub fn request_delete(&mut self) {
        let Some(item) = self.action_item() else {
            return;
        };
        if self.actions.busy {
            return;
        }
        self.stop_slideshow();
        if !self.settings.confirm_delete {
            self.delete_now();
            return;
        }
        self.pause_video();
        let name = item.name;
        self.show_dialog(
            super::edit::Dialog::Delete,
            &format!("{} \"{name}\" {}", tr("Move"), tr("to the Trash?")),
            if trash::can_undo() {
                tr("You can restore it from the Trash, or press Ctrl+Z right away.")
            } else {
                tr("You can restore it from the Trash.")
            },
            tr("Don't ask again"),
            "",
            tr("Move to Trash"),
        );
    }

    /// Opens the shared in-window dialog (`ConfirmDialog`).
    pub(super) fn show_dialog(
        &mut self,
        kind: super::edit::Dialog,
        title: &str,
        message: &str,
        check: &str,
        extra: &str,
        confirm: &str,
    ) {
        let Some(ui) = self.ui() else { return };
        ui.set_more_open(false);
        ui.set_open_with_open(false);
        ui.set_confirm_title(title.into());
        ui.set_confirm_message(message.into());
        ui.set_confirm_check(check.into());
        ui.set_confirm_extra(extra.into());
        ui.set_confirm_button(confirm.into());
        ui.set_confirm_open(true);
        self.dialog = Some(kind);
    }

    fn close_dialog(&mut self) -> Option<super::edit::Dialog> {
        if let Some(ui) = self.ui() {
            ui.set_confirm_open(false);
            ui.invoke_focus_canvas();
        }
        self.dialog.take()
    }

    /// The dialog's main button (`dont_ask`: its check box).
    pub fn dialog_confirmed(&mut self, dont_ask: bool) {
        use super::edit::Dialog;
        match self.close_dialog() {
            Some(Dialog::Delete) => self.confirm_delete(dont_ask),
            Some(Dialog::Overwrite) => self.confirm_overwrite(dont_ask),
            Some(Dialog::Unsaved { quit }) => {
                if let Some(edit) = self.edit.as_mut() {
                    edit.quit_after_save = quit;
                }
                self.save_edit(false);
            }
            None => {}
        }
    }

    /// The dialog's middle button ("Discard").
    pub fn dialog_extra(&mut self) {
        if let Some(super::edit::Dialog::Unsaved { quit }) = self.close_dialog() {
            self.leave_edit_now();
            if quit {
                let _ = slint::quit_event_loop();
            }
        }
    }

    /// Cancel / Esc.
    pub fn dialog_cancelled(&mut self) {
        let _ = self.close_dialog();
    }

    /// "Move to Trash" in the dialog (`dont_ask`: turn the confirmation off).
    fn confirm_delete(&mut self, dont_ask: bool) {
        if dont_ask {
            self.settings.confirm_delete = false;
            crate::settings_store::save(&self.settings_with_video());
        }
        self.delete_now();
    }

    fn delete_now(&mut self) {
        let Some(item) = self.action_item() else {
            return;
        };
        self.actions.busy = true;
        // mpv keeps the file open (Windows refuses to recycle an open file).
        if matches!(self.shown, Shown::Video { .. }) {
            self.video.leave();
        }
        let path = item.path.clone();
        run_off_ui(
            "trash",
            move || trash::trash(&path),
            move |v, result| v.on_trashed(item, result),
        );
    }

    fn on_trashed(&mut self, item: MediaItem, result: Result<Trashed, trash::TrashError>) {
        self.actions.busy = false;
        match result {
            Ok(trashed) => {
                self.forget(&item.path);
                self.folder.remove(&item.path);
                self.sync_film();
                self.show_current();
                self.actions.last_trashed = Some((trashed, item));
                let in_top_bar = self.ui().is_some_and(|ui| ui.get_backend_b());
                if trash::can_undo() && in_top_bar {
                    // Backend B shows toasts as text in the top bar (no button there).
                    self.toast_with_action(tr("Moved to Trash · Ctrl+Z to undo"), "", UNDO_TOAST);
                } else if trash::can_undo() {
                    self.toast_with_action(tr("Moved to Trash"), tr("Undo"), UNDO_TOAST);
                } else {
                    self.toast(tr("Moved to Trash"));
                }
            }
            Err(err) => {
                tracing::warn!(%err, path = %item.path.display(), "trash failed");
                self.toast(&match err {
                    trash::TrashError::NoTrash => {
                        tr("This drive has no Trash, so the file was kept").to_owned()
                    }
                    other => format!("{}: {other}", tr("Couldn't move to Trash")),
                });
                // A video was stopped for the trash attempt: show it again.
                self.show_current();
            }
        }
    }

    /// Ctrl+Z / Undo: put the last trashed item back and show it. `false` if there was
    /// nothing to undo.
    pub fn undo(&mut self) -> bool {
        if self.actions.busy || !trash::can_undo() {
            return false;
        }
        let Some((trashed, item)) = self.actions.last_trashed.take() else {
            return false;
        };
        if let Some(ui) = self.ui() {
            ui.set_toast(slint::SharedString::new());
            ui.set_toast_action(slint::SharedString::new());
        }
        self.actions.busy = true;
        run_off_ui(
            "restore",
            move || {
                let result = trash::restore(&trashed);
                (trashed, result)
            },
            move |v, (trashed, result)| {
                v.actions.busy = false;
                match result {
                    Ok(()) => {
                        let path = item.path.clone();
                        let fresh = kinora_platform::folder::item_for(&path).unwrap_or(item);
                        v.folder.insert(fresh);
                        if let Some(index) = v.folder.position_of(&path) {
                            let _ = v.folder.navigate(kinora_core::folder::Nav::To(index));
                        }
                        v.sync_film();
                        v.show_current();
                        v.toast(tr("Restored"));
                    }
                    Err(err) => {
                        tracing::warn!(%err, "restore failed");
                        v.actions.last_trashed = None;
                        drop(trashed);
                        v.toast(&format!("{}: {err}", tr("Couldn't restore")));
                    }
                }
            },
        );
        true
    }

    /// Drops cached pixels, errors, decodes on their way and the filmstrip thumbnail for
    /// `path` (it changed or went away).
    pub(super) fn forget(&mut self, path: &Path) {
        let _ = self.cache.remove(&path.to_path_buf());
        self.errors.remove(path);
        self.pending.forget_where(|key| key.path == path);
        self.film.forget(path);
        if self.rotated.as_ref().is_some_and(|(p, ..)| p == path) {
            self.rotated = None;
        }
    }

    /// Esc while a Phase 5 overlay is open. `true` if something was closed.
    pub fn escape_actions(&mut self) -> bool {
        let Some(ui) = self.ui() else { return false };
        if ui.get_confirm_open() {
            self.dialog_cancelled();
        } else if ui.get_open_with_open() {
            ui.set_open_with_open(false);
        } else if ui.get_renaming() {
            self.finish_rename(false, "");
        } else {
            return false;
        }
        true
    }

    // ------------------------------------------------------------------ folder watching

    /// Starts watching `dir` (replacing any previous watch).
    pub(super) fn watch_folder(&mut self, dir: &Path) {
        if self
            .actions
            .watcher
            .as_ref()
            .is_some_and(|w| w.folder() == dir)
        {
            return;
        }
        self.actions.watch_generation += 1;
        let generation = self.actions.watch_generation;
        let started = FolderWatcher::start(dir, move |change| {
            let _ = slint::invoke_from_event_loop(move || {
                with_viewer(move |v| v.on_folder_change(generation, change));
            });
        });
        self.actions.watcher = match started {
            Ok(w) => Some(w),
            Err(err) => {
                tracing::info!(%err, dir = %dir.display(), "folder not watched");
                None
            }
        };
    }

    fn on_folder_change(&mut self, generation: u64, change: Change) {
        if generation != self.actions.watch_generation {
            return;
        }
        let paths = match change {
            Change::Paths(paths) => paths,
            Change::Rescan => {
                if let Some(dir) = self
                    .actions
                    .watcher
                    .as_ref()
                    .map(|w| w.folder().to_path_buf())
                {
                    let current = self.folder.current().map(|i| i.path.clone());
                    tracing::info!("folder changed a lot: rescanning");
                    self.scan_folder(dir, current);
                }
                return;
            }
        };
        let current = self.folder.current().map(|i| i.path.clone());
        let mut current_changed = false;
        let mut list_changed = false;
        for path in paths {
            let listed = self.folder.position_of(&path).is_some();
            match kinora_platform::folder::item_for(&path).filter(|_| path.is_file()) {
                Some(item) => {
                    let hidden = item.name.starts_with('.');
                    if !listed && !hidden {
                        self.folder.insert(item);
                        list_changed = true;
                    } else if listed {
                        // Modified (e.g. saved by another editor): decode it again.
                        self.forget(&path);
                        current_changed |= current.as_ref() == Some(&path);
                    }
                }
                None if listed => {
                    if self.actions.renaming.as_ref() == Some(&path) {
                        self.finish_rename(false, "");
                    }
                    self.forget(&path);
                    self.folder.remove(&path);
                    list_changed = true;
                    current_changed |= current.as_ref() == Some(&path);
                }
                None => {}
            }
        }
        if list_changed {
            tracing::debug!(count = self.folder.len(), "folder list updated");
            self.sync_film();
        }
        if current_changed {
            self.show_current();
        } else if list_changed {
            self.push_state();
            self.preload();
        }
    }
}

/// `a` and `b` name the same file (a case-only rename on a case-insensitive file system).
///
/// Comparing the lower-cased names (as before) was wrong on case-sensitive file systems
/// (Linux): renaming `photo.jpg` to `Photo.jpg` next to a *different* `Photo.jpg`
/// overwrote that photo without asking (QA APP-03). Unix compares device + inode; Windows
/// keeps the name comparison (NTFS is case-insensitive unless a folder opts out).
fn same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        match (std::fs::metadata(a), std::fs::metadata(b)) {
            (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    }
}

fn rename_error_text(err: NameError) -> String {
    match err {
        NameError::BadCharacter(c) => format!("{} {c}", tr("The name can't contain")),
        other => other.to_string(),
    }
}

/// Full-resolution decode for Copy and wallpaper (orientation applied).
fn decode_full(path: &Path, max_bytes: u64) -> Option<kinora_decode::RgbaImage> {
    let bytes = std::fs::read(path).ok()?;
    let extension = path.extension().and_then(|e| e.to_str());
    kinora_decode::decode(
        &kinora_decode::Request::new(&bytes)
            .extension(extension)
            .max_bytes(max_bytes)
            .animation(false),
    )
    .map(|d| d.image)
    .ok()
}

/// Sets the wallpaper, converting to JPEG when the desktop can't use the file directly.
fn wallpaper_job(path: &Path, max_bytes: u64, temp_dir: Option<PathBuf>) -> Result<(), String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let direct =
        kinora_platform::shell::WALLPAPER_FORMATS.contains(&ext.as_str()) && !needs_rotation(path);
    if direct {
        return kinora_platform::shell::set_wallpaper(path)
            .map(|_| ())
            .map_err(|e| e.to_string());
    }
    let image = decode_full(path, max_bytes).ok_or("could not decode the photo")?;
    let jpeg = crate::encode::jpeg(&image, 92).map_err(|e| e.to_string())?;
    let dir = temp_dir.ok_or("no data folder")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let temp = dir.join("wallpaper-source.jpg");
    kinora_platform::fs::atomic_write(&temp, &jpeg).map_err(|e| e.to_string())?;
    let result = kinora_platform::shell::set_wallpaper(&temp)
        .map(|_| ())
        .map_err(|e| e.to_string());
    let _ = std::fs::remove_file(&temp);
    result
}

/// A JPEG whose EXIF orientation isn't "normal" (desktops may ignore the tag).
fn needs_rotation(path: &Path) -> bool {
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    let mut head = Vec::new();
    let _ = std::io::Read::read_to_end(&mut std::io::Read::take(file, 256 * 1024), &mut head);
    kinora_decode::read_exif_summary(&head).orientation != kinora_decode::Orientation::Normal
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mime_for_menu() {
        assert_eq!(mime_of(Path::new("/a/b.JPG")), "image/jpeg");
        assert_eq!(mime_of(Path::new("/a/b")), "application/octet-stream");
    }

    #[test]
    fn rename_errors_are_plain_words() {
        assert_eq!(
            rename_error_text(NameError::BadCharacter('/')),
            "The name can't contain /"
        );
        assert_eq!(
            rename_error_text(NameError::Empty),
            "The name can't be empty."
        );
    }

    #[cfg(unix)]
    #[test]
    fn names_differing_in_case_are_different_files_on_linux() {
        let dir = std::env::temp_dir().join(format!("kinora-same-file-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (lower, upper) = (dir.join("photo.jpg"), dir.join("Photo.jpg"));
        std::fs::write(&lower, b"red").unwrap();
        std::fs::write(&upper, b"blue").unwrap();
        // ext4/tmpfs are case-sensitive: two files, the rename must be refused.
        assert!(!same_file(&lower, &upper));
        assert!(same_file(&lower, &lower));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plain_jpeg_needs_no_rotation() {
        assert!(!needs_rotation(Path::new("/nonexistent.jpg")));
    }

    #[test]
    fn chrome_strings_exist() {
        // The menu labels go through `tr` like every other string.
        assert_eq!(crate::chrome::tr("Undo"), "Undo");
    }
}
