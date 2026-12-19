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

    #[cfg(unix)]
    #[test]
    fn char_device_type_filtering_287ab0b9() {
        use crate::dir_entry::DirEntry;
        use std::os::unix::fs::FileTypeExt;

        let dev_null = std::path::Path::new("/dev/null");
        let metadata = std::fs::symlink_metadata(dev_null)
            .expect("/dev/null must exist to exercise char-device filtering");
        assert!(
            metadata.file_type().is_char_device(),
            "/dev/null must be a char device"
        );

        // Use a real, metadata-derived directory entry from the walker, not a
        // synthetic broken-symlink entry.
        let walked = ignore::Walk::new(dev_null)
            .next()
            .expect("walk should yield the root entry")
            .expect("walking /dev/null should succeed");
        assert!(walked.file_type().is_some_and(|ft| ft.is_char_device()));
        let entry = DirEntry::normal(walked);

        // By default, char devices are not selected and must be ignored.
        let default_types = FileTypes::from_types(&[]);
        assert!(default_types.should_ignore(&entry));

        // When char devices are explicitly selected, they must not be ignored.
        let char_device_types = FileTypes::from_types(&[FileType::CharDevice]);
        assert!(!char_device_types.should_ignore(&entry));
    }
}

#[cfg(all(test, unix))]
mod socket_filter_77bffb7f {
    use super::*;

    use crate::cli::FileType;
    use crate::dir_entry;

    use std::os::unix::fs::FileTypeExt;
    use std::os::unix::net::UnixListener;
    use std::path::{Path, PathBuf};

    use tempfile::TempDir;

    /// A temporary directory holding a single unix socket named `s`, plus the
    /// walker entry that `should_ignore` is asked about.
    struct SocketDir {
        _dir: TempDir,
        path: PathBuf,
        // Kept alive so that the socket keeps existing for the whole test.
        _listener: UnixListener,
    }

    impl SocketDir {
        fn new() -> Self {
            // Keep the directory name (and with it the socket path) as short as
            // possible: unix socket paths are limited to about 100 bytes and the
            // temporary directory below TMPDIR can already be deep.
            let dir = tempfile::Builder::new()
                .prefix("f")
                .tempdir()
                .expect("create temporary directory");
            let path = dir.path().join("s");
            let listener = UnixListener::bind(&path).expect("bind unix socket");
            Self {
                _dir: dir,
                path,
                _listener: listener,
            }
        }

        /// The walker entry for the socket, as the search code would see it.
        fn entry(&self) -> dir_entry::DirEntry {
            let entry = self
                .walk()
                .into_iter()
                .find(|entry| entry.path() == self.path)
                .expect("socket entry in walk");
            assert!(
                entry.file_type().is_some_and(|ft| ft.is_socket()),
                "fixture must be reported as a unix socket"
            );
            entry
        }

        fn walk(&self) -> Vec<dir_entry::DirEntry> {
            self.entries_in(self._dir.path())
        }

        fn entries_in(&self, dir: &Path) -> Vec<dir_entry::DirEntry> {
            ignore::WalkBuilder::new(dir)
                .standard_filters(false)
                .build()
                .filter_map(|result| result.ok())
                .map(dir_entry::DirEntry::normal)
                .collect()
        }
    }

    #[test]
    fn socket_is_ignored_unless_sockets_requested_77bffb7f() {
        let socket = SocketDir::new();
        let entry = socket.entry();

        // `fd --type file` lists regular files only, so the socket is filtered out.
        assert!(FileTypes::from_types(&[FileType::File]).should_ignore(&entry));
        // The same holds for any other type that is not a socket.
        assert!(FileTypes::from_types(&[FileType::Directory]).should_ignore(&entry));
        assert!(FileTypes::from_types(&[FileType::Pipe]).should_ignore(&entry));
        // Requesting every type in turn keeps the socket.
        assert!(
            !FileTypes::from_types(&[
                FileType::File,
                FileType::Directory,
                FileType::Symlink,
                FileType::Executable,
                FileType::Empty,
                FileType::BlockDevice,
                FileType::CharDevice,
                FileType::Socket,
                FileType::Pipe,
            ])
            .should_ignore(&entry)
        );
    }

    #[test]
    fn socket_is_kept_when_sockets_requested_77bffb7f() {
        let socket = SocketDir::new();
        let entry = socket.entry();

        // `fd --type socket` lists sockets.
        assert!(!FileTypes::from_types(&[FileType::Socket]).should_ignore(&entry));
        // Asking for files as well keeps the socket in the results.
        assert!(!FileTypes::from_types(&[FileType::File, FileType::Socket]).should_ignore(&entry));
    }
}

// `libc` is a dependency on `unix` targets other than redox (see Cargo.toml), and it is
// what lets these tests create a real FIFO.
#[cfg(all(test, unix, not(target_os = "redox")))]
mod pipe_filetypes_55013fd8 {
    use super::*;

    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::path::{Path, PathBuf};

    /// Create a named pipe (FIFO) inside `dir` and return its path.
    fn create_fifo(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        let c_path = CString::new(path.as_os_str().as_bytes()).unwrap();
        // SAFETY: `c_path` is a valid, NUL-terminated C string and mode 0o644 is a valid
        // permission mask; no pointers are retained.
        let rc = unsafe { libc::mkfifo(c_path.as_ptr(), 0o644) };
        assert_eq!(rc, 0, "mkfifo failed for {:?}", path);
        path
    }

    /// Walk `dir` the way fd does and return the entry for `target`.
    fn entry_for_path(dir: &Path, target: &Path) -> dir_entry::DirEntry {
        let entry = ignore::WalkBuilder::new(dir)
            .build()
            .filter_map(|result| result.ok())
            .find(|entry| entry.path() == target)
            .unwrap_or_else(|| panic!("walker did not yield an entry for {:?}", target));
        dir_entry::DirEntry::normal(entry)
    }

    #[test]
    fn explicitly_requested_pipe_is_not_ignored_55013fd8() {
        let dir = tempfile::tempdir().unwrap();
        let fifo = create_fifo(dir.path(), "a_fifo");
        let entry = entry_for_path(dir.path(), &fifo);
        assert!(
            filesystem::is_pipe(entry.file_type().unwrap()),
            "the test fixture should really be a pipe"
        );

        // `--type p` (and nothing else): a pipe is exactly what the user asked for, so it
        // must be kept, not filtered out.
        let requested = FileTypes::from_types(&[FileType::Pipe]);
        assert!(requested.pipes);
        assert!(
            !requested.should_ignore(&entry),
            "a pipe must not be ignored when pipes were explicitly requested"
        );
    }

    #[test]
    fn unrequested_pipe_is_ignored_55013fd8() {
        let dir = tempfile::tempdir().unwrap();
        let fifo = create_fifo(dir.path(), "b_fifo");
        let entry = entry_for_path(dir.path(), &fifo);

        // Only files were requested, so a pipe is not a match and must be skipped.
        let files_only = FileTypes::from_types(&[FileType::File]);
        assert!(!files_only.pipes);
        assert!(
            files_only.should_ignore(&entry),
            "a pipe must be ignored when pipes were not requested"
        );
    }
}

/// Filesystem types that are neither files, directories nor symlinks (here: a named
/// pipe and a unix socket) are matched as a union of the requested types, so they must
/// be shown when explicitly requested and hidden otherwise.
#[cfg(all(test, unix, not(target_os = "redox")))]
mod type_union_6ae2dff9 {
    use super::*;

    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    /// Create a temporary directory holding a single named pipe (FIFO) and return both
    /// the directory guard and a `DirEntry` pointing at the pipe.
    fn pipe_entry() -> (tempfile::TempDir, dir_entry::DirEntry) {
        let temp_dir = tempfile::Builder::new()
            .prefix("fd-tests-fifo")
            .tempdir()
            .expect("temporary directory");

        let fifo_path = temp_dir.path().join("fifo");
        let c_path = CString::new(fifo_path.as_os_str().as_bytes()).expect("path without NUL");
        let result = unsafe { libc::mkfifo(c_path.as_ptr(), 0o644) };
        assert_eq!(
            result,
            0,
            "mkfifo failed: {}",
            std::io::Error::last_os_error()
        );

        let entry = dir_entry_for(&fifo_path);
        (temp_dir, entry)
    }

    /// Create a temporary directory holding a single UNIX domain socket and return the
    /// directory guard, a `DirEntry` pointing at the socket, and the listener that keeps
    /// the socket in place.
    #[allow(clippy::type_complexity)]
    fn socket_entry() -> (
        tempfile::TempDir,
        dir_entry::DirEntry,
        std::os::unix::net::UnixListener,
    ) {
        let temp_dir = tempfile::Builder::new()
            .prefix("fd-tests-socket")
            .tempdir()
            .expect("temporary directory");

        let socket_path = temp_dir.path().join("sock");
        let listener =
            std::os::unix::net::UnixListener::bind(&socket_path).expect("bind a unix socket");

        let entry = dir_entry_for(&socket_path);
        (temp_dir, entry, listener)
    }

    /// Locate the `DirEntry` that fd's walker produces for `path`.
    fn dir_entry_for(path: &Path) -> dir_entry::DirEntry {
        let parent = path.parent().expect("parent directory");
        ignore::WalkBuilder::new(parent)
            .standard_filters(false)
            .build()
            .filter_map(Result::ok)
            .find(|entry| entry.path() == path)
            .map(dir_entry::DirEntry::normal)
            .expect("the walk should yield an entry for the FIFO")
    }

    #[test]
    fn socket_is_not_ignored_when_sockets_are_requested_6ae2dff9() {
        let (_temp_dir, entry, _listener) = socket_entry();

        // A socket is none of file/directory/symlink, so it is only reported through the
        // union of the explicitly requested types.
        let file_types = FileTypes::from_types(&[FileType::Socket]);
        assert!(file_types.sockets);
        assert!(
            !file_types.should_ignore(&entry),
            "`--type socket` must list a unix socket"
        );

        // Requesting other types as well must not filter the socket back out.
        let file_types = FileTypes::from_types(&[FileType::Socket, FileType::File]);
        assert!(!file_types.should_ignore(&entry));
    }

    #[test]
    fn fifo_is_not_ignored_when_pipes_are_requested_6ae2dff9() {
        let (_temp_dir, entry) = pipe_entry();

        let file_types = FileTypes::from_types(&[FileType::Pipe]);
        assert!(file_types.pipes);
        assert!(
            !file_types.should_ignore(&entry),
            "`--type pipe` must list a named pipe"
        );

        // Requesting more types must not filter the pipe back out.
        let file_types = FileTypes::from_types(&[FileType::Pipe, FileType::Symlink]);
        assert!(!file_types.should_ignore(&entry));
    }

    #[test]
    fn fifo_is_ignored_when_only_files_are_requested_6ae2dff9() {
        let (_temp_dir, entry) = pipe_entry();

        let file_types = FileTypes::from_types(&[FileType::File]);
        assert!(file_types.should_ignore(&entry));
    }
}
