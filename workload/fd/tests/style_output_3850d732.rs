//! Behavioral tests for how `fd` styles its output.
//!
//! The tests run the real binary with a custom `LS_COLORS` configuration and
//! inspect the escape sequences it writes. Each entry has to be rendered with
//! the style the user configured for its type or extension, so an entry that
//! loses its configured style is visible in the captured output.

#![cfg(unix)]

mod style_output_3850d732 {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    fn fd_exe() -> PathBuf {
        PathBuf::from(env!("CARGO_BIN_EXE_fd"))
    }

    /// Create a directory with one entry of each kind we style below: a
    /// directory, an executable file, a file with a known extension and an
    /// ordinary file that no rule matches.
    fn create_fixture() -> tempfile::TempDir {
        let temp_dir = tempfile::Builder::new()
            .prefix("fd-style-tests")
            .tempdir()
            .expect("temporary directory");
        let root = temp_dir.path();

        fs::create_dir(root.join("magenta_dir")).expect("create directory");
        fs::write(root.join("red.foo"), b"").expect("create file");
        fs::write(root.join("plain.txt"), b"").expect("create file");

        let executable = root.join("green_exec");
        fs::write(&executable, b"").expect("create file");
        let mut permissions = fs::metadata(&executable).expect("metadata").permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&executable, permissions).expect("set permissions");

        temp_dir
    }

    /// Run `fd` in `root` with the given `LS_COLORS` and return its stdout.
    fn run_fd(root: &Path, ls_colors: &str) -> String {
        let output = Command::new(fd_exe())
            .current_dir(root)
            .env("LS_COLORS", ls_colors)
            .env_remove("NO_COLOR")
            .args(["--color", "always", "--no-global-ignore-file", "."])
            .output()
            .expect("run fd");

        assert!(
            output.status.success(),
            "`fd` did not exit successfully, stderr:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("utf-8 output")
    }

    /// Find the output line that prints the given entry and report it in the
    /// assertion message of a failing expectation.
    fn styled_output_for<'a>(stdout: &'a str, name: &str) -> &'a str {
        stdout
            .lines()
            .find(|line| line.contains(name))
            .unwrap_or_else(|| panic!("no output line for {name:?} in {stdout:?}"))
    }

    #[test]
    fn configured_styles_are_rendered_3850d732() {
        let temp_dir = create_fixture();
        let stdout = run_fd(temp_dir.path(), "di=35:ex=32:*.foo=31");

        // A directory uses the `di` style (magenta).
        assert!(
            styled_output_for(&stdout, "magenta_dir").contains("\x1b[35mmagenta_dir\x1b[0m"),
            "directory was not printed in the configured magenta style: {stdout:?}"
        );

        // An executable file uses the `ex` style (green).
        assert!(
            styled_output_for(&stdout, "green_exec").contains("\x1b[32mgreen_exec\x1b[0m"),
            "executable was not printed in the configured green style: {stdout:?}"
        );

        // A file with a matching extension uses the `*.foo` style (red).
        assert!(
            styled_output_for(&stdout, "red.foo").contains("\x1b[31mred.foo\x1b[0m"),
            "*.foo file was not printed in the configured red style: {stdout:?}"
        );

        // No rule matches this file, so it must stay unstyled.
        assert_eq!(
            styled_output_for(&stdout, "plain.txt"),
            "plain.txt",
            "file without a configured style must not be colorized: {stdout:?}"
        );
    }

    #[test]
    fn styles_follow_ls_colors_configuration_3850d732() {
        let temp_dir = create_fixture();
        let stdout = run_fd(temp_dir.path(), "di=36:*.foo=33");

        // The same entries are now rendered with the newly configured colors.
        assert!(
            styled_output_for(&stdout, "magenta_dir").contains("\x1b[36mmagenta_dir\x1b[0m"),
            "directory did not use the reconfigured cyan style: {stdout:?}"
        );
        assert!(
            styled_output_for(&stdout, "red.foo").contains("\x1b[33mred.foo\x1b[0m"),
            "*.foo file did not use the reconfigured yellow style: {stdout:?}"
        );

        // Colors from the previous configuration must not leak in.
        assert!(
            !stdout.contains("\x1b[35m") && !stdout.contains("\x1b[31m"),
            "output used colors that are not part of the configuration: {stdout:?}"
        );
    }
}
