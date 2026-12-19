use std::cell::OnceCell;
use std::ffi::OsString;
use std::fs::{FileType, Metadata};
use std::path::{Path, PathBuf};

use lscolors::{Colorable, LsColors, Style};

use crate::config::Config;
use crate::filesystem::strip_current_dir;

#[derive(Debug)]
enum DirEntryInner {
    Normal(ignore::DirEntry),
    // Broken symlinks reach us as walk errors rather than entries, so we carry
    // over the depth the walker recorded on the error.
    BrokenSymlink { path: PathBuf, depth: Option<usize> },
}

#[derive(Debug)]
pub struct DirEntry {
    inner: DirEntryInner,
    metadata: OnceCell<Option<Metadata>>,
    style: OnceCell<Option<Style>>,
}

impl DirEntry {
    #[inline]
    pub fn normal(e: ignore::DirEntry) -> Self {
        Self {
            inner: DirEntryInner::Normal(e),
            metadata: OnceCell::new(),
            style: OnceCell::new(),
        }
    }

    pub fn broken_symlink(path: PathBuf, depth: Option<usize>) -> Self {
        Self {
            inner: DirEntryInner::BrokenSymlink { path, depth },
            metadata: OnceCell::new(),
            style: OnceCell::new(),
        }
    }

    pub fn path(&self) -> &Path {
        match &self.inner {
            DirEntryInner::Normal(e) => e.path(),
            DirEntryInner::BrokenSymlink { path, .. } => path.as_path(),
        }
    }

    pub fn into_path(self) -> PathBuf {
        match self.inner {
            DirEntryInner::Normal(e) => e.into_path(),
            DirEntryInner::BrokenSymlink { path, .. } => path,
        }
    }

    /// Returns the path as it should be presented to the user.
    /// When stripping `./` would leave the path starting with `-`, keep the original
    /// (with `./`) so downstream tools don't interpret it as an option.
    pub fn stripped_path(&self, config: &Config) -> &Path {
        let path = self.path();
        if config.strip_cwd_prefix {
            let stripped = strip_current_dir(path);
            if starts_with_dash(stripped) {
                path
            } else {
                stripped
            }
        } else {
            path
        }
    }

    /// Returns the path as it should be presented to the user.
    pub fn into_stripped_path(self, config: &Config) -> PathBuf {
        if config.strip_cwd_prefix {
            self.stripped_path(config).to_path_buf()
        } else {
            self.into_path()
        }
    }

    pub fn file_type(&self) -> Option<FileType> {
        match &self.inner {
            DirEntryInner::Normal(e) => e.file_type(),
            DirEntryInner::BrokenSymlink { .. } => self.metadata().map(|m| m.file_type()),
        }
    }

    pub fn metadata(&self) -> Option<&Metadata> {
        self.metadata
            .get_or_init(|| match &self.inner {
                DirEntryInner::Normal(e) => e.metadata().ok(),
                DirEntryInner::BrokenSymlink { path, .. } => path.symlink_metadata().ok(),
            })
            .as_ref()
    }

    pub fn depth(&self) -> Option<usize> {
        match &self.inner {
            DirEntryInner::Normal(e) => Some(e.depth()),
            DirEntryInner::BrokenSymlink { depth, .. } => *depth,
        }
    }

    pub fn style(&self, ls_colors: &LsColors) -> Option<&Style> {
        self.style
            .get_or_init(|| ls_colors.style_for(self).cloned())
            .as_ref()
    }
}

pub(crate) fn starts_with_dash(path: &Path) -> bool {
    path.as_os_str().as_encoded_bytes().first() == Some(&b'-')
}

impl PartialEq for DirEntry {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.path() == other.path()
    }
}

impl Eq for DirEntry {}

impl PartialOrd for DirEntry {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for DirEntry {
    #[inline]
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.path().cmp(other.path())
    }
}

impl Colorable for DirEntry {
    fn path(&self) -> PathBuf {
        self.path().to_owned()
    }

    fn file_name(&self) -> OsString {
        let name = match &self.inner {
            DirEntryInner::Normal(e) => e.file_name(),
            DirEntryInner::BrokenSymlink { path, .. } => {
                // Path::file_name() only works if the last component is Normal,
                // but we want it for all component types, so we open code it.
                // Copied from LsColors::style_for_path_with_metadata().
                path.components()
                    .next_back()
                    .map(|c| c.as_os_str())
                    .unwrap_or_else(|| path.as_os_str())
            }
        };
        name.to_owned()
    }

    fn file_type(&self) -> Option<FileType> {
        self.file_type()
    }

    fn metadata(&self) -> Option<Metadata> {
        self.metadata().cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::starts_with_dash;
    use std::path::Path;

    #[test]
    fn dash_prefixed_paths_detected() {
        assert!(starts_with_dash(Path::new("-rf")));
        assert!(starts_with_dash(Path::new("--delete")));
        assert!(starts_with_dash(Path::new("-")));
    }

    #[test]
    fn safe_paths_not_flagged() {
        assert!(!starts_with_dash(Path::new("foo")));
        assert!(!starts_with_dash(Path::new("./foo")));
        assert!(!starts_with_dash(Path::new("sub/-rf")));
        assert!(!starts_with_dash(Path::new("")));
        assert!(!starts_with_dash(Path::new(" -rf")));
    }
}

#[cfg(test)]
mod dir_entry_equality_4fc8eba4 {
    use super::DirEntry;
    use ignore::WalkBuilder;
    use std::fs;
    use std::path::Path;

    /// The entries that `fd` would see when walking `root`, sorted by path so
    /// that two independent walks can be compared element by element.
    fn file_entries(root: &Path) -> Vec<DirEntry> {
        let mut entries: Vec<DirEntry> = WalkBuilder::new(root)
            .build()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_type().is_some_and(|ft| ft.is_file()))
            .map(DirEntry::normal)
            .collect();
        entries.sort();
        entries
    }

    /// A directory entry must compare equal to itself and to a second `DirEntry`
    /// produced by an independent walk over the same directory, so that callers
    /// relying on `==`, `assert_eq!` or `Vec::contains` see the same entry as the
    /// same entry.
    #[test]
    fn same_entry_from_two_walks_compares_equal_4fc8eba4() {
        let dir = tempfile::tempdir().expect("temp dir");
        fs::write(dir.path().join("alpha.foo"), "a").expect("write alpha");

        let first_walk = file_entries(dir.path());
        let second_walk = file_entries(dir.path());
        assert_eq!(first_walk.len(), 1, "one file expected in the walk");
        assert_eq!(second_walk.len(), 1, "one file expected in the walk");

        let a = &first_walk[0];
        let a_again = &second_walk[0];

        assert_eq!(
            a.path().file_name().and_then(|n| n.to_str()),
            Some("alpha.foo")
        );

        // Reflexive equality through both operators.
        assert!(a == a, "a DirEntry must equal itself");
        assert!(!(a != a), "a DirEntry must not differ from itself");

        // The same entry reported by two separate traversals is equal.
        assert_eq!(a, a_again);
        assert!(
            a == a_again,
            "the same path must compare equal across walks"
        );

        // Equality-based container lookups agree with `==`.
        assert!(first_walk.contains(a_again));
    }

    /// Two directory entries for different files must not compare equal.
    #[test]
    fn different_entries_compare_unequal_4fc8eba4() {
        let dir = tempfile::tempdir().expect("temp dir");
        fs::write(dir.path().join("alpha.foo"), "a").expect("write alpha");
        fs::write(dir.path().join("beta.foo"), "b").expect("write beta");

        let entries = file_entries(dir.path());
        assert_eq!(entries.len(), 2, "two files expected in the walk");

        let a = &entries[0];
        let b = &entries[1];
        assert_ne!(a.path(), b.path());

        assert!(a != b, "different paths must compare unequal");
        assert!(!(a == b), "different paths must not compare equal");

        // Equality-based container lookups agree with `==`: each entry is found
        // in the list, and `a` is equal only to itself rather than to `b`.
        assert!(entries.contains(a));
        assert!(entries.contains(b));
        assert_eq!(entries.iter().filter(|e| e == &a).count(), 1);
    }
}

#[cfg(test)]
mod dir_entry_equality_160a5130 {
    use std::cmp::Ordering;
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::DirEntry;

    fn entries_for(root: &Path) -> Vec<DirEntry> {
        ignore::WalkBuilder::new(root)
            .build()
            .map(|result| DirEntry::normal(result.expect("walk entry")))
            .collect()
    }

    fn pick<'a>(entries: &'a [DirEntry], path: &Path) -> &'a DirEntry {
        entries
            .iter()
            .find(|entry| entry.path() == path)
            .unwrap_or_else(|| panic!("no entry for {}", path.display()))
    }

    /// A `DirEntry` describes a path, so every entry must be equal to itself and
    /// to any other entry that describes the same path, ordered and compared
    /// consistently.
    #[test]
    fn same_path_entries_compare_equal_160a5130() {
        let path = PathBuf::from("some/root/sub/file.txt");
        let a = DirEntry::broken_symlink(path.clone(), Some(2));
        let b = DirEntry::broken_symlink(path.clone(), None);
        let alias = &a;

        assert_eq!(a.path(), b.path());
        assert_eq!(a, b);
        assert!(a == *alias);
        assert!(!(a != b));
        assert_eq!(Ordering::Equal, a.cmp(&b));
        assert_eq!(Some(Ordering::Equal), a.partial_cmp(&b));

        let other = DirEntry::broken_symlink(PathBuf::from("some/root/sub/other.txt"), Some(2));
        assert_ne!(a, other);
        assert!(a != other);
        assert_ne!(Ordering::Equal, a.cmp(&other));
    }

    /// Two listings of the same on-disk directory produce entries that describe
    /// the same paths; they must compare equal, while a directory and the file
    /// inside it must not.
    #[test]
    fn separate_walks_of_same_directory_compare_equal_160a5130() {
        let root = std::env::temp_dir().join(format!(
            "fd-dir-entry-equality-160a5130-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("sub/file.txt"), b"x").unwrap();

        let first = entries_for(&root);
        let second = entries_for(&root);

        let sub = root.join("sub");
        let file = sub.join("file.txt");

        let first_sub = pick(&first, &sub);
        let second_sub = pick(&second, &sub);
        let sub_alias = first_sub;
        let first_file = pick(&first, &file);
        let second_file = pick(&second, &file);

        // Same directory, seen by two separate walks.
        assert_eq!(first_sub, second_sub);
        assert!(!(first_sub != second_sub));
        assert!(*first_sub == *sub_alias);

        // Same file, seen by two separate walks.
        assert_eq!(first_file, second_file);

        // The directory and the file inside it are different entries.
        assert_ne!(first_sub, first_file);
        assert!(first_sub != first_file);

        fs::remove_dir_all(&root).unwrap();
    }
}

#[cfg(test)]
mod dir_entry_equality_2f03b12b {
    use super::DirEntry;
    use std::fs;
    use std::path::Path;

    use ignore::WalkBuilder;
    use tempfile::tempdir;

    /// Walk `root` like fd does and return all entries in a deterministic order.
    fn entries_of(root: &Path) -> Vec<DirEntry> {
        let mut entries: Vec<DirEntry> = WalkBuilder::new(root)
            .build()
            .filter_map(Result::ok)
            .map(DirEntry::normal)
            .collect();
        entries.sort();
        entries
    }

    fn entry_named<'a>(entries: &'a [DirEntry], name: &str) -> &'a DirEntry {
        entries
            .iter()
            .find(|entry| {
                entry
                    .path()
                    .file_name()
                    .is_some_and(|file_name| file_name == name)
            })
            .unwrap_or_else(|| panic!("no entry named {name} in the listing"))
    }

    /// Two different files and a subdirectory, all in one listing.
    fn fixture(root: &Path) {
        fs::create_dir(root.join("sub")).unwrap();
        fs::write(root.join("alpha.txt"), b"a").unwrap();
        fs::write(root.join("beta.txt"), b"b").unwrap();
        fs::write(root.join("sub").join("gamma.txt"), b"c").unwrap();
    }

    #[test]
    fn distinct_entries_compare_unequal_2f03b12b() {
        let tmp = tempdir().unwrap();
        fixture(tmp.path());

        let entries = entries_of(tmp.path());
        let alpha = entry_named(&entries, "alpha.txt");
        let beta = entry_named(&entries, "beta.txt");
        let sub = entry_named(&entries, "sub");

        // Different paths must not be reported as equal, in either direction and for
        // both `==` and `!=`.
        assert!(
            alpha != beta,
            "distinct files {:?} and {:?} compared equal",
            alpha.path(),
            beta.path()
        );
        assert!(beta != alpha);
        assert!(!(alpha == beta));
        assert!(!(alpha == sub));
        assert!(!(sub == alpha));
        assert!(!(beta == sub));

        // The same entry still equals itself.
        let same_alpha: &DirEntry = alpha;
        assert!(alpha == same_alpha);

        // Two separately obtained handles for the *same* path are equal, and the two
        // listings contain the same number of entries.
        let entries_again = entries_of(tmp.path());
        let alpha_again = entry_named(&entries_again, "alpha.txt");
        assert!(alpha_again == alpha);
        assert!(*(alpha_again) == *alpha);
        assert_eq!(entries.len(), entries_again.len());
    }

    #[test]
    fn dedup_keeps_every_distinct_entry_2f03b12b() {
        let tmp = tempdir().unwrap();
        fixture(tmp.path());

        let entries = entries_of(tmp.path());
        // root + sub + alpha.txt + beta.txt + sub/gamma.txt
        assert_eq!(entries.len(), 5);

        let mut deduped = entries_of(tmp.path());
        deduped.dedup();
        assert_eq!(
            deduped.len(),
            entries.len(),
            "de-duplicating a listing collapsed distinct entries into {:?}",
            deduped.iter().map(DirEntry::path).collect::<Vec<_>>()
        );

        // Equal-by-`eq` entries must be exactly the entries with the same path.
        for a in &entries {
            for b in &entries {
                assert_eq!(a == b, a.path() == b.path());
            }
        }
    }
}

#[cfg(test)]
mod dir_entry_ordering_067da638 {
    use std::cmp::Ordering;
    use std::path::PathBuf;

    use super::DirEntry;

    /// Creates one empty file per name inside a fresh temporary directory and
    /// returns the matching `DirEntry` values plus the directory handle that
    /// keeps them alive.
    fn entries_for(names: &[&str]) -> (tempfile::TempDir, Vec<DirEntry>) {
        let dir = tempfile::tempdir().expect("create temporary directory");
        for name in names {
            std::fs::write(dir.path().join(name), b"").expect("create file");
        }
        let entries = ignore::WalkBuilder::new(dir.path())
            .build()
            .map(|result| DirEntry::normal(result.expect("walk entry")))
            .filter(|entry| entry.path() != dir.path())
            .collect::<Vec<DirEntry>>();
        assert_eq!(entries.len(), names.len(), "one entry per created file");
        (dir, entries)
    }

    #[test]
    fn partial_cmp_orders_entries_by_path_067da638() {
        let (dir, mut entries) = entries_for(&["a.txt", "b.txt", "c.txt"]);
        entries.sort_by(|left, right| left.path().cmp(right.path()));
        let (a, b, c) = (&entries[0], &entries[1], &entries[2]);
        assert_eq!(a.path(), dir.path().join("a.txt"));

        // Entries are comparable and compare by path.
        assert_eq!(a.partial_cmp(b), Some(Ordering::Less));
        assert_eq!(b.partial_cmp(c), Some(Ordering::Less));
        assert_eq!(c.partial_cmp(a), Some(Ordering::Greater));
        assert_eq!(a.partial_cmp(a), Some(Ordering::Equal));
        assert_eq!(b.partial_cmp(b), Some(Ordering::Equal));

        // The operators derived from partial_cmp must agree with it.
        assert!(a < b && b < c && a < c);
        assert!(c > b && b > a);
        assert!(a <= b && b >= a);
        assert!(!(a > b));
        assert!(!(b < a));
        assert_eq!(a.cmp(b), a.partial_cmp(b).expect("entries are comparable"));
    }

    #[test]
    fn comparison_of_entries_is_total_067da638() {
        let (_dir, entries) = entries_for(&["alpha", "beta", "gamma"]);
        for left in &entries {
            for right in &entries {
                let less = left < right;
                let greater = left > right;
                let equal = left == right;
                assert_eq!(
                    [less, greater, equal].iter().filter(|held| **held).count(),
                    1,
                    "exactly one of <, >, == must hold for {:?} and {:?}",
                    left.path(),
                    right.path()
                );
                assert!(
                    left <= right || right <= left,
                    "{:?} and {:?} must be ordered one way or the other",
                    left.path(),
                    right.path()
                );
                assert!(left.partial_cmp(right).is_some());
            }
        }
    }

    #[test]
    fn sorting_by_partial_cmp_yields_path_order_067da638() {
        let (dir, mut entries) = entries_for(&["c.txt", "a.txt", "b.txt"]);
        // Start from a guaranteed non-ascending order so that a comparison that
        // silently reports "equal" cannot leave the list accidentally sorted.
        entries.sort_by(|left, right| right.path().cmp(left.path()));

        entries.sort_by(|left, right| left.partial_cmp(right).unwrap_or(Ordering::Equal));

        let got = entries
            .iter()
            .map(|entry| entry.path().to_path_buf())
            .collect::<Vec<PathBuf>>();
        let expected = ["a.txt", "b.txt", "c.txt"]
            .iter()
            .map(|name| dir.path().join(name))
            .collect::<Vec<PathBuf>>();
        assert_eq!(got, expected);
        assert!(entries.windows(2).all(|pair| pair[0] < pair[1]));
    }
}

#[cfg(test)]
mod colorable_path_2f166ff1 {
    use std::ffi::OsStr;
    use std::fs;
    use std::path::{Path, PathBuf};

    use lscolors::{Colorable, Indicator, LsColors};

    use super::DirEntry;

    /// Read `root` through the same walker the program uses and wrap every
    /// resulting entry in a `DirEntry`, which is what the colorizer sees.
    fn colored_entries(root: &Path) -> Vec<DirEntry> {
        ignore::WalkBuilder::new(root)
            .standard_filters(false)
            .sort_by_file_name(|a, b| a.cmp(b))
            .build()
            .map(|result| DirEntry::normal(result.expect("walker entry")))
            .collect()
    }

    fn entry_named<'a>(entries: &'a [DirEntry], name: &str) -> &'a DirEntry {
        entries
            .iter()
            .find(|entry| entry.path().file_name() == Some(OsStr::new(name)))
            .unwrap_or_else(|| panic!("no entry named {name}"))
    }

    /// The path handed to lscolors must be the entry's real path: consumers
    /// use it to open the file, so an empty path is unusable.
    #[test]
    fn colorable_path_identifies_the_entry_2f166ff1() {
        let temp_dir = tempfile::Builder::new()
            .prefix("fd-colorable-path")
            .tempdir()
            .expect("temp dir");
        let file_path = temp_dir.path().join("alpha.txt");
        fs::write(&file_path, b"alpha contents").expect("test file");

        let entries = colored_entries(temp_dir.path());
        let entry = entry_named(&entries, "alpha.txt");

        let colorable_path: PathBuf = Colorable::path(entry);

        assert!(
            !colorable_path.as_os_str().is_empty(),
            "the colorized path of alpha.txt must not be empty"
        );
        assert_eq!(colorable_path, file_path);
        assert_eq!(colorable_path.file_name(), Some(OsStr::new("alpha.txt")));
        assert!(
            colorable_path.exists(),
            "{colorable_path:?} must exist on disk"
        );
        assert_eq!(
            fs::metadata(&colorable_path).map(|m| m.len()).ok(),
            Some(b"alpha contents".len() as u64)
        );
        assert_eq!(
            fs::read(&colorable_path).expect("readable through the colorized path"),
            b"alpha contents"
        );
    }

    /// lscolors only uses the colorized path for one decision: whether a
    /// symlink's target exists (`or` vs. `ln`). A valid symlink must get the
    /// symlink style, and only a broken one the orphan style.
    #[cfg(unix)]
    #[test]
    fn valid_symlink_not_colored_as_orphan_2f166ff1() {
        let temp_dir = tempfile::Builder::new()
            .prefix("fd-colorable-symlink")
            .tempdir()
            .expect("temp dir");
        let target = temp_dir.path().join("target.txt");
        fs::write(&target, b"target contents").expect("target file");
        let link = temp_dir.path().join("valid_link");
        std::os::unix::fs::symlink(&target, &link).expect("valid symlink");
        let broken_link = temp_dir.path().join("broken_link");
        std::os::unix::fs::symlink(temp_dir.path().join("missing.txt"), &broken_link)
            .expect("broken symlink");

        let ls_colors = LsColors::from_string("ln=01;34:or=01;31");
        let symlink_style = ls_colors
            .style_for_indicator(Indicator::SymbolicLink)
            .cloned();
        let orphan_style = ls_colors
            .style_for_indicator(Indicator::OrphanedSymbolicLink)
            .cloned();
        assert_ne!(symlink_style, orphan_style, "test needs distinct colors");

        let entries = colored_entries(temp_dir.path());
        let valid_entry = entry_named(&entries, "valid_link");
        let broken_entry = entry_named(&entries, "broken_link");

        assert_eq!(valid_entry.style(&ls_colors).cloned(), symlink_style);
        assert_eq!(broken_entry.style(&ls_colors).cloned(), orphan_style);
    }
}
