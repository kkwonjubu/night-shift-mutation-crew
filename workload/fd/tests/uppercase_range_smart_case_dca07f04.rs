//! Smart-case behaviour for regex character-class ranges.
//!
//! `fd` searches case-insensitively unless a pattern contains an uppercase
//! character (see the smart-case logic in `src/main.rs` and the
//! `UppercaseVisitor` in `src/regex_helper.rs`). A single uppercase endpoint of
//! a `[...]` range is such a character, so the whole search must stay
//! case-sensitive.

use std::fs;
use std::path::Path;
use std::process::Command;

const FD_EXE: &str = env!("CARGO_BIN_EXE_fd");

/// Run `fd <pattern>` inside `dir` with ignore handling disabled (so only the
/// files created by the test can be listed) and return the reported names,
/// sorted so the assertion does not depend on traversal order.
fn search_class_pattern(dir: &Path, pattern: &str) -> Vec<String> {
    let output = Command::new(FD_EXE)
        .current_dir(dir)
        .args(["--no-ignore", "--no-global-ignore-file", pattern])
        .output()
        .expect("failed to run fd");

    assert!(
        output.status.success(),
        "fd {pattern} failed with {:?}; stderr: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "",
        "fd {pattern} should not print a diagnostic"
    );

    let mut names: Vec<String> = String::from_utf8(output.stdout)
        .expect("fd output is valid UTF-8")
        .lines()
        .map(str::to_owned)
        .collect();
    names.sort();
    names
}

/// A directory holding one lowercase and one uppercase single-letter name.
fn sample_dir_dca07f04() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().expect("create temp dir");
    for name in ["a", "z", "Q"] {
        fs::write(tmp.path().join(name), b"").expect("write test file");
    }
    tmp
}

/// `.`..=`Z` reaches `Q` but not `a`: the search is case-sensitive because the
/// *end* endpoint of the range is uppercase.
#[test]
fn uppercase_range_end_endpoint_stays_case_sensitive_dca07f04() {
    let tmp = sample_dir_dca07f04();

    assert_eq!(
        search_class_pattern(tmp.path(), "[.-Z]"),
        vec!["Q".to_string()],
        "a range with an uppercase end endpoint must be matched case-sensitively"
    );
}

/// Control: a range without any uppercase endpoint keeps the default
/// case-insensitive behaviour, so its case-folded form also matches `Q`.
#[test]
fn lowercase_only_range_remains_case_insensitive_dca07f04() {
    let tmp = sample_dir_dca07f04();

    assert_eq!(
        search_class_pattern(tmp.path(), "[a-z]"),
        vec!["Q".to_string(), "a".to_string(), "z".to_string()],
        "a lowercase-only range must still be matched case-insensitively"
    );
}
