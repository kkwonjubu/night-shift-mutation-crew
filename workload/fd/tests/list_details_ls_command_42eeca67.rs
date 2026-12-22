//! `fd --list-details` must spawn the directory-listing command that its
//! platform selection logic picked, with the flags that selection implies.
//!
//! On macOS/DragonFlyBSD/FreeBSD, `gls` is preferred; when it is absent fd falls
//! back to the BSD `ls` and, if the listing is colored, must add `-G` (the BSD
//! color flag, which NetBSD's and OpenBSD's `ls` lack). A stub `ls` first on
//! `PATH` records the argv fd actually spawns, so a branch that drops `-G` for
//! colored output is observable as a different command line.

#![cfg(all(
    unix,
    any(target_os = "macos", target_os = "dragonfly", target_os = "freebsd")
))]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const FD_EXE: &str = env!("CARGO_BIN_EXE_fd");

/// Build a scratch tree whose `bin/ls` is a stub that appends its arguments to
/// the file named by `FD_LS_ARGV_FILE` and prints a marker line. `PATH` is
/// pointed only at that directory, so the `gls` probe fails and fd takes the
/// BSD `ls` fallback deterministically.
fn setup_stub_ls() -> (tempfile::TempDir, PathBuf) {
    let work = tempfile::Builder::new()
        .prefix("fd-ls-cmd")
        .tempdir()
        .expect("failed to create temporary directory");
    let bin = work.path().join("bin");
    fs::create_dir(&bin).expect("failed to create stub bin directory");

    let record = work.path().join("ls-argv.txt");
    let stub = bin.join("ls");
    fs::write(
        &stub,
        "#!/bin/sh\nprintf '%s\\n' \"$@\" >> \"$FD_LS_ARGV_FILE\"\necho \"stub-ls-ran\"\n",
    )
    .expect("failed to write ls stub");
    fs::set_permissions(&stub, fs::Permissions::from_mode(0o755))
        .expect("failed to make ls stub executable");

    fs::write(work.path().join("a.foo"), b"contents\n").expect("failed to create fixture file");

    (work, record)
}

/// Run `fd --list-details <color>` over the fixture and return fd's own output
/// plus the argv lines recorded by the stub `ls`.
fn run_list_details(work: &Path, record: &Path, color: &str) -> (Output, Vec<String>) {
    let _ = fs::remove_file(record);

    let output = Command::new(FD_EXE)
        .current_dir(work)
        .env("PATH", work.join("bin"))
        .env("FD_LS_ARGV_FILE", record)
        .env_remove("NO_COLOR")
        .args([
            "--no-global-ignore-file",
            "--list-details",
            color,
            "^a\\.foo$",
        ])
        .output()
        .expect("failed to run fd");

    let argv = fs::read_to_string(record)
        .unwrap_or_default()
        .lines()
        .map(|line| line.to_string())
        .collect();

    (output, argv)
}

/// Colored listing details on the BSD-`ls` fallback must ask `ls` for long,
/// human-readable, directory-only output *with color* (`-G`), and must actually
/// run that command to completion.
#[test]
fn colored_list_details_uses_bsd_ls_with_color_flag_42eeca67() {
    let (work, record) = setup_stub_ls();

    let (output, argv) = run_list_details(work.path(), &record, "--color=always");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(output.status.success(), "fd failed: {stderr}");
    assert!(
        stdout.contains("stub-ls-ran"),
        "the stub ls should have produced the listing, got {stdout:?}, stderr: {stderr}"
    );
    assert!(
        argv.len() >= 4,
        "expected the listing command to be spawned with flags, got {argv:?}"
    );
    assert_eq!(
        &argv[..4],
        ["-l", "-h", "-d", "-G"],
        "colored --list-details must run `ls -l -h -d -G` on the BSD fallback, got {argv:?}"
    );
    assert!(
        argv.iter().any(|arg| arg.contains("a.foo")),
        "the matched path must be passed to the listing command, got {argv:?}"
    );
}

/// Uncolored listing details must not pass the color flag, so the same stub
/// reports only the plain long-format flags.
#[test]
fn uncolored_list_details_omits_color_flag_42eeca67() {
    let (work, record) = setup_stub_ls();

    let (output, argv) = run_list_details(work.path(), &record, "--color=never");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(output.status.success(), "fd failed: {stderr}");
    assert!(
        stdout.contains("stub-ls-ran"),
        "the stub ls should have produced the listing, got {stdout:?}, stderr: {stderr}"
    );
    assert_eq!(
        &argv[..3],
        ["-l", "-h", "-d"],
        "uncolored --list-details must run `ls -l -h -d` on the BSD fallback, got {argv:?}"
    );
    assert!(
        !argv.iter().any(|arg| arg == "-G"),
        "`-G` must only be passed when the listing is colored, got {argv:?}"
    );
}
