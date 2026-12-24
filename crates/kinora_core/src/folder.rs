//! The list of media files in one folder, and moving through it.
//!
//! In C# terms this is a small view-model class: it owns a sorted `List<MediaItem>` and
//! the index of the current item. It does **no I/O**; the platform crate scans the folder
//! and feeds items in, so everything here is unit-testable.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::media::MediaKind;
use crate::natural_sort::natural_cmp;

/// One file in the folder list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaItem {
    /// Full path.
    pub path: PathBuf,
    /// File name (what the user sees and what name sorting uses).
    pub name: String,
    /// Image or video.
    pub kind: MediaKind,
    /// Size in bytes (0 when unknown).
    pub size: u64,
    /// Last modification time, if the file system reported one.
    pub modified: Option<SystemTime>,
    /// EXIF "date taken", filled in lazily in the background (may stay `None`).
    pub taken: Option<SystemTime>,
}

impl MediaItem {
    /// Lowercase extension without the dot ("" when there is none).
    #[must_use]
    pub fn extension(&self) -> String {
        extension_of(&self.name).to_ascii_lowercase()
    }
}

/// The extension of a file name as written ("" when there is none), without allocating.
/// Same rules as `Path::extension` for a bare file name (a leading dot alone is not an
/// extension), but without parsing path components on every sort comparison.
fn extension_of(name: &str) -> &str {
    match name.rfind('.') {
        None | Some(0) => "",
        Some(dot) => name.get(dot + 1..).unwrap_or_default(),
    }
}

/// Same order as comparing the two `to_ascii_lowercase()` strings, without allocating:
/// the sort calls this O(n log n) times.
fn cmp_ignore_ascii_case(a: &str, b: &str) -> Ordering {
    a.bytes()
        .map(|c| c.to_ascii_lowercase())
        .cmp(b.bytes().map(|c| c.to_ascii_lowercase()))
}

/// What the list is sorted by (brief §5.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SortKey {
    /// Natural sort by file name (default, like the file manager).
    #[default]
    Name,
    /// Date modified.
    Modified,
    /// EXIF date taken, falling back to date modified.
    Taken,
    /// File size.
    Size,
    /// File type (extension), then name.
    Type,
}

/// Sort key plus direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SortOrder {
    /// What to sort by.
    pub key: SortKey,
    /// `true` = Z→A / newest first / largest first.
    pub descending: bool,
}

impl SortOrder {
    /// Compares two items. Ties always fall back to the natural name order so the list is
    /// deterministic.
    #[must_use]
    pub fn compare(self, a: &MediaItem, b: &MediaItem) -> Ordering {
        let by_name = || natural_cmp(&a.name, &b.name);
        let primary = match self.key {
            SortKey::Name => Ordering::Equal,
            SortKey::Modified => a.modified.cmp(&b.modified),
            SortKey::Taken => a.taken.or(a.modified).cmp(&b.taken.or(b.modified)),
            SortKey::Size => a.size.cmp(&b.size),
            SortKey::Type => cmp_ignore_ascii_case(extension_of(&a.name), extension_of(&b.name)),
        };
        let ord = primary.then_with(by_name);
        if self.descending { ord.reverse() } else { ord }
    }
}

/// A navigation request from keyboard, mouse, buttons or the filmstrip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nav {
    /// Next item (Right, Page Down, mouse forward…).
    Next,
    /// Previous item.
    Previous,
    /// First item (Home).
    First,
    /// Last item (End).
    Last,
    /// A specific index (filmstrip click).
    To(usize),
}

/// What a navigation request did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavOutcome {
    /// The current item changed.
    Moved,
    /// Already at the first/last item and wrap-around is off: show the "end of folder" hint.
    AtEnd,
    /// Nothing to do (empty list, or already there).
    Unchanged,
}

/// Which way the user is moving; drives direction-aware preloading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Direction {
    /// Towards higher indexes.
    #[default]
    Forward,
    /// Towards lower indexes.
    Backward,
}

/// The sorted folder list plus the current position.
#[derive(Debug, Clone, Default)]
pub struct FolderModel {
    items: Vec<MediaItem>,
    current: Option<usize>,
    order: SortOrder,
    wrap: bool,
    direction: Direction,
}

impl FolderModel {
    /// Builds a model from unsorted items and makes `current` (if present) the current item.
    #[must_use]
    pub fn new(mut items: Vec<MediaItem>, order: SortOrder, current: Option<&Path>) -> Self {
        items.sort_by(|a, b| order.compare(a, b));
        let current_index = current
            .and_then(|path| items.iter().position(|item| item.path == path))
            .or(if items.is_empty() { None } else { Some(0) });
        Self {
            items,
            current: current_index,
            order,
            wrap: false,
            direction: Direction::Forward,
        }
    }

    /// A model with just one file, shown while the rest of the folder is still being scanned.
    #[must_use]
    pub fn single(item: MediaItem) -> Self {
        Self::new(vec![item], SortOrder::default(), None)
    }

    /// Turns wrap-around at the ends on or off.
    pub fn set_wrap(&mut self, wrap: bool) {
        self.wrap = wrap;
    }

    /// All items in display order.
    #[must_use]
    pub fn items(&self) -> &[MediaItem] {
        &self.items
    }

    /// Number of items.
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// `true` when the folder has no media files.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Index of the current item.
    #[must_use]
    pub fn current_index(&self) -> Option<usize> {
        self.current
    }

    /// The current item.
    #[must_use]
    pub fn current(&self) -> Option<&MediaItem> {
        self.current.and_then(|i| self.items.get(i))
    }

    /// The direction of the last move.
    #[must_use]
    pub fn direction(&self) -> Direction {
        self.direction
    }

    /// The current sort order.
    #[must_use]
    pub fn order(&self) -> SortOrder {
        self.order
    }

    /// "12 / 240" style counter (1-based), or `None` when empty.
    #[must_use]
    pub fn position_label(&self) -> Option<String> {
        self.current
            .map(|i| format!("{} / {}", i.saturating_add(1), self.items.len()))
    }

    /// Moves according to `nav`.
    pub fn navigate(&mut self, nav: Nav) -> NavOutcome {
        let Some(current) = self.current else {
            return NavOutcome::Unchanged;
        };
        let last = self.items.len().saturating_sub(1);
        let target = match nav {
            Nav::Next if current < last => Some(current + 1),
            Nav::Next if self.wrap && last > 0 => Some(0),
            Nav::Previous if current > 0 => Some(current - 1),
            Nav::Previous if self.wrap && last > 0 => Some(last),
            Nav::Next | Nav::Previous => None,
            Nav::First => Some(0),
            Nav::Last => Some(last),
            Nav::To(index) if index <= last => Some(index),
            Nav::To(_) => return NavOutcome::Unchanged,
        };
        match target {
            None if last == 0 => NavOutcome::Unchanged,
            None => NavOutcome::AtEnd,
            Some(t) if t == current => NavOutcome::Unchanged,
            Some(t) => {
                self.direction = match nav {
                    Nav::Previous | Nav::First => Direction::Backward,
                    Nav::To(_) if t < current => Direction::Backward,
                    Nav::Next | Nav::Last | Nav::To(_) => Direction::Forward,
                };
                self.current = Some(t);
                NavOutcome::Moved
            }
        }
    }

    /// Re-sorts, keeping the same current file.
    pub fn set_order(&mut self, order: SortOrder) {
        let current = self.current().map(|item| item.path.clone());
        self.order = order;
        self.items.sort_by(|a, b| order.compare(a, b));
        self.current = current.and_then(|p| self.position_of(&p));
    }

    /// Replaces the whole list (e.g. after the folder scan finished), keeping the current
    /// file if it is still there.
    pub fn replace_items(&mut self, mut items: Vec<MediaItem>) {
        let current = self.current().map(|item| item.path.clone());
        let order = self.order;
        items.sort_by(|a, b| order.compare(a, b));
        let old_index = self.current;
        self.items = items;
        self.current = current
            .and_then(|p| self.position_of(&p))
            .or_else(|| self.clamped(old_index));
    }

    /// A file appeared (live folder update). Keeps the current file.
    pub fn insert(&mut self, item: MediaItem) {
        if self.position_of(&item.path).is_some() {
            return;
        }
        let order = self.order;
        let at = self
            .items
            .partition_point(|existing| order.compare(existing, &item) == Ordering::Less);
        self.items.insert(at, item);
        match self.current {
            Some(c) if at <= c => self.current = Some(c + 1),
            None => self.current = Some(0),
            Some(_) => {}
        }
    }

    /// A file disappeared. If it was the current one, the item that took its place (or the
    /// new last item) becomes current. Returns `true` if something was removed.
    pub fn remove(&mut self, path: &Path) -> bool {
        let mut removed = false;
        // A loop, not one removal: a caller-supplied list may name a file twice, and a
        // leftover copy would be a ghost of a deleted file (CORE-02). Scans never do, so
        // this costs nothing in practice.
        while let Some(at) = self.position_of(path) {
            self.items.remove(at);
            self.current = match self.current {
                Some(c) if at < c => Some(c - 1),
                other => self.clamped(other),
            };
            removed = true;
        }
        removed
    }

    /// A file was renamed. Keeps it current if it was current.
    pub fn rename(&mut self, from: &Path, to: MediaItem) {
        let was_current = self.current().is_some_and(|item| item.path == from);
        self.remove(from);
        let new_path = to.path.clone();
        self.insert(to);
        if was_current {
            self.current = self.position_of(&new_path);
        }
    }

    /// Index of `path`, if listed.
    #[must_use]
    pub fn position_of(&self, path: &Path) -> Option<usize> {
        self.items.iter().position(|item| item.path == path)
    }

    fn clamped(&self, index: Option<usize>) -> Option<usize> {
        if self.items.is_empty() {
            None
        } else {
            Some(index.unwrap_or(0).min(self.items.len() - 1))
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::time::Duration;

    pub(crate) fn item(name: &str) -> MediaItem {
        MediaItem {
            path: PathBuf::from("/photos").join(name),
            name: name.to_owned(),
            kind: MediaKind::Image,
            size: 0,
            modified: None,
            taken: None,
        }
    }

    fn names(model: &FolderModel) -> Vec<&str> {
        model.items().iter().map(|i| i.name.as_str()).collect()
    }

    fn model(names: &[&str], current: &str) -> FolderModel {
        let items = names.iter().map(|n| item(n)).collect();
        FolderModel::new(
            items,
            SortOrder::default(),
            Some(&PathBuf::from("/photos").join(current)),
        )
    }

    #[test]
    fn sorts_naturally_and_finds_current() {
        let m = model(&["b10.jpg", "b2.jpg", "a.png"], "b2.jpg");
        assert_eq!(names(&m), ["a.png", "b2.jpg", "b10.jpg"]);
        assert_eq!(m.current_index(), Some(1));
        assert_eq!(m.position_label().as_deref(), Some("2 / 3"));
    }

    #[test]
    fn stops_at_the_ends_without_wrap() {
        let mut m = model(&["1.jpg", "2.jpg"], "2.jpg");
        assert_eq!(m.navigate(Nav::Next), NavOutcome::AtEnd);
        assert_eq!(m.navigate(Nav::Previous), NavOutcome::Moved);
        assert_eq!(m.navigate(Nav::Previous), NavOutcome::AtEnd);
        assert_eq!(m.current_index(), Some(0));
    }

    #[test]
    fn wraps_when_enabled() {
        let mut m = model(&["1.jpg", "2.jpg", "3.jpg"], "3.jpg");
        m.set_wrap(true);
        assert_eq!(m.navigate(Nav::Next), NavOutcome::Moved);
        assert_eq!(m.current_index(), Some(0));
        assert_eq!(m.navigate(Nav::Previous), NavOutcome::Moved);
        assert_eq!(m.current_index(), Some(2));
        assert_eq!(m.direction(), Direction::Backward);
    }

    #[test]
    fn single_item_never_reports_end() {
        let mut m = model(&["1.jpg"], "1.jpg");
        m.set_wrap(true);
        assert_eq!(m.navigate(Nav::Next), NavOutcome::Unchanged);
        m.set_wrap(false);
        assert_eq!(m.navigate(Nav::Previous), NavOutcome::Unchanged);
    }

    #[test]
    fn empty_model_is_inert() {
        let mut m = FolderModel::default();
        assert_eq!(m.navigate(Nav::Next), NavOutcome::Unchanged);
        assert_eq!(m.position_label(), None);
        assert!(!m.remove(Path::new("/x")));
    }

    #[test]
    fn home_end_and_jump() {
        let mut m = model(&["1.jpg", "2.jpg", "3.jpg"], "2.jpg");
        assert_eq!(m.navigate(Nav::Last), NavOutcome::Moved);
        assert_eq!(m.current_index(), Some(2));
        assert_eq!(m.navigate(Nav::First), NavOutcome::Moved);
        assert_eq!(m.navigate(Nav::First), NavOutcome::Unchanged);
        assert_eq!(m.navigate(Nav::To(9)), NavOutcome::Unchanged);
        assert_eq!(m.navigate(Nav::To(2)), NavOutcome::Moved);
        assert_eq!(m.direction(), Direction::Forward);
    }

    #[test]
    fn live_updates_keep_position() {
        let mut m = model(&["b.jpg", "d.jpg"], "d.jpg");
        m.insert(item("a.jpg"));
        assert_eq!(m.current().map(|i| i.name.as_str()), Some("d.jpg"));
        m.insert(item("e.jpg"));
        m.insert(item("e.jpg")); // duplicate ignored
        assert_eq!(names(&m), ["a.jpg", "b.jpg", "d.jpg", "e.jpg"]);
        assert!(m.remove(&PathBuf::from("/photos/a.jpg")));
        assert_eq!(m.current().map(|i| i.name.as_str()), Some("d.jpg"));
    }

    #[test]
    fn removing_current_moves_to_neighbour() {
        let mut m = model(&["a.jpg", "b.jpg", "c.jpg"], "c.jpg");
        assert!(m.remove(&PathBuf::from("/photos/c.jpg")));
        assert_eq!(m.current().map(|i| i.name.as_str()), Some("b.jpg"));
        let mut m = model(&["a.jpg", "b.jpg", "c.jpg"], "b.jpg");
        m.remove(&PathBuf::from("/photos/b.jpg"));
        assert_eq!(m.current().map(|i| i.name.as_str()), Some("c.jpg"));
        m.remove(&PathBuf::from("/photos/a.jpg"));
        m.remove(&PathBuf::from("/photos/c.jpg"));
        assert_eq!(m.current_index(), None);
    }

    #[test]
    fn rename_keeps_current_and_resorts() {
        let mut m = model(&["a.jpg", "b.jpg", "c.jpg"], "a.jpg");
        m.rename(&PathBuf::from("/photos/a.jpg"), item("z.jpg"));
        assert_eq!(names(&m), ["b.jpg", "c.jpg", "z.jpg"]);
        assert_eq!(m.current().map(|i| i.name.as_str()), Some("z.jpg"));
    }

    #[test]
    fn sort_orders() {
        let mut a = item("a.png");
        a.size = 30;
        a.modified = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(300));
        let mut b = item("b.jpg");
        b.size = 10;
        b.modified = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(100));
        b.taken = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(500));
        let mut c = item("c.gif");
        c.size = 20;
        c.modified = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(200));
        let mut m = FolderModel::new(
            vec![a, b, c],
            SortOrder::default(),
            Some(Path::new("/photos/c.gif")),
        );
        let by = |key, descending| SortOrder { key, descending };
        m.set_order(by(SortKey::Size, false));
        assert_eq!(names(&m), ["b.jpg", "c.gif", "a.png"]);
        m.set_order(by(SortKey::Modified, true));
        assert_eq!(names(&m), ["a.png", "c.gif", "b.jpg"]);
        m.set_order(by(SortKey::Taken, false));
        assert_eq!(names(&m), ["c.gif", "a.png", "b.jpg"]);
        m.set_order(by(SortKey::Type, false));
        assert_eq!(names(&m), ["c.gif", "b.jpg", "a.png"]);
        assert_eq!(m.current().map(|i| i.name.as_str()), Some("c.gif"));
    }

    #[test]
    fn replace_items_keeps_current_or_clamps() {
        let mut m = FolderModel::single(item("b.jpg"));
        m.replace_items(vec![item("c.jpg"), item("b.jpg"), item("a.jpg")]);
        assert_eq!(m.current_index(), Some(1));
        m.replace_items(vec![item("a.jpg")]);
        assert_eq!(m.current_index(), Some(0));
    }

    proptest::proptest! {
        #[test]
        fn extension_matches_path_rules(name in "[a.]{0,4}|\\PC{0,12}") {
            proptest::prop_assume!(!name.contains(['/', '\\']));
            let expected = Path::new(&name).extension().and_then(|e| e.to_str()).unwrap_or_default();
            proptest::prop_assert_eq!(extension_of(&name), expected);
        }
    }

    #[derive(Debug, Clone)]
    enum Op {
        Insert(u8),
        Remove(u8),
        Rename(u8, u8),
        Nav(u8, usize),
        Sort(u8, bool),
        Replace(Vec<u8>),
        Wrap(bool),
    }

    fn op() -> impl proptest::strategy::Strategy<Value = Op> {
        use proptest::prelude::*;
        prop_oneof![
            any::<u8>().prop_map(Op::Insert),
            any::<u8>().prop_map(Op::Remove),
            (any::<u8>(), any::<u8>()).prop_map(|(a, b)| Op::Rename(a, b)),
            (0u8..5, 0usize..300).prop_map(|(k, i)| Op::Nav(k, i)),
            (0u8..5, any::<bool>()).prop_map(|(k, d)| Op::Sort(k, d)),
            proptest::collection::vec(any::<u8>(), 0..20).prop_map(Op::Replace),
            any::<bool>().prop_map(Op::Wrap),
        ]
    }

    fn numbered(n: u8) -> MediaItem {
        let mut it = item(&format!(
            "f{}.{}",
            n % 37,
            ["jpg", "PNG", "mkv"][usize::from(n % 3)]
        ));
        it.size = u64::from(n % 7);
        it.modified = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(u64::from(n % 5)));
        it
    }

    proptest::proptest! {
        /// Any sequence of live updates and navigation keeps the model consistent: the list
        /// stays sorted and duplicate-free, and `current` is valid exactly when non-empty.
        #[test]
        fn random_operations_keep_invariants(
            start in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..20),
            ops in proptest::collection::vec(op(), 0..60),
        ) {
            let mut m = FolderModel::new(start.iter().map(|n| numbered(*n)).collect(), SortOrder::default(), None);
            for op in ops {
                match op {
                    Op::Insert(n) => m.insert(numbered(n)),
                    Op::Remove(n) => {
                        m.remove(&numbered(n).path);
                        proptest::prop_assert_eq!(m.position_of(&numbered(n).path), None, "ghost entry");
                    }
                    Op::Rename(a, b) => {
                        let was = m.current().map(|i| i.path.clone());
                        let from = numbered(a).path;
                        let listed = m.position_of(&from).is_some();
                        m.rename(&from, numbered(b));
                        if listed && was.as_ref() == Some(&from) {
                            proptest::prop_assert_eq!(m.current().map(|i| i.path.clone()), Some(numbered(b).path));
                        }
                    }
                    Op::Nav(k, i) => {
                        let nav = [Nav::Next, Nav::Previous, Nav::First, Nav::Last, Nav::To(i)][usize::from(k)];
                        m.navigate(nav);
                    }
                    Op::Sort(k, descending) => {
                        let key = [SortKey::Name, SortKey::Modified, SortKey::Taken, SortKey::Size, SortKey::Type][usize::from(k)];
                        let before = m.current().map(|i| i.path.clone());
                        m.set_order(SortOrder { key, descending });
                        proptest::prop_assert_eq!(m.current().map(|i| i.path.clone()), before);
                    }
                    Op::Replace(ns) => m.replace_items(ns.iter().map(|n| numbered(*n)).collect()),
                    Op::Wrap(w) => m.set_wrap(w),
                }
                proptest::prop_assert_eq!(m.current_index().is_some(), !m.is_empty());
                proptest::prop_assert!(m.current_index().is_none_or(|c| c < m.len()));
                let order = m.order();
                proptest::prop_assert!(m.items().windows(2).all(|w| order.compare(&w[0], &w[1]) != Ordering::Greater));
            }
        }
    }
}
