use std::env;
use std::fs;
use std::io;
#[cfg(any(unix, target_os = "redox"))]
use std::os::unix::fs::FileTypeExt;
use std::path::{Path, PathBuf};

use normpath::PathExt;

use crate::dir_entry;

pub fn path_absolute_form(path: &Path) -> io::Result<PathBuf> {
    if path.is_absolute() {
        return Ok(path.to_path_buf());
    }

    let path = path.strip_prefix(".").unwrap_or(path);
    env::current_dir().map(|path_buf| path_buf.join(path))
}

pub fn absolute_path(path: &Path) -> io::Result<PathBuf> {
    let path_buf = path_absolute_form(path)?;

    #[cfg(windows)]
    let path_buf = strip_verbatim_prefix(&path_buf);

    Ok(path_buf)
}

/// Remove the `\\?\` verbatim prefix from a path without turning it into a
/// relative path.
///
/// The prefix is dropped by rewriting the path *component by component*, so
/// that the meaning of the remaining components is preserved:
///
/// * `\\?\C:\foo`              -> `C:\foo`            (verbatim disk path)
/// * `\\?\UNC\server\share\foo` -> `\\server\share\foo` (verbatim UNC path)
///
/// Verbatim paths that cannot be expressed without the prefix (for example
/// `\\?\Volume{GUID}\foo`, where `Volume{GUID}` is a device name and not a
/// relative file name) are returned unchanged, and so are all non-verbatim
/// paths such as `\\server\share\foo` or `\\.\COM1`.
///
/// Unlike the previous string trimming, this never goes through
/// `to_string_lossy()`, so paths that are not valid UTF-8 survive unchanged.
#[cfg(windows)]
fn strip_verbatim_prefix(path: &Path) -> PathBuf {
    use std::ffi::OsString;
    use std::path::{Component, Prefix};

    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return path.to_path_buf();
    };

    let has_root = matches!(components.clone().next(), Some(Component::RootDir));
    let mut base = OsString::new();
    // `Prefix::Disk` / `Prefix::UNC` cannot rebuild this prefix: a `Prefix` is a
    // parse label, not the bytes of the path, and `PrefixComponent` has no stable
    // constructor. Writing it out by hand is the only way to drop `\\?\`.
    match prefix.kind() {
        Prefix::VerbatimDisk(drive) => {
            base.push(format!("{}:", drive as char));
            if has_root {
                base.push(r"\");
            }
        }
        Prefix::VerbatimUNC(server, share) => {
            base.push(r"\\");
            base.push(server);
            base.push(r"\");
            base.push(share);
            if has_root {
                base.push(r"\");
            }
        }
        // `Prefix::Verbatim(_)` (device paths like `\\?\Volume{GUID}`) and
        // `Prefix::DeviceNS(_)` cannot be written without their prefix.
        _ => return path.to_path_buf(),
    }

    if has_root {
        // The root separator is already part of `base`, and `join` would append
        // it again; skipping the root component keeps the prefix we just built
        // instead of letting `join` replace it.
        let _ = components.next();
    }
    if components.as_path().is_empty() {
        // `\\?\C:` and `\\?\UNC\server\share`: the verbatim form is the whole
        // path, and joining an empty tail would append a separator the input
        // did not have.
        return PathBuf::from(base);
    }
    Path::new(&base).join(components)
}

pub fn is_existing_directory(path: &Path) -> bool {
    // Note: we do not use `.exists()` here, as `.` always exists, even if
    // the CWD has been deleted.
    path.is_dir() && (path.file_name().is_some() || path.normalize().is_ok())
}

pub fn is_empty(entry: &dir_entry::DirEntry) -> bool {
    if let Some(file_type) = entry.file_type() {
        if file_type.is_dir() {
            if let Ok(mut entries) = fs::read_dir(entry.path()) {
                entries.next().is_none()
            } else {
                false
            }
        } else if file_type.is_file() {
            entry.metadata().map(|m| m.len() == 0).unwrap_or(false)
        } else {
            false
        }
    } else {
        false
    }
}

#[cfg(any(unix, target_os = "redox"))]
pub fn is_block_device(ft: fs::FileType) -> bool {
    ft.is_block_device()
}

#[cfg(windows)]
pub fn is_block_device(_: fs::FileType) -> bool {
    false
}

#[cfg(any(unix, target_os = "redox"))]
pub fn is_char_device(ft: fs::FileType) -> bool {
    ft.is_char_device()
}

#[cfg(windows)]
pub fn is_char_device(_: fs::FileType) -> bool {
    false
}

#[cfg(any(unix, target_os = "redox"))]
pub fn is_socket(ft: fs::FileType) -> bool {
    ft.is_socket()
}

#[cfg(windows)]
pub fn is_socket(_: fs::FileType) -> bool {
    false
}

#[cfg(any(unix, target_os = "redox"))]
pub fn is_pipe(ft: fs::FileType) -> bool {
    ft.is_fifo()
}

#[cfg(windows)]
pub fn is_pipe(_: fs::FileType) -> bool {
    false
}

/// Remove the `./` prefix from a path.
pub fn strip_current_dir(path: &Path) -> &Path {
    path.strip_prefix(".").unwrap_or(path)
}

/// Default value for the path_separator, mainly for MSYS/MSYS2, which set the MSYSTEM
/// environment variable, and we set fd's path separator to '/' rather than Rust's default of '\'.
///
/// Returns Some to use a nonstandard path separator, or None to use rust's default on the target
/// platform.
pub fn default_path_separator() -> Option<String> {
    if cfg!(windows) {
        let msystem = env::var("MSYSTEM").ok()?;
        if !msystem.is_empty() {
            return Some("/".to_owned());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::strip_current_dir;
    use std::path::Path;

    #[test]
    fn strip_current_dir_basic() {
        assert_eq!(strip_current_dir(Path::new("./foo")), Path::new("foo"));
        assert_eq!(strip_current_dir(Path::new("foo")), Path::new("foo"));
        assert_eq!(
            strip_current_dir(Path::new("./foo/bar/baz")),
            Path::new("foo/bar/baz")
        );
        assert_eq!(
            strip_current_dir(Path::new("foo/bar/baz")),
            Path::new("foo/bar/baz")
        );
    }
}

#[cfg(all(test, any(unix, target_os = "redox")))]
mod char_device_8ff8c7b1 {
    use super::{is_block_device, is_char_device};
    use std::env;
    use std::fs;
    use std::os::unix::fs::FileTypeExt;

    /// A known character device (`/dev/null`, present on every Unix system) is
    /// classified as a character device.
    #[test]
    fn char_device_is_reported_as_char_device_8ff8c7b1() {
        let file_type = fs::metadata("/dev/null")
            .expect("metadata of /dev/null")
            .file_type();

        // Sanity check that the fixture is what this test assumes it is.
        assert!(file_type.is_char_device(), "/dev/null is a char device");
        assert!(
            !is_block_device(file_type),
            "/dev/null is not a block device"
        );

        assert!(is_char_device(file_type));
    }

    /// Regular files and directories are not reported as character devices.
    #[test]
    fn non_char_devices_are_not_reported_as_char_devices_8ff8c7b1() {
        // The running test binary is a regular file.
        let regular_file = fs::metadata(env::current_exe().expect("path of the test binary"))
            .expect("metadata of the test binary")
            .file_type();
        assert!(regular_file.is_file());
        assert!(!is_char_device(regular_file));

        let directory = fs::metadata(".")
            .expect("metadata of the current directory")
            .file_type();
        assert!(directory.is_dir());
        assert!(!is_char_device(directory));
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::{absolute_path, strip_verbatim_prefix};
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::path::{Path, PathBuf};

    #[test]
    fn strip_verbatim_prefix_verbatim_disk() {
        assert_eq!(
            strip_verbatim_prefix(Path::new(r"\\?\C:\foo\bar")),
            Path::new(r"C:\foo\bar")
        );
        // A bare drive root keeps its root separator.
        assert_eq!(
            strip_verbatim_prefix(Path::new(r"\\?\C:\")),
            Path::new(r"C:\")
        );
        // Drive-relative verbatim path (`\\?\C:`) must not gain a root.
        assert_eq!(
            strip_verbatim_prefix(Path::new(r"\\?\C:")),
            Path::new(r"C:")
        );
    }

    #[test]
    fn strip_verbatim_prefix_verbatim_unc() {
        let stripped = strip_verbatim_prefix(Path::new(r"\\?\UNC\server\share\foo"));
        assert_eq!(stripped, Path::new(r"\\server\share\foo"));
        // The whole point of the bug: the result must stay absolute.
        assert!(stripped.is_absolute());
        assert_eq!(
            stripped.components().next(),
            Path::new(r"\\server\share\foo").components().next()
        );

        // The shape produced by the old `trim_start_matches(r"\\?\")` code.
        assert_ne!(stripped, Path::new(r"UNC\server\share\foo"));
        assert_ne!(stripped, Path::new(r"\server\share\foo"));
    }

    #[test]
    fn strip_verbatim_prefix_verbatim_unc_without_trailing_path() {
        assert_eq!(
            strip_verbatim_prefix(Path::new(r"\\?\UNC\server\share")),
            Path::new(r"\\server\share")
        );
        // ... and keeps the exact bytes: joining an empty tail would have
        // appended a separator the input did not have.
        assert_eq!(
            strip_verbatim_prefix(Path::new(r"\\?\UNC\server\share"))
                .as_os_str()
                .as_encoded_bytes(),
            Path::new(r"\\server\share").as_os_str().as_encoded_bytes()
        );
        assert_eq!(
            strip_verbatim_prefix(Path::new(r"\\?\UNC\server\share\")),
            Path::new(r"\\server\share\")
        );
    }

    #[test]
    fn strip_verbatim_prefix_leaves_other_paths_alone() {
        // Verbatim device paths cannot be expressed without the prefix.
        let volume = Path::new(r"\\?\Volume{2b1e7a6b-1f2c-4c66-8c47-9b0e0e2f3a11}\foo");
        assert_eq!(strip_verbatim_prefix(volume), volume);
        let pipe = Path::new(r"\\?\pipe\fd");
        assert_eq!(strip_verbatim_prefix(pipe), pipe);

        // Non-verbatim paths are untouched.
        for path in [
            r"C:\foo\bar",
            r"\\server\share\foo",
            r"\\.\COM1",
            r"C:",
            r"foo\bar",
        ] {
            assert_eq!(strip_verbatim_prefix(Path::new(path)), Path::new(path));
        }
    }

    #[test]
    fn absolute_path_keeps_unc_absolute() {
        assert_eq!(
            absolute_path(Path::new(r"\\?\UNC\server\share\foo")).unwrap(),
            Path::new(r"\\server\share\foo")
        );
        assert_eq!(
            absolute_path(Path::new(r"\\?\C:\foo")).unwrap(),
            Path::new(r"C:\foo")
        );
        assert_eq!(
            absolute_path(Path::new(r"\\server\share\foo")).unwrap(),
            Path::new(r"\\server\share\foo")
        );
    }

    #[test]
    fn absolute_path_preserves_non_utf8_paths() {
        // A lone surrogate is not valid UTF-8 but is a valid UTF-16 code unit,
        // and therefore a valid Windows path component. `to_string_lossy()`
        // used to replace it with U+FFFD.
        let mut wide: Vec<u16> = r"\\?\D:\".encode_utf16().collect();
        wide.push(0xD800);
        wide.extend("x".encode_utf16());
        let path = PathBuf::from(OsString::from_wide(&wide));

        let expected = {
            let mut wide: Vec<u16> = r"D:\".encode_utf16().collect();
            wide.push(0xD800);
            wide.extend("x".encode_utf16());
            PathBuf::from(OsString::from_wide(&wide))
        };
        assert_eq!(absolute_path(&path).unwrap(), expected);
        assert_eq!(
            absolute_path(&path).unwrap().as_os_str().as_encoded_bytes(),
            expected.as_os_str().as_encoded_bytes()
        );
    }
}

#[cfg(all(test, unix))]
mod socket_tests_fc65ff22 {
    use super::is_socket;
    use std::fs;
    use std::os::unix::net::UnixListener;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TempDir(PathBuf);

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn is_socket_classifies_unix_socket_fc65ff22() {
        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

        // Keep the bind path short enough for SUN_LEN even when TMPDIR is long.
        let dir_path = PathBuf::from(format!(
            ".fd-is-socket-test-{}-{}",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir_path).expect("failed to create test directory");
        let _guard = TempDir(dir_path.clone());

        let socket_path = dir_path.join("s");
        let _listener =
            UnixListener::bind(&socket_path).expect("failed to bind a Unix domain socket");

        let file_path = dir_path.join("plain.txt");
        fs::write(&file_path, b"contents").expect("failed to create file");
        let subdir_path = dir_path.join("subdir");
        fs::create_dir(&subdir_path).expect("failed to create directory");

        let file_type = |path: &Path| {
            fs::metadata(path)
                .expect("failed to read metadata")
                .file_type()
        };

        assert!(
            is_socket(file_type(&socket_path)),
            "a live Unix domain socket must be reported as a socket"
        );
        assert!(
            !is_socket(file_type(&file_path)),
            "a regular file must not be reported as a socket"
        );
        assert!(
            !is_socket(file_type(&subdir_path)),
            "a directory must not be reported as a socket"
        );
    }
}
