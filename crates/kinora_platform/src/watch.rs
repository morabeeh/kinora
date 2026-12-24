//! Live folder watching (brief §12 Phase 5): files added, removed or renamed in the open
//! folder show up in the list without a rescan.
//!
//! Uses the `notify` crate (inotify on Linux, `ReadDirectoryChangesW` on Windows, `FSEvents`
//! on macOS). Events are coalesced: after the first one we wait until the folder has been
//! quiet for [`QUIET`] (a camera import or a copy of 500 files is one update, not 500),
//! then report the set of paths that changed. The receiver decides per path whether it
//! exists now, which is simpler and more robust than interpreting every event kind
//! (C#: like `FileSystemWatcher` plus a debounce timer).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use notify::Watcher as _;

/// How long the folder must stay quiet before changes are reported.
pub const QUIET: Duration = Duration::from_millis(250);

/// Above this many changed paths in one batch the receiver should rescan instead.
pub const RESCAN_ABOVE: usize = 2000;

/// What changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// These paths (directly in the folder) were created, removed, renamed or modified.
    Paths(Vec<PathBuf>),
    /// Too much happened (or the OS dropped events): rescan the folder.
    Rescan,
}

/// Watches one folder (not its sub-folders) until dropped.
pub struct FolderWatcher {
    // Dropping the notify watcher stops the OS watch and closes the channel, which ends
    // the debounce thread.
    _watcher: notify::RecommendedWatcher,
    folder: PathBuf,
}

impl std::fmt::Debug for FolderWatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FolderWatcher")
            .field("folder", &self.folder)
            .finish_non_exhaustive()
    }
}

impl FolderWatcher {
    /// Starts watching `folder`; `on_change` runs on a helper thread.
    ///
    /// # Errors
    /// The OS refused the watch (e.g. the inotify watch limit, or a network share).
    pub fn start(
        folder: &Path,
        on_change: impl Fn(Change) + Send + 'static,
    ) -> notify::Result<Self> {
        let (tx, rx) = mpsc::channel::<notify::Result<notify::Event>>();
        let mut watcher = notify::recommended_watcher(tx)?;
        watcher.watch(folder, notify::RecursiveMode::NonRecursive)?;
        let dir = folder.to_path_buf();
        std::thread::Builder::new()
            .name("folder-watch".into())
            .spawn(move || debounce(&rx, &dir, &on_change))
            .map_err(notify::Error::io)?;
        Ok(Self {
            _watcher: watcher,
            folder: folder.to_path_buf(),
        })
    }

    /// The folder being watched.
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }
}

fn debounce(
    rx: &mpsc::Receiver<notify::Result<notify::Event>>,
    folder: &Path,
    on_change: &impl Fn(Change),
) {
    // Blocks until the first event; `Err` means the watcher was dropped.
    while let Ok(first) = rx.recv() {
        let mut paths = BTreeSet::new();
        let mut rescan = false;
        let mut take = |event: notify::Result<notify::Event>| match event {
            Ok(event) if !changes_content(&event) => {}
            Ok(event) => {
                rescan |= event.need_rescan();
                // Only direct children: a non-recursive watch can still report the folder.
                paths.extend(
                    event
                        .paths
                        .into_iter()
                        .filter(|p| p.parent() == Some(folder)),
                );
            }
            Err(_) => rescan = true,
        };
        take(first);
        loop {
            match rx.recv_timeout(QUIET) {
                Ok(event) => take(event),
                Err(mpsc::RecvTimeoutError::Timeout) => break,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
        if rescan || paths.len() > RESCAN_ABOVE {
            on_change(Change::Rescan);
        } else if !paths.is_empty() {
            on_change(Change::Paths(paths.into_iter().collect()));
        }
    }
}

/// Whether an event can mean the file list or a file's pixels changed.
///
/// Reads are not changes: notify 8 reports `open` and `close after reading` (inotify
/// `IN_OPEN`, `IN_CLOSE_NOWRITE`) as [`EventKind::Access`], and Kinora reads every file it
/// shows. Passing those on made each decode report its own file as "modified", which the
/// viewer answered with a new decode: a loop every [`QUIET`] (docs/qa/REPORT.md,
/// PLAT-WATCH-LOOP). `close after writing` stays: an editor that saves in place ends with it.
fn changes_content(event: &notify::Event) -> bool {
    use notify::EventKind;
    use notify::event::{AccessKind, AccessMode};
    match event.kind {
        EventKind::Access(AccessKind::Close(AccessMode::Write)) => true,
        EventKind::Access(_) => false,
        _ => true,
    }
}

// macOS FSEvents batches on its own schedule; checked by hand there (v1.1).
#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    use super::*;

    #[test]
    fn reports_created_renamed_and_removed_files_in_one_batch_each() {
        let dir = std::env::temp_dir().join(format!("kinora-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let dir = dir.canonicalize().unwrap();
        let (tx, rx) = mpsc::channel();
        let watcher = FolderWatcher::start(&dir, move |c| {
            let _ = tx.send(c);
        })
        .unwrap();
        assert_eq!(watcher.folder(), dir);
        let a = dir.join("a.jpg");
        let b = dir.join("b.jpg");
        std::fs::write(&a, b"1").unwrap();
        std::fs::write(dir.join("sub").join("ignored.jpg"), b"1").unwrap();
        std::fs::rename(&a, &b).unwrap();
        let wait = Duration::from_secs(5);
        let Change::Paths(paths) = rx.recv_timeout(wait).unwrap() else {
            panic!("expected paths");
        };
        assert!(paths.contains(&a) && paths.contains(&b), "{paths:?}");
        assert!(!paths.iter().any(|p| p.ends_with("ignored.jpg")));
        std::fs::remove_file(&b).unwrap();
        let Change::Paths(paths) = rx.recv_timeout(wait).unwrap() else {
            panic!("expected paths");
        };
        assert_eq!(paths, [b]);
        drop(watcher);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reading_a_file_is_not_a_change_but_writing_it_is() {
        let dir = std::env::temp_dir().join(format!("kinora-watch-read-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let file = dir.join("photo.jpg");
        std::fs::write(&file, b"pixels").unwrap();
        let (tx, rx) = mpsc::channel();
        let watcher = FolderWatcher::start(&dir, move |c| {
            let _ = tx.send(c);
        })
        .unwrap();
        // What the viewer does when it shows a file: open, read, close (three times).
        for _ in 0..3 {
            assert_eq!(std::fs::read(&file).unwrap(), b"pixels");
        }
        assert!(
            rx.recv_timeout(QUIET * 4).is_err(),
            "reading the file was reported as a change"
        );
        std::fs::write(&file, b"edited").unwrap();
        let Change::Paths(paths) = rx.recv_timeout(Duration::from_secs(5)).unwrap() else {
            panic!("expected paths");
        };
        assert_eq!(paths, [file]);
        drop(watcher);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn access_events_are_filtered_except_close_after_write() {
        use notify::event::{AccessKind, AccessMode, CreateKind, ModifyKind};
        use notify::{Event, EventKind};
        let kind = |k| Event::new(k);
        assert!(!changes_content(&kind(EventKind::Access(
            AccessKind::Open(AccessMode::Any)
        ))));
        assert!(!changes_content(&kind(EventKind::Access(
            AccessKind::Close(AccessMode::Read)
        ))));
        assert!(!changes_content(&kind(EventKind::Access(AccessKind::Read))));
        assert!(changes_content(&kind(EventKind::Access(
            AccessKind::Close(AccessMode::Write)
        ))));
        assert!(changes_content(&kind(EventKind::Modify(ModifyKind::Any))));
        assert!(changes_content(&kind(EventKind::Create(CreateKind::File))));
        assert!(changes_content(&kind(EventKind::Any)));
    }
}
