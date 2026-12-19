//! Integration test for character-device classification.
//!
//! `fd --type char-device` must report a real character device (`/dev/null` on
//! Unix) and must not report ordinary files or directories.

#![cfg(unix)]

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

const FD_EXE: &str = env!("CARGO_BIN_EXE_fd");

fn run_fd(args: &[&str]) -> Output {
    Command::new(FD_EXE)
        .args(args)
        .output()
        .expect("failed to run fd")
}

fn stdout_lines(output: &Output) -> Vec<String> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| line.to_string())
        .collect()
}

/// `/dev/null` is the canonical character device, so filtering by
/// `--type char-device` must find it.
#[test]
fn finds_dev_null_as_char_device_8ff8c7b1() {
    assert!(
        Path::new("/dev/null").exists(),
        "/dev/null should exist on unix"
    );

    let output = run_fd(&[
        "--type",
        "char-device",
        "--max-depth",
        "1",
        "^null$",
        "/dev",
    ]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(output.status.success(), "fd failed: {stderr}");
    assert_eq!(
        stdout_lines(&output),
        vec!["/dev/null".to_string()],
        "fd --type char-device should find /dev/null, stderr: {stderr}"
    );

    // A block-device filter must not report a character device as one.
    let output = run_fd(&[
        "--type",
        "block-device",
        "--max-depth",
        "1",
        "^null$",
        "/dev",
    ]);
    assert!(
        output.status.success(),
        "fd failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        stdout_lines(&output).is_empty(),
        "/dev/null is not a block device"
    );
}

/// Negative control: regular files and directories are never reported as
/// character devices.
#[test]
fn regular_files_and_directories_are_not_char_devices_8ff8c7b1() {
    let temp_dir = tempfile::tempdir().expect("failed to create temporary directory");
    fs::write(temp_dir.path().join("regular.txt"), b"contents\n")
        .expect("failed to create temporary file");
    fs::create_dir(temp_dir.path().join("subdir")).expect("failed to create directory");

    let root = temp_dir.path().to_str().expect("utf-8 temporary path");
    let output = run_fd(&["--type", "char-device", ".", root]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(output.status.success(), "fd failed: {stderr}");
    assert!(
        stdout_lines(&output).is_empty(),
        "no entry in a plain temporary directory is a character device, got {:?}",
        String::from_utf8_lossy(&output.stdout)
    );

    // Sanity check that the same tree is otherwise traversed and reported.
    let output = run_fd(&["^regular\\.txt$", root]);
    assert!(
        stdout_lines(&output)
            .iter()
            .any(|line| line.ends_with("regular.txt")),
        "regular.txt should be searchable"
    );
}
