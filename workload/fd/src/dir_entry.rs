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
    use std::path::PathBuf;

    /// Builds an entry through the public constructor, so the test exercises the
    /// same `PartialEq` implementation the walker's entries use.
    fn entry_4fc8eba4(path: &str, depth: Option<usize>) -> DirEntry {
        DirEntry::broken_symlink(PathBuf::from(path), depth)
    }

    #[test]
    fn same_entry_compares_equal_4fc8eba4() {
        let a = entry_4fc8eba4("subdir/dangling-link", Some(2));
        let b = entry_4fc8eba4("subdir/dangling-link", Some(2));

        assert!(a == b, "entries with the same path must be equal");
        assert!(!(a != b), "equal entries must not report as unequal");
        assert_eq!(a, b);
    }

    #[test]
    fn different_entries_compare_unequal_4fc8eba4() {
        let a = entry_4fc8eba4("subdir/dangling-link", Some(2));
        let b = entry_4fc8eba4("subdir/other-link", Some(2));

        assert!(a != b, "entries with different paths must be unequal");
        assert!(!(a == b), "unequal entries must not report as equal");
        assert_ne!(a, b);
    }

    #[test]
    fn equality_is_reflexive_and_symmetric_4fc8eba4() {
        let a = entry_4fc8eba4("one", Some(0));
        let same = entry_4fc8eba4("one", Some(0));
        let other = entry_4fc8eba4("two", Some(0));

        assert!(a == a, "an entry must equal itself");
        assert!(a == same && same == a, "equality must be symmetric");
        assert!(
            a != other && other != a,
            "inequality must be symmetric for different paths"
        );
    }

    #[test]
    fn entry_duplicates_can_be_deduplicated_4fc8eba4() {
        // The walker deduplicates and compares entries by this equality, so two
        // entries for the same path must collapse and a distinct one must not.
        let mut entries = vec![
            entry_4fc8eba4("a/file.txt", Some(1)),
            entry_4fc8eba4("a/file.txt", Some(1)),
            entry_4fc8eba4("a/other.txt", Some(1)),
        ];
        entries.dedup();

        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].path(), PathBuf::from("a/file.txt").as_path());
        assert_eq!(entries[1].path(), PathBuf::from("a/other.txt").as_path());
    }
}

#[cfg(test)]
mod dir_entry_eq_160a5130 {
    use super::DirEntry;
    use std::fs;
    use std::path::{Path, PathBuf};

    /// Walk `dir` the same way fd does and return the entries sorted by path, so
    /// that two listings of the same directory can be lined up pairwise.
    fn list_entries_160a5130(dir: &Path) -> Vec<DirEntry> {
        let mut entries: Vec<DirEntry> = ignore::Walk::new(dir)
            .map(|result| DirEntry::normal(result.expect("walk entry")))
            .collect();
        entries.sort();
        entries
    }

    fn sample_dir_160a5130() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().expect("temporary directory");
        fs::write(tmp.path().join("a.txt"), b"").expect("write a.txt");
        fs::create_dir(tmp.path().join("sub")).expect("create sub");
        fs::write(tmp.path().join("sub").join("b.txt"), b"").expect("write b.txt");
        tmp
    }

    // Comparing a value with itself is flagged by clippy::eq_op, but reflexivity
    // is exactly the user-visible property under test here.
    #[allow(clippy::eq_op)]
    #[test]
    fn listed_entry_equals_itself_160a5130() {
        let tmp = sample_dir_160a5130();
        let entries = list_entries_160a5130(tmp.path());
        assert!(
            entries.len() >= 3,
            "expected at least three entries, got {}",
            entries.len()
        );
        for entry in &entries {
            assert_eq!(
                entry,
                entry,
                "entry {} did not compare equal to itself",
                entry.path().display()
            );
            assert!(
                !(entry != entry),
                "entry {} reported itself as unequal",
                entry.path().display()
            );
        }
    }

    #[test]
    fn entries_from_two_listings_compare_equal_160a5130() {
        let tmp = sample_dir_160a5130();
        let first = list_entries_160a5130(tmp.path());
        let second = list_entries_160a5130(tmp.path());
        assert_eq!(first.len(), second.len());
        assert!(!first.is_empty());
        for (a, b) in first.iter().zip(second.iter()) {
            assert_eq!(a.path(), b.path(), "both listings should line up by path");
            assert_eq!(
                a,
                b,
                "{} from a second listing of the same directory did not compare equal",
                a.path().display()
            );
        }
    }

    #[test]
    fn entry_membership_and_dedup_160a5130() {
        let tmp = sample_dir_160a5130();
        let first = list_entries_160a5130(tmp.path());
        let second = list_entries_160a5130(tmp.path());

        // An entry observed in a later listing must be found in a collection
        // gathered from an earlier one.
        for entry in &second {
            assert!(
                first.contains(entry),
                "{} was not found in a collection of the same entries",
                entry.path().display()
            );
        }

        // A collection holding every entry twice collapses back to one of each.
        // (dedup only drops adjacent duplicates, so order it by path first.)
        let mut doubled = list_entries_160a5130(tmp.path());
        doubled.extend(list_entries_160a5130(tmp.path()));
        doubled.sort();
        let duplicated = doubled.len();
        assert_eq!(duplicated, 2 * first.len());
        doubled.dedup();
        assert_eq!(
            doubled.len(),
            duplicated / 2,
            "de-duplication of equal entries collapsed nothing"
        );
    }

    #[test]
    fn broken_symlink_entries_with_same_path_compare_equal_160a5130() {
        let path = PathBuf::from("some/dir/broken-link");
        let a = DirEntry::broken_symlink(path.clone(), Some(2));
        let b = DirEntry::broken_symlink(path, Some(2));
        assert_eq!(a, b);
        assert_eq!(a, a);
    }

    // Guard against over-correcting the fix into "everything is equal".
    #[test]
    fn distinct_entries_stay_distinct_160a5130() {
        let a = DirEntry::broken_symlink(PathBuf::from("some/dir/a"), Some(1));
        let b = DirEntry::broken_symlink(PathBuf::from("some/dir/b"), Some(1));
        assert_ne!(a, b);

        let tmp = sample_dir_160a5130();
        let entries = list_entries_160a5130(tmp.path());
        for (i, first) in entries.iter().enumerate() {
            for second in &entries[i + 1..] {
                assert_ne!(
                    first,
                    second,
                    "distinct entries {} and {} compared equal",
                    first.path().display(),
                    second.path().display()
                );
            }
        }
    }
}

#[cfg(test)]
mod dir_entry_equality_2f03b12b {
    use super::DirEntry;
    use ignore::WalkBuilder;
    use std::fs;
    use std::path::{Path, PathBuf};

    /// Read every entry in `dir` (but not the directory itself) through the same
    /// walker the program uses, sorted by path so the comparison order is stable.
    fn entries_in(dir: &Path) -> Vec<DirEntry> {
        let mut entries: Vec<DirEntry> = WalkBuilder::new(dir)
            .standard_filters(false)
            .build()
            .filter_map(Result::ok)
            .filter(|e| e.depth() > 0)
            .map(DirEntry::normal)
            .collect();
        entries.sort();
        entries
    }

    #[test]
    fn distinct_entries_are_not_equal_2f03b12b() {
        let dir = tempfile::tempdir().expect("failed to create temp dir");
        fs::write(dir.path().join("alpha.txt"), b"a").expect("failed to write alpha.txt");
        fs::write(dir.path().join("beta.txt"), b"b").expect("failed to write beta.txt");

        let entries = entries_in(dir.path());
        assert_eq!(entries.len(), 2, "expected exactly two entries");
        let (alpha, beta) = (&entries[0], &entries[1]);
        assert_ne!(
            alpha.path(),
            beta.path(),
            "entries must have distinct paths"
        );

        assert!(
            !(alpha == beta),
            "two differently named entries must not be equal"
        );
        assert!(
            alpha != beta,
            "two differently named entries must not be equal"
        );
        assert!(beta != alpha, "entry inequality must be symmetric");
    }

    #[test]
    fn same_entry_from_two_walks_is_equal_2f03b12b() {
        let dir = tempfile::tempdir().expect("failed to create temp dir");
        fs::create_dir(dir.path().join("sub")).expect("failed to create sub");
        fs::write(dir.path().join("alpha.txt"), b"a").expect("failed to write alpha.txt");
        fs::write(dir.path().join("sub/beta.txt"), b"b").expect("failed to write beta.txt");

        let first = entries_in(dir.path());
        let second = entries_in(dir.path());
        assert_eq!(first.len(), 3, "expected exactly three entries");
        assert_eq!(first.len(), second.len());

        // The same entry read twice is still the same entry ...
        for (a, b) in first.iter().zip(second.iter()) {
            assert_eq!(a.path(), b.path());
            assert!(a == b, "the same entry must compare equal to itself");
            assert!(!(a != b));
            assert_eq!(a.cmp(b), std::cmp::Ordering::Equal);
        }

        // ... and each entry is equal to itself and to nothing else.
        for a in &first {
            let equal_count = first.iter().filter(|b| *b == a).count();
            assert_eq!(
                equal_count, 1,
                "an entry must compare equal to exactly one of the collected entries"
            );
            let matching_name = first
                .iter()
                .filter(|b| b.path().file_name() == a.path().file_name())
                .count();
            assert_eq!(matching_name, 1, "entry names are unique in this tree");
        }
    }

    #[test]
    fn broken_symlink_entries_compare_by_path_2f03b12b() {
        let missing_a = PathBuf::from("./missing-a");
        let missing_b = PathBuf::from("./missing-b");
        let a = DirEntry::broken_symlink(missing_a.clone(), Some(1));
        let b = DirEntry::broken_symlink(missing_b.clone(), Some(1));
        let a_again = DirEntry::broken_symlink(missing_a, Some(2));

        // Reporting a broken symlink twice yields the same entry ...
        assert!(a == a_again, "the same broken symlink is the same entry");
        assert!(!(a != a_again));

        // ... while two different broken symlinks stay distinct.
        assert!(a != b, "two differently named broken symlinks are distinct");
        assert!(b != a, "entry inequality must be symmetric");
        assert!(!(a == b));

        // Equality and the ordering agree, as the Eq/Ord contract requires.
        assert_eq!(a.cmp(&a_again), std::cmp::Ordering::Equal);
        assert_eq!(a.cmp(&b), std::cmp::Ordering::Less);
        assert_eq!(a.cmp(&b).is_eq(), a == b);
        assert_eq!(a.cmp(&a_again).is_eq(), a == a_again);
    }
}

#[cfg(test)]
mod ordering_067da638 {
    use super::DirEntry;
    use std::cmp::Ordering;
    use std::fs::File;
    use std::path::{Path, PathBuf};

    /// A `DirEntry` built the same way the walker builds one for a broken symlink.
    fn synthetic_entry(name: &str) -> DirEntry {
        DirEntry::broken_symlink(PathBuf::from("listing").join(name), Some(1))
    }

    /// The entries discovered by an actual walk of `dir`, without the root itself.
    fn walked_entries(dir: &Path) -> Vec<DirEntry> {
        ignore::WalkBuilder::new(dir)
            .max_depth(Some(1))
            .build()
            .filter_map(Result::ok)
            .map(DirEntry::normal)
            .filter(|entry| entry.path() != dir)
            .collect()
    }

    fn file_names(entries: &[DirEntry]) -> Vec<String> {
        entries
            .iter()
            .map(|entry| {
                entry
                    .path()
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    }

    #[test]
    fn partial_cmp_orders_entries_by_path_067da638() {
        let a = synthetic_entry("a");
        let b = synthetic_entry("b");

        assert_eq!(a.partial_cmp(&b), Some(Ordering::Less));
        assert_eq!(b.partial_cmp(&a), Some(Ordering::Greater));
        assert_eq!(a.partial_cmp(&a), Some(Ordering::Equal));
        assert_eq!(a.partial_cmp(&b), Some(a.cmp(&b)));
        assert_eq!(b.partial_cmp(&a), Some(b.cmp(&a)));

        // The operator forms users write must agree with the ordering.
        assert!(a < b);
        assert!(b > a);
        assert!(!(a > b));
        assert!(!(b < a));
    }

    #[test]
    fn sorting_walked_entries_yields_path_order_067da638() {
        let temp = tempfile::tempdir().unwrap();
        for name in ["c", "a", "b"] {
            File::create(temp.path().join(name)).unwrap();
        }

        // Sorting with the `PartialOrd` implementation (as generic code over
        // `PartialOrd` does) must give ascending path order.
        let mut by_partial_cmp = walked_entries(temp.path());
        assert_eq!(by_partial_cmp.len(), 3);
        by_partial_cmp.sort_by(|x, y| x.partial_cmp(y).unwrap());
        assert_eq!(file_names(&by_partial_cmp), ["a", "b", "c"]);

        // `Ord` must remain consistent with it, so `sort()` agrees too.
        let mut by_ord = walked_entries(temp.path());
        by_ord.sort();
        assert_eq!(file_names(&by_ord), ["a", "b", "c"]);
    }
}

#[cfg(test)]
mod colorable_path_2f166ff1 {
    use super::DirEntry;
    use lscolors::Colorable;
    use std::path::{Path, PathBuf};

    #[test]
    fn colorable_path_returns_entry_path_2f166ff1() {
        let path = PathBuf::from("some/dir/alpha.txt");
        let entry = DirEntry::broken_symlink(path.clone(), Some(0));
        let colorable_path: PathBuf = <DirEntry as Colorable>::path(&entry);
        assert_eq!(colorable_path, path);
        assert_ne!(colorable_path, Path::new(""));
    }
}

#[cfg(test)]
mod file_name_124aa7a1 {
    use super::DirEntry;
    use lscolors::Colorable;
    use std::ffi::OsString;
    use std::fs;
    use std::path::Path;

    /// Walks `root` and returns the file name reported by `Colorable::file_name`
    /// for every entry below it (the root itself is excluded), sorted.
    fn file_names_of_children(root: &Path) -> Vec<OsString> {
        let mut names: Vec<OsString> = ignore::WalkBuilder::new(root)
            .build()
            .map(|result| DirEntry::normal(result.expect("walk entry")))
            .filter(|entry| entry.path() != root)
            .map(|entry| entry.file_name())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn reports_actual_names_of_files_and_directories_124aa7a1() {
        let tmp = tempfile::tempdir().expect("create temp dir");
        for name in ["alpha.txt", "README.md"] {
            fs::write(tmp.path().join(name), b"contents\n").expect("write file");
        }
        fs::create_dir(tmp.path().join("subdir")).expect("create directory");

        let names = file_names_of_children(tmp.path());

        assert_eq!(
            names,
            vec![
                OsString::from("README.md"),
                OsString::from("alpha.txt"),
                OsString::from("subdir"),
            ]
        );
        for name in &names {
            assert_ne!(*name, OsString::default(), "file name must not be empty");
        }
    }

    #[test]
    fn preserves_unicode_file_names_124aa7a1() {
        let tmp = tempfile::tempdir().expect("create temp dir");
        fs::write(tmp.path().join("naïve.txt"), b"contents\n").expect("write file");

        assert_eq!(
            file_names_of_children(tmp.path()),
            vec![OsString::from("naïve.txt")]
        );
    }

    #[cfg(unix)]
    #[test]
    fn preserves_non_utf8_file_names_124aa7a1() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let tmp = tempfile::tempdir().expect("create temp dir");
        let raw_name = OsStr::from_bytes(b"bad\xFFname");
        // Some filesystems (e.g. APFS) reject names that are not valid UTF-8. In
        // that case there is nothing to observe here, so the test simply does
        // not assert anything on those platforms.
        if fs::write(tmp.path().join(raw_name), b"contents\n").is_err() {
            return;
        }

        let names = file_names_of_children(tmp.path());

        assert_eq!(names.len(), 1);
        assert_eq!(names[0].as_os_str(), raw_name);
        assert_ne!(names[0], OsString::default());
    }

    #[cfg(unix)]
    #[test]
    fn symlink_reports_link_name_not_target_124aa7a1() {
        let tmp = tempfile::tempdir().expect("create temp dir");
        fs::write(tmp.path().join("README.md"), b"contents\n").expect("write file");
        std::os::unix::fs::symlink("README.md", tmp.path().join("link_to_readme"))
            .expect("create symlink");

        let names = file_names_of_children(tmp.path());

        assert_eq!(
            names,
            vec![
                OsString::from("README.md"),
                OsString::from("link_to_readme")
            ]
        );
    }

    #[test]
    fn broken_symlink_entry_reports_its_own_name_124aa7a1() {
        let entry =
            DirEntry::broken_symlink(std::path::PathBuf::from("some/dir/ghost.txt"), Some(1));

        assert_eq!(entry.file_name(), OsString::from("ghost.txt"));
        assert_ne!(entry.file_name(), OsString::default());
    }
}
