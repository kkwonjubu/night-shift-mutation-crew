use crate::cli::FileType;
use crate::dir_entry;
use crate::filesystem;

use faccess::PathExt;

/// Whether or not to show
#[derive(Default, Debug, PartialEq, Eq)]
pub struct FileTypes {
    pub files: bool,
    pub directories: bool,
    pub symlinks: bool,
    pub block_devices: bool,
    pub char_devices: bool,
    pub sockets: bool,
    pub pipes: bool,
    pub executables_only: bool,
    pub empty_only: bool,
}

impl FileTypes {
    pub fn from_types(types: &[FileType]) -> Self {
        let mut file_types = FileTypes::default();
        for value in types {
            match value {
                FileType::File => file_types.files = true,
                FileType::Directory => file_types.directories = true,
                FileType::Symlink => file_types.symlinks = true,
                FileType::Executable => {
                    file_types.executables_only = true;
                    file_types.files = true;
                }
                FileType::Empty => file_types.empty_only = true,
                FileType::BlockDevice => file_types.block_devices = true,
                FileType::CharDevice => file_types.char_devices = true,
                FileType::Socket => file_types.sockets = true,
                FileType::Pipe => file_types.pipes = true,
            }
        }

        // If only 'empty' was specified, search for both files and directories:
        if file_types.empty_only && !(file_types.files || file_types.directories) {
            file_types.files = true;
            file_types.directories = true;
        }

        file_types
    }

    pub fn should_ignore(&self, entry: &dir_entry::DirEntry) -> bool {
        if let Some(ref entry_type) = entry.file_type() {
            (!self.files && entry_type.is_file())
                || (!self.directories && entry_type.is_dir())
                || (!self.symlinks && entry_type.is_symlink())
                || (!self.block_devices && filesystem::is_block_device(*entry_type))
                || (!self.char_devices && filesystem::is_char_device(*entry_type))
                || (!self.sockets && filesystem::is_socket(*entry_type))
                || (!self.pipes && filesystem::is_pipe(*entry_type))
                // The `executable` and `empty` modifiers only refine the file (and, for
                // `empty`, directory) results they apply to. They must not filter out other
                // explicitly-requested types such as symlinks, which are matched as a union.
                || (self.executables_only
                    && entry_type.is_file()
                    && !entry.path().executable())
                || (self.empty_only
                    && (entry_type.is_file() || entry_type.is_dir())
                    && !filesystem::is_empty(entry))
                || !(entry_type.is_file()
                    || entry_type.is_dir()
                    || entry_type.is_symlink()
                    || filesystem::is_block_device(*entry_type)
                    || filesystem::is_char_device(*entry_type)
                    || filesystem::is_socket(*entry_type)
                    || filesystem::is_pipe(*entry_type))
        } else {
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_only_implies_files_and_directories() {
        let ft = FileTypes::from_types(&[FileType::Empty]);
        assert!(ft.empty_only);
        assert!(ft.files);
        assert!(ft.directories);
    }

    #[test]
    fn empty_with_explicit_file_keeps_directories_off() {
        let ft = FileTypes::from_types(&[FileType::Empty, FileType::File]);
        assert!(ft.empty_only);
        assert!(ft.files);
        assert!(!ft.directories);
    }

    #[test]
    fn executable_implies_files() {
        let ft = FileTypes::from_types(&[FileType::Executable]);
        assert!(ft.executables_only);
        assert!(ft.files);
        assert!(!ft.directories);
    }

    #[test]
    fn union_of_multiple_types() {
        let ft = FileTypes::from_types(&[FileType::File, FileType::Symlink]);
        assert!(ft.files);
        assert!(ft.symlinks);
        assert!(!ft.directories);
        assert!(!ft.executables_only);
        assert!(!ft.empty_only);
    }
}

#[cfg(test)]
mod should_ignore_c362fcdf {
    use super::*;

    use std::path::{Path, PathBuf};

    /// Build a `DirEntry` for `path` the same way the file walker does, so that
    /// `FileTypes::should_ignore` sees the real file type of the path.
    fn entry_at(path: &Path) -> dir_entry::DirEntry {
        let entry = ignore::WalkBuilder::new(path)
            .standard_filters(false)
            .max_depth(Some(1))
            .build()
            .next()
            .expect("walker should yield the root entry")
            .expect("walking the root entry should not fail");
        dir_entry::DirEntry::normal(entry)
    }

    /// A path that exists on this machine and is a character device.
    #[cfg(unix)]
    fn character_device() -> PathBuf {
        use std::os::unix::fs::FileTypeExt;

        ["/dev/null", "/dev/zero"]
            .iter()
            .map(PathBuf::from)
            .find(|path| {
                std::fs::metadata(path)
                    .map(|metadata| metadata.file_type().is_char_device())
                    .unwrap_or(false)
            })
            .expect("a character device such as /dev/null to exist")
    }

    /// Character devices are filtered out when they were not requested, exactly
    /// like any other unrequested file type.
    #[cfg(unix)]
    #[test]
    fn char_device_ignored_when_not_requested_c362fcdf() {
        let device = entry_at(&character_device());

        // No type filter at all: everything that is not a regular file,
        // directory or symlink is still filtered out of the results.
        let no_types = FileTypes::from_types(&[]);
        assert!(
            no_types.should_ignore(&device),
            "a character device must be filtered out when no types were requested"
        );

        // `-t f -t d`: character devices are not part of the requested types.
        let files_and_directories =
            FileTypes::from_types(&[FileType::File, FileType::Directory]);
        assert!(
            files_and_directories.should_ignore(&device),
            "a character device must be filtered out when only files and directories were requested"
        );
    }

    /// Control case: asking for character devices keeps them in the results.
    #[cfg(unix)]
    #[test]
    fn char_device_kept_when_requested_c362fcdf() {
        let device = entry_at(&character_device());
        let char_devices = FileTypes::from_types(&[FileType::CharDevice]);

        assert!(
            !char_devices.should_ignore(&device),
            "a character device must be kept when character devices were requested"
        );
    }

    /// Control cases: the ordinary file/directory filters keep behaving as a
    /// union, so unrelated type filtering is not disturbed.
    #[test]
    fn files_and_directories_filter_as_union_c362fcdf() {
        let temp_dir = tempfile::tempdir().unwrap();
        let root = temp_dir.path();
        std::fs::create_dir(root.join("subdir")).unwrap();
        std::fs::File::create(root.join("a_file")).unwrap();

        let directory = entry_at(&root.join("subdir"));
        let file = entry_at(&root.join("a_file"));

        let only_directories = FileTypes::from_types(&[FileType::Directory]);
        assert!(!only_directories.should_ignore(&directory));
        assert!(only_directories.should_ignore(&file));

        let only_files = FileTypes::from_types(&[FileType::File]);
        assert!(!only_files.should_ignore(&file));
        assert!(only_files.should_ignore(&directory));

        let both = FileTypes::from_types(&[FileType::File, FileType::Directory]);
        assert!(!both.should_ignore(&file));
        assert!(!both.should_ignore(&directory));
    }
}
