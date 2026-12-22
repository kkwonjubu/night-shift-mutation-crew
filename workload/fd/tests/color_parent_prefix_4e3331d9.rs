//! `fd --color=always` must print and colorize the parent-directory prefix of
//! entries that live below an explicit search path.
//!
//! `print_entry_colorized` splits the displayed path at the parent prefix and
//! paints that prefix with the directory style before painting the basename.
//! If the `offset > 0` branch is inverted, the prefix is silently dropped and
//! only the basename is printed.

use std::fs;
use std::path::Path;
use std::process::Command;

use tempfile::TempDir;

const FD_EXE: &str = env!("CARGO_BIN_EXE_fd");

const LS_COLORS: &str = "di=01;34:fi=01;37";
const DIR_COLOR: &str = "\u{1b}[1;34m";
const FILE_COLOR: &str = "\u{1b}[1;37m";
const RESET: &str = "\u{1b}[0m";

fn colorized_listing(dir: &Path, args: &[&str]) -> String {
    let output = Command::new(FD_EXE)
        .current_dir(dir)
        .env("LS_COLORS", LS_COLORS)
        .env("TERM", "xterm-256color")
        .env_remove("NO_COLOR")
        .args(["--no-global-ignore-file", "--color=always"])
        .args(args)
        .output()
        .expect("run fd");

    assert!(
        output.status.success(),
        "`fd --color=always` failed\nstderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );

    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn color_always_paints_parent_prefix_of_search_path_4e3331d9() {
    let dir = TempDir::new().expect("create temporary directory");
    let root = dir.path();

    fs::create_dir(root.join("one")).expect("create search directory");
    fs::write(root.join("one/b.foo"), b"hello\n").expect("write regular file");

    let stdout = colorized_listing(root, &[".", "one"]);

    let expected = format!("{DIR_COLOR}one/{RESET}{FILE_COLOR}b.foo{RESET}\n");
    assert_eq!(
        stdout, expected,
        "the parent directory prefix must be printed with the directory color before the file name"
    );
}

#[test]
fn color_always_paints_nested_parent_prefix_4e3331d9() {
    let dir = TempDir::new().expect("create temporary directory");
    let root = dir.path();

    fs::create_dir_all(root.join("one/two")).expect("create nested search directory");
    fs::write(root.join("one/two/c.foo"), b"hello\n").expect("write regular file");

    let stdout = colorized_listing(root, &[".", "one/two"]);

    let expected = format!("{DIR_COLOR}one/two/{RESET}{FILE_COLOR}c.foo{RESET}\n");
    assert_eq!(
        stdout, expected,
        "a nested parent prefix must be printed as one directory-colored segment"
    );
}
