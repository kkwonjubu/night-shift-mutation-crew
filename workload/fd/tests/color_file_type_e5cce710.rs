//! `fd --color=always` must color entries according to their real on-disk
//! metadata.
//!
//! `print_entry_colorized` asks `lscolors` for a style via
//! `DirEntry`'s `lscolors::Colorable` implementation, which supplies
//! `file_type()` and `metadata()`. A few indicators (`ex`, `mh`, `su`, `sg`,
//! `ow`, ...) cannot be derived from the file type alone: they need the
//! permission bits and link count from `metadata()`. If `metadata()` yields
//! nothing, those entries silently degrade to the plain regular-file color.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::Command;

use tempfile::TempDir;

const FD_EXE: &str = env!("CARGO_BIN_EXE_fd");

/// Deterministic colors: each interesting file class gets a distinct
/// foreground color.
const TYPE_LS_COLORS: &str = "di=01;34:ln=01;36:ex=01;32:fi=01;37";
const HARDLINK_LS_COLORS: &str = "mh=01;35:fi=01;37";

const DIR_COLOR: &str = "\u{1b}[1;34m";
const LINK_COLOR: &str = "\u{1b}[1;36m";
const EXEC_COLOR: &str = "\u{1b}[1;32m";
const HARDLINK_COLOR: &str = "\u{1b}[1;35m";
const FILE_COLOR: &str = "\u{1b}[1;37m";

/// Run a colorized listing inside `dir` and return its stdout.
fn colorized_listing(dir: &Path, ls_colors: &str) -> String {
    let output = Command::new(FD_EXE)
        .current_dir(dir)
        .env("LS_COLORS", ls_colors)
        .env("TERM", "xterm-256color")
        .env_remove("NO_COLOR")
        .args(["--no-global-ignore-file", "--color=always"])
        .output()
        .expect("run fd");

    assert!(
        output.status.success(),
        "`fd --color=always` failed\nstderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );

    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Return the single output line that names `name`.
fn line_for<'a>(stdout: &'a str, name: &str) -> &'a str {
    let mut matches = stdout.lines().filter(|line| line.contains(name));
    let line = matches
        .next()
        .unwrap_or_else(|| panic!("`fd` printed no entry named {name:?}\nstdout:\n{stdout}"));
    assert!(
        matches.next().is_none(),
        "`fd` printed more than one entry named {name:?}\nstdout:\n{stdout}"
    );
    line
}

/// Assert that the `name` on `line` is immediately preceded by the SGR color
/// escape `color`, i.e. the entry itself was painted with that class color.
fn assert_painted_with(line: &str, name: &str, color: &str) {
    let painted = format!("{color}{name}");
    assert!(
        line.contains(&painted),
        "expected {name:?} to be colored with {color:?}, got line {line:?}"
    );
}

/// A listing separates directories, executables, symlinks and regular files
/// into their own colors. The executable case is the one that depends on
/// `metadata()`: only the permission bits say that `exec.sh` is executable.
#[test]
fn color_always_colors_file_classes_e5cce710() {
    let dir = TempDir::new().expect("create temporary directory");
    let root = dir.path();

    fs::create_dir(root.join("subdir")).expect("create subdirectory");
    fs::write(root.join("plain.txt"), b"hello\n").expect("write regular file");
    fs::write(root.join("exec.sh"), b"#!/bin/sh\nexit 0\n").expect("write executable");
    fs::set_permissions(root.join("exec.sh"), fs::Permissions::from_mode(0o755))
        .expect("chmod executable");
    symlink("plain.txt", root.join("link.txt")).expect("create symlink");

    let stdout = colorized_listing(root, TYPE_LS_COLORS);

    let dir_line = line_for(&stdout, "subdir");
    assert_painted_with(dir_line, "subdir", DIR_COLOR);

    let link_line = line_for(&stdout, "link.txt");
    assert_painted_with(link_line, "link.txt", LINK_COLOR);

    let plain_line = line_for(&stdout, "plain.txt");
    assert_painted_with(plain_line, "plain.txt", FILE_COLOR);

    // An executable must not look like a plain file: this is decided by the
    // permission bits, which are only reachable through `metadata()`.
    let exec_line = line_for(&stdout, "exec.sh");
    assert_painted_with(exec_line, "exec.sh", EXEC_COLOR);
}

/// A regular file with more than one hard link is drawn with the multi-hard-link
/// color. The link count is only visible through `metadata()`, so without it the
/// file falls back to the regular-file color.
#[test]
fn color_always_marks_multiple_hard_links_e5cce710() {
    let dir = TempDir::new().expect("create temporary directory");
    let root = dir.path();

    fs::write(root.join("one.txt"), b"linked\n").expect("write regular file");
    fs::hard_link(root.join("one.txt"), root.join("two.txt")).expect("create hard link");

    let stdout = colorized_listing(root, HARDLINK_LS_COLORS);

    let one_line = line_for(&stdout, "one.txt");
    assert_painted_with(one_line, "one.txt", HARDLINK_COLOR);

    let two_line = line_for(&stdout, "two.txt");
    assert_painted_with(two_line, "two.txt", HARDLINK_COLOR);
}
