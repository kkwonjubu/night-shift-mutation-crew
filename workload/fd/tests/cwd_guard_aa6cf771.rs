//! Black-box behaviour of the startup guard on the process's current working
//! directory (see `ensure_current_directory_exists` in `src/cli.rs`).
//!
//! `fd` must refuse to start when it is launched from a directory that no
//! longer exists, instead of silently continuing with a bogus search path.
#![cfg(all(unix, not(target_os = "illumos")))]

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

const FD_EXE: &str = env!("CARGO_BIN_EXE_fd");

/// The full diagnostic printed by an unmodified `fd` for a vanished cwd.
const MISSING_CWD_ERROR: &str =
    "[fd error]: Could not retrieve current directory (has it been deleted?).";

/// Run `fd query` from `dir` after that directory has been removed.
///
/// `Command::current_dir` cannot point at a directory that does not exist, so a
/// shell enters the directory, removes it and then becomes `fd`; the child
/// therefore inherits a cwd that is already gone.
fn run_fd_in_deleted_cwd(dir: &Path) -> Output {
    let script = r#"
        cd "$1" || exit 90
        rmdir "$1" || exit 91
        exec "$2" query
    "#;

    Command::new("sh")
        .arg("-c")
        .arg(script)
        .arg("sh")
        .arg(dir)
        .arg(FD_EXE)
        .output()
        .expect("failed to run fd through a shell")
}

fn stderr_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// A deleted working directory must abort the run with the cwd diagnostic and a
/// failure exit code, and must not emit any search results.
#[test]
fn missing_current_directory_is_reported_aa6cf771() {
    let temp = tempfile::tempdir().expect("temp dir");
    let vanished = temp.path().join("vanished");
    fs::create_dir(&vanished).expect("create directory");

    let output = run_fd_in_deleted_cwd(&vanished);

    assert!(
        !vanished.exists(),
        "test setup: the working directory should have been removed"
    );
    assert!(
        !matches!(output.status.code(), Some(90) | Some(91)),
        "test setup: could not enter/remove the temporary directory"
    );

    assert_eq!(
        output.status.code(),
        Some(1),
        "fd must exit with a failure code when the cwd is gone; stderr: {:?}",
        stderr_of(&output)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "",
        "fd must not print search results before reporting the missing cwd"
    );
    assert_eq!(
        stderr_of(&output).trim_end(),
        MISSING_CWD_ERROR,
        "fd must report the missing current directory"
    );
}

/// Regression guard: a normal run from an existing directory still succeeds, so
/// the previous test isolates the missing-cwd case rather than startup in
/// general.
#[test]
fn existing_current_directory_still_searches_aa6cf771() {
    let temp = tempfile::tempdir().expect("temp dir");
    fs::write(temp.path().join("visible.foo"), b"").expect("write file");

    let output = Command::new(FD_EXE)
        .current_dir(temp.path())
        .arg("visible.foo")
        .output()
        .expect("failed to run fd");

    assert!(
        output.status.success(),
        "fd should succeed from an existing directory; stderr: {:?}",
        stderr_of(&output)
    );
    assert_eq!(stderr_of(&output), "", "no diagnostic expected");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim_end(),
        "visible.foo",
        "fd should list the file from the current directory"
    );
}
