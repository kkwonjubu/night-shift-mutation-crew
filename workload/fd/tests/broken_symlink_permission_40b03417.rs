//! A directory walk must only turn a failed lookup into a "broken symlink"
//! entry when that lookup failed with `NotFound`.
//!
//! `broken_symlink_from_err` classifies the errors reported while walking. Any
//! other failure -- here a `PermissionDenied` raised while following a symlink
//! into a directory that cannot be read -- must be reported to the user as an
//! error instead of being silently converted into a dangling-symlink result.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

const FD_EXE: &str = env!("CARGO_BIN_EXE_fd");

/// Restores the permissions of `path` when dropped, so that a failed assertion
/// cannot leave an unreadable directory behind for the temporary-directory
/// cleanup.
struct RestoreMode {
    path: PathBuf,
}

impl Drop for RestoreMode {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.path, fs::Permissions::from_mode(0o755));
    }
}

/// Run *fd* inside `root` and hand back the raw output.
fn run_fd(root: &Path, args: &[&str]) -> Output {
    Command::new(FD_EXE)
        .current_dir(root)
        .env("LS_COLORS", "")
        .arg("--no-global-ignore-file")
        .args(args)
        .output()
        .expect("fd output")
}

/// The names of the listed entries, without a trailing directory separator.
fn listed_names(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| line.trim_end_matches(std::path::MAIN_SEPARATOR).to_string())
        .collect()
}

/// The name of the entry an error line is about, e.g. `denied` for
/// `[fd error]: ./denied: Permission denied (os error 13)`.
fn error_entry_name(line: &str) -> Option<&str> {
    let message = line.strip_prefix("[fd error]: ")?;
    let (path, _) = message.split_once(':')?;
    Path::new(path).file_name().and_then(|name| name.to_str())
}

/// A symlink into a directory without permissions makes the follow-up lookup fail
/// with `PermissionDenied`. That failure must stay an error: only a lookup failing
/// with `NotFound` is a broken symlink, and the dangling symlink next to it shows
/// that broken-symlink handling still happens for that case.
#[test]
fn permission_denied_is_not_a_broken_symlink_40b03417() {
    // Permission bits are bypassed for root, so the fixture cannot fail.
    if nix::unistd::Uid::current().is_root() {
        return;
    }

    let dir = TempDir::new().expect("create temporary directory");
    let root = dir.path();

    // Positive control: this target genuinely does not exist, so `--follow`
    // reports the link as a broken symlink.
    symlink("missing-target", root.join("dangling")).expect("create dangling symlink");

    // The target of this link exists, but cannot be looked at.
    fs::create_dir(root.join("locked")).expect("create locked directory");
    fs::write(root.join("locked/secret"), b"secret\n").expect("write file in locked directory");
    symlink("locked/secret", root.join("denied")).expect("create symlink into locked directory");

    let restore = RestoreMode {
        path: root.join("locked"),
    };
    fs::set_permissions(&restore.path, fs::Permissions::from_mode(0o000)).expect("chmod 000");

    let output = run_fd(root, &["--follow", "--show-errors"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        output.status.success(),
        "`fd --follow` failed unexpectedly\nstdout:\n---\n{stdout}---\nstderr:\n---\n{stderr}---"
    );

    let names = listed_names(&stdout);

    // Positive control: the dangling symlink is handled as a broken symlink and
    // is part of the results.
    assert!(
        names.iter().any(|name| name == "dangling"),
        "`fd --follow` did not list the dangling symlink `dangling`\nstdout:\n---\n{stdout}---\nstderr:\n---\n{stderr}---"
    );

    // Regression: the link whose target cannot be looked at must not be reported
    // as a (broken) symlink entry.
    assert!(
        !names.iter().any(|name| name == "denied"),
        "`fd --follow` listed `denied`, whose target is unreadable, as a symlink result \
         instead of reporting the permission error\nstdout:\n---\n{stdout}---\nstderr:\n---\n{stderr}---"
    );

    // ... the permission failure is surfaced as an error naming that entry. The
    // message names the operating-system error `EACCES` ("os error 13"); the
    // wording of the description itself is left to the standard library.
    let denied_errors: Vec<&str> = stderr
        .lines()
        .filter(|line| error_entry_name(line) == Some("denied"))
        .collect();

    assert_eq!(
        denied_errors.len(),
        1,
        "expected exactly one error about `denied`\nstdout:\n---\n{stdout}---\nstderr:\n---\n{stderr}---"
    );
    assert!(
        denied_errors[0].contains("os error 13"),
        "the error about `denied` should carry the permission error, got: {:?}",
        denied_errors[0]
    );
}
