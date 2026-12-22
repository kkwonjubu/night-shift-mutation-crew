//! Colorized listings must attribute the path separator to the parent
//! directory, not to the entry's own name.
//!
//! `print_entry_colorized` styles the parent component with the directory color
//! and the basename with the entry's own color. The separator(s) between them
//! are part of the directory-styled prefix, so the escape sequences must wrap
//! `parent/` as a whole and then the bare basename. If the walk over those
//! separators does not advance, the separator is emitted inside the basename's
//! color (or, with `--path-separator`, not translated at all), which is visible
//! in the raw bytes users pipe into pagers and `fzf`.

use std::fs;
use std::path::Path;
use std::process::Command;

/// Deterministic colors: directories blue, `*.dat` files red.
const LS_COLORS_FIXTURE_2F9271DB: &str = "di=01;34:*.dat=31";
const DIR_STYLE_2F9271DB: &str = "\u{1b}[1;34m";
const FILE_STYLE_2F9271DB: &str = "\u{1b}[31m";
const RESET_2F9271DB: &str = "\u{1b}[0m";

/// A tree with a one-level and a two-level nesting, so the accumulated parent
/// prefix is exercised with one and with several path components.
fn setup_2f9271db() -> tempfile::TempDir {
    let temp_dir = tempfile::Builder::new()
        .prefix("fd-color-nested-2f9271db")
        .tempdir()
        .expect("temporary test directory");

    fs::create_dir_all(temp_dir.path().join("a").join("b")).expect("create nested directories");
    fs::create_dir(temp_dir.path().join("sub")).expect("create sub");
    fs::write(temp_dir.path().join("sub").join("inner.dat"), b"").expect("write inner.dat");
    fs::write(temp_dir.path().join("a").join("b").join("deep.dat"), b"").expect("write deep.dat");

    temp_dir
}

/// Run `fd` with colors forced on and capture stdout verbatim.
fn run_fd_colorized_2f9271db(root: &Path, args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_fd"))
        .current_dir(root)
        .env("LS_COLORS", LS_COLORS_FIXTURE_2F9271DB)
        .env("TERM", "xterm-256color")
        .env_remove("NO_COLOR")
        .arg("--color=always")
        .arg("--no-global-ignore-file")
        .args(args)
        .output()
        .expect("failed to run fd");

    assert!(
        output.status.success(),
        "`fd --color=always {args:?}` failed.\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );

    String::from_utf8(output.stdout).expect("fd produced non-UTF-8 output")
}

/// The visible path with the escape sequences this test knows about removed.
fn visible_text_2f9271db(stdout: &str) -> String {
    stdout
        .replace(DIR_STYLE_2F9271DB, "")
        .replace(FILE_STYLE_2F9271DB, "")
        .replace(RESET_2F9271DB, "")
}

/// A file one level down is printed as a directory-styled `sub/` followed by a
/// red `inner.dat`: the separator belongs to the parent, so the reset that ends
/// the directory color comes *after* the slash.
#[test]
fn nested_entry_separator_is_directory_colored_2f9271db() {
    let temp_dir = setup_2f9271db();

    let stdout = run_fd_colorized_2f9271db(temp_dir.path(), &[r"^inner\.dat$"]);

    assert_eq!(
        stdout,
        format!(
            "{DIR_STYLE_2F9271DB}sub/{RESET_2F9271DB}{FILE_STYLE_2F9271DB}inner.dat{RESET_2F9271DB}\n"
        ),
        "the separator between the parent directory and the entry must be \
         colored with the directory style, not folded into the entry's color"
    );
    assert_eq!(
        visible_text_2f9271db(&stdout),
        "sub/inner.dat\n",
        "stripping the colors must leave the plain path unchanged"
    );
}

/// The same holds for a parent path with several components: the whole
/// directory prefix, including its trailing separator, is directory-colored.
#[test]
fn deeply_nested_entry_separator_is_directory_colored_2f9271db() {
    let temp_dir = setup_2f9271db();

    let stdout = run_fd_colorized_2f9271db(temp_dir.path(), &[r"^deep\.dat$"]);

    assert_eq!(
        stdout,
        format!(
            "{DIR_STYLE_2F9271DB}a/b/{RESET_2F9271DB}{FILE_STYLE_2F9271DB}deep.dat{RESET_2F9271DB}\n"
        ),
        "every directory component and the separator after them must be \
         directory-colored as one run"
    );
    assert_eq!(visible_text_2f9271db(&stdout), "a/b/deep.dat\n");
}

/// With `--path-separator`, the separator between the colored parent and the
/// entry must be the configured one. If it ends up on the basename side it is
/// never translated, so a raw `/` leaks into output meant for another separator.
#[test]
fn nested_entry_honors_configured_path_separator_2f9271db() {
    let temp_dir = setup_2f9271db();

    let stdout =
        run_fd_colorized_2f9271db(temp_dir.path(), &["--path-separator=:", r"^inner\.dat$"]);

    assert_eq!(
        stdout,
        format!(
            "{DIR_STYLE_2F9271DB}sub:{RESET_2F9271DB}{FILE_STYLE_2F9271DB}inner.dat{RESET_2F9271DB}\n"
        ),
        "a custom path separator must replace the separator between parent and \
         entry, with the directory color ending after it"
    );
    assert!(
        !stdout.contains('/'),
        "no raw `/` may remain in the colorized output: {stdout:?}"
    );
    assert_eq!(visible_text_2f9271db(&stdout), "sub:inner.dat\n");
}
