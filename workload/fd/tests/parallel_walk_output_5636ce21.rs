//! End-to-end checks that a quick parallel scan reports every match exactly once and in
//! path order.
//!
//! `fd` buffers the results of a search that finishes quickly and sorts them before it
//! prints them, so the user sees a stable, sorted listing however the worker threads
//! happened to interleave. These tests drive the real binary with several threads over a
//! tree whose traversal order differs from its path order.

use std::fs;
use std::path::Path;
use std::process::Command;

/// Create the fixture tree: three directories (created out of name order), each holding
/// files created out of name order plus a nested directory, so that neither the order the
/// directory entries come back in nor the order the workers report them in is sorted.
fn fixture_tree_5636ce21() -> tempfile::TempDir {
    let temp_dir = tempfile::Builder::new()
        .prefix("fd-parallel-walk-5636ce21")
        .tempdir()
        .expect("temporary test directory");

    for dir in ["cd", "ad", "bd"] {
        let dir_path = temp_dir.path().join(dir);
        fs::create_dir(&dir_path).expect("create fixture directory");
        for name in ["f3", "f0", "f4", "f1", "f5", "f2"] {
            fs::write(dir_path.join(name), b"").expect("write fixture file");
        }
        let nested = dir_path.join("inner");
        fs::create_dir(&nested).expect("create nested fixture directory");
        for name in ["g2", "g0", "g1"] {
            fs::write(nested.join(name), b"").expect("write nested fixture file");
        }
    }

    temp_dir
}

/// Every file of the fixture tree, relative to its root, in path order.
fn expected_files_5636ce21() -> Vec<String> {
    let mut expected = Vec::new();
    for dir in ["ad", "bd", "cd"] {
        for name in ["f0", "f1", "f2", "f3", "f4", "f5"] {
            expected.push(format!("{dir}/{name}"));
        }
        for name in ["g0", "g1", "g2"] {
            expected.push(format!("{dir}/inner/{name}"));
        }
    }
    expected
}

/// Run `fd` from `root` with several threads, keeping the results buffered until the
/// search is over so that they can be printed in path order.
fn run_fd_5636ce21(root: &Path) -> Vec<String> {
    let output = Command::new(env!("CARGO_BIN_EXE_fd"))
        .current_dir(root)
        .env("LS_COLORS", "")
        .arg("--no-global-ignore-file")
        .args(["--threads", "4"])
        .args(["--max-buffer-time", "600000"])
        .args(["--type", "file"])
        .output()
        .expect("fd output");

    assert_eq!(
        output.status.code(),
        Some(0),
        "fd did not finish successfully; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    String::from_utf8(output.stdout)
        .expect("printed paths are valid UTF-8")
        .lines()
        .map(str::to_string)
        .collect()
}

/// A parallel search must report every file exactly once: none may be lost or duplicated,
/// and since the results of a quick search are buffered they must come out in path order.
#[test]
fn parallel_scan_lists_every_file_once_in_path_order_5636ce21() {
    let temp_dir = fixture_tree_5636ce21();
    let expected = expected_files_5636ce21();

    let printed = run_fd_5636ce21(temp_dir.path());

    let mut sorted_printed = printed.clone();
    sorted_printed.sort();
    let mut sorted_expected = expected.clone();
    sorted_expected.sort();
    assert_eq!(
        sorted_printed, sorted_expected,
        "a parallel search must report every file exactly once; fd printed {:?}",
        printed
    );
    assert_eq!(
        printed, expected,
        "the results of a quick search must be printed in path order; fd printed {:?}",
        printed
    );
}
