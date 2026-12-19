//! Regression tests for colouring entries by their on-disk file type.
//!
//! `DirEntry` implements `lscolors::Colorable`, and the `file_type()` reported by
//! that trait decides which LS_COLORS indicator (`fi`, `ex`, `ln`, `pi`, `di`, …)
//! is used for an entry's name. If it reports `None` instead of the real type,
//! every entry falls back to the plain regular-file style, so executables,
//! symlinks, FIFOs and directories all come out in the same colour.

#[cfg(unix)]
mod colors_by_file_type_29e0cbeb {
    use std::ffi::CString;
    use std::fs;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::Path;
    use std::process::Command;

    /// A fixed palette, so the expected SGR sequence for each file type is
    /// known exactly and does not depend on the host's LS_COLORS.
    const LS_COLORS: &str = "no=90:fi=31:di=34:ln=36:or=35:ex=32:pi=33:so=37:bd=38:cd=39";

    const PLAIN_FILE: &str = "\x1b[31m";
    const DIRECTORY: &str = "\x1b[34m";
    const SYMLINK: &str = "\x1b[36m";
    const EXECUTABLE: &str = "\x1b[32m";
    const FIFO: &str = "\x1b[33m";

    fn mkfifo(path: &Path) {
        let c_path = CString::new(path.as_os_str().as_bytes()).expect("path without NUL");
        let rc = unsafe { libc::mkfifo(c_path.as_ptr(), 0o644) };
        assert_eq!(rc, 0, "mkfifo({}) failed", path.display());
    }

    /// Create a directory holding one entry of each file type that LS_COLORS
    /// can style, all with names that match no name or suffix rule.
    fn fixture() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("temporary directory");
        let root = dir.path();

        fs::write(root.join("plain_29e0cbeb"), "content").expect("plain file");
        fs::write(root.join("exec_29e0cbeb"), "#!/bin/sh\n").expect("executable file");
        let exec_path = root.join("exec_29e0cbeb");
        let mut perms = fs::metadata(&exec_path).expect("metadata").permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&exec_path, perms).expect("make the file executable");
        symlink("plain_29e0cbeb", root.join("link_29e0cbeb")).expect("symlink");
        mkfifo(&root.join("fifo_29e0cbeb"));
        fs::create_dir(root.join("dir_29e0cbeb")).expect("directory");

        dir
    }

    /// Run `fd` in `root` with colours forced on and return its raw output.
    fn listing(root: &Path) -> String {
        let output = Command::new(env!("CARGO_BIN_EXE_fd"))
            .current_dir(root)
            .env("LS_COLORS", LS_COLORS)
            .env("XDG_CONFIG_HOME", root.join("xdg-config"))
            .env_remove("NO_COLOR")
            .args(["--color=always", "--no-global-ignore-file", "."])
            .output()
            .expect("failed to run fd");

        assert!(
            output.status.success(),
            "fd failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        String::from_utf8(output.stdout).expect("fd output should be valid UTF-8")
    }

    /// The escape sequence(s) `fd` printed immediately before `name`.
    fn prefix_for(stdout: &str, name: &str) -> String {
        let line = stdout
            .lines()
            .find(|line| line.contains(name))
            .unwrap_or_else(|| panic!("no output line for {name:?}; output was:\n{stdout:?}"));
        let idx = line.find(name).expect("name should appear in its own line");
        line[..idx].to_string()
    }

    #[test]
    fn entry_name_color_follows_file_type_29e0cbeb() {
        let dir = fixture();
        let stdout = listing(dir.path());

        assert_eq!(PLAIN_FILE, prefix_for(&stdout, "plain_29e0cbeb"));
        assert_eq!(EXECUTABLE, prefix_for(&stdout, "exec_29e0cbeb"));
        assert_eq!(SYMLINK, prefix_for(&stdout, "link_29e0cbeb"));
        assert_eq!(FIFO, prefix_for(&stdout, "fifo_29e0cbeb"));
        assert_eq!(DIRECTORY, prefix_for(&stdout, "dir_29e0cbeb"));
    }

    #[test]
    fn plain_file_color_not_used_for_other_types_29e0cbeb() {
        let dir = fixture();
        let stdout = listing(dir.path());

        let plain = prefix_for(&stdout, "plain_29e0cbeb");
        for name in [
            "exec_29e0cbeb",
            "link_29e0cbeb",
            "fifo_29e0cbeb",
            "dir_29e0cbeb",
        ] {
            let prefix = prefix_for(&stdout, name);
            assert!(
                !prefix.is_empty(),
                "{name} was printed without any colour, but LS_COLORS has a style for its type"
            );
            assert_ne!(
                plain, prefix,
                "{name} was printed in the plain regular-file colour ({prefix:?})"
            );
        }
    }
}
