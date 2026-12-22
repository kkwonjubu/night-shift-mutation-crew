//! Tests for the stderr/blank-line handling of `xh --curl`
//! (`print_curl_translation` in `src/to_curl.rs`), which prints each warning,
//! and then one separating blank line only when it actually printed warnings.
//!
//! Both directions are pinned: a run with no warnings must leave stderr
//! completely empty, and a run with a warning must end with the warning line
//! followed by a blank line.  A guard that tests the wrong condition (warnings
//! present vs. absent) flips which of the two runs gets the blank line, so one
//! of the assertions below must fail.

use std::process::{Command, Output};

/// Run `xh --curl` with an isolated environment and stdin ignored, so that
/// nothing is read, sent, or picked up from the user's config.
fn curl_translation_9600f03e(extra_args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xh"))
        .arg("--curl")
        .arg("--ignore-stdin")
        .args(extra_args)
        .arg("http://example.invalid/")
        .env("HOME", "")
        .env("NETRC", "")
        .env("XH_CONFIG_DIR", "")
        .env("XH_TEST_MODE", "1")
        .env("XH_TEST_MODE_TERM", "1")
        .env("RUST_BACKTRACE", "0")
        .env_remove("RUST_LOG")
        .output()
        .expect("failed to run `xh --curl`")
}

fn assert_success_9600f03e(output: &Output) {
    assert!(
        output.status.success(),
        "`xh --curl` failed with {}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Without any ignored flag there is no warning, so the curl command is the
/// only thing printed and stderr stays empty (no stray blank line).
#[test]
fn no_warnings_leave_stderr_empty_9600f03e() {
    let output = curl_translation_9600f03e(&[]);
    assert_success_9600f03e(&output);

    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "curl http://example.invalid/\n",
        "the translated command should be printed to stdout"
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "",
        "a translation without warnings should print nothing to stderr"
    );
}

/// `--all` has no curl equivalent, so it produces a warning; the warning line
/// must be followed by exactly one blank line before the command on stdout.
#[test]
fn warnings_are_followed_by_a_blank_line_9600f03e() {
    let output = curl_translation_9600f03e(&["--all"]);
    assert_success_9600f03e(&output);

    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "curl http://example.invalid/\n",
        "the translated command should still be printed to stdout"
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "Warning: Ignored --all\n\n",
        "the warning should be followed by a single blank line"
    );
}

/// The same distinction with two warnings: they are listed, then separated from
/// whatever comes next by one blank line.
#[test]
fn several_warnings_are_followed_by_one_blank_line_9600f03e() {
    let output = curl_translation_9600f03e(&["--all", "--offline"]);
    assert_success_9600f03e(&output);

    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "curl http://example.invalid/\n"
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "Warning: Ignored --offline\nWarning: Ignored --all\n\n",
        "both warnings should be printed, then a single blank line"
    );
}
