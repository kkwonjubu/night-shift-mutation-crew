//! End-to-end checks that per-entry `LS_COLORS` styling actually reaches the
//! output the user sees.
//!
//! `fd` resolves a style for every entry (`DirEntry::style`) and the printer
//! renders the entry's basename with that style. These tests drive the real
//! binary with `--color=always` and a known `LS_COLORS` value, so a regression
//! that drops the resolved style (for example, `DirEntry::style` always
//! returning `None`) shows up as missing escape sequences in stdout.

use std::fs;
use std::path::Path;
use std::process::Command;

/// `LS_COLORS` value used by these tests: paint `*.dat` files in red (`31`).
/// Directory indicators keep the built-in default (`01;34`).
const LS_COLORS_FIXTURE_10E401B1: &str = "*.dat=31";

fn setup_10e401b1() -> tempfile::TempDir {
    let temp_dir = tempfile::Builder::new()
        .prefix("fd-style-10e401b1")
        .tempdir()
        .expect("temporary test directory");

    fs::write(temp_dir.path().join("styled.dat"), b"").expect("write styled.dat");
    fs::write(temp_dir.path().join("plain.txt"), b"").expect("write plain.txt");
    fs::create_dir(temp_dir.path().join("styled_dir")).expect("create styled_dir");

    temp_dir
}

/// Run `fd` with colors forced on and capture stdout as a string.
fn run_fd_colorized_10e401b1(root: &Path, pattern: &str) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_fd"))
        .current_dir(root)
        .env("LS_COLORS", LS_COLORS_FIXTURE_10E401B1)
        .env_remove("NO_COLOR")
        .arg("--color=always")
        .arg("--no-global-ignore-file")
        .arg(pattern)
        .output()
        .expect("failed to run fd");

    assert!(
        output.status.success(),
        "`fd --color=always {pattern}` failed.\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );

    String::from_utf8(output.stdout).expect("fd produced non-UTF-8 output")
}

#[test]
fn file_entry_uses_ls_colors_extension_rule_10e401b1() {
    let temp_dir = setup_10e401b1();

    let stdout = run_fd_colorized_10e401b1(temp_dir.path(), r"^styled\.dat$");

    assert_eq!(
        stdout, "\u{1b}[31mstyled.dat\u{1b}[0m\n",
        "a *.dat file must be printed with the red style from LS_COLORS, \
         not as unstyled text"
    );
}

#[test]
fn directory_entry_uses_ls_colors_directory_rule_10e401b1() {
    let temp_dir = setup_10e401b1();

    let stdout = run_fd_colorized_10e401b1(temp_dir.path(), "^styled_dir$");

    // The directory's own name is styled through the entry style, while the
    // trailing path separator is painted separately by the printer.
    assert_eq!(
        stdout, "\u{1b}[1;34mstyled_dir\u{1b}[0m\u{1b}[1;34m/\u{1b}[0m\n",
        "a directory must be printed with the directory style from LS_COLORS, \
         not as unstyled text"
    );
}

#[test]
fn unstyled_entry_has_no_escape_sequences_10e401b1() {
    let temp_dir = setup_10e401b1();

    let stdout = run_fd_colorized_10e401b1(temp_dir.path(), r"^plain\.txt$");

    // Complementary check: a file that no LS_COLORS rule matches must stay
    // plain, so the tests above are asserting the *entry* style and not some
    // blanket colorization.
    assert_eq!(stdout, "plain.txt\n");
}
