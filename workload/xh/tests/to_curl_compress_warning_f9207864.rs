//! When translating a request for `xh --curl`, the `-x/--compress` option has no
//! curl equivalent, so xh announces that it ignored it. These tests pin the
//! boundary of "compress was requested" by comparing a request with `-x`
//! against the same request without it.

use assert_cmd::cmd::Command;
use predicates::prelude::*;
use predicates::str::contains;

fn xh() -> Command {
    Command::new(assert_cmd::cargo::cargo_bin!("xh"))
}

#[test]
fn curl_translation_warns_when_compress_requested_f9207864() {
    xh().args(["--curl", "-x", "http://example.com"])
        .assert()
        .success()
        .stderr(contains("Warning: Ignored -x/--compress"))
        // The warning must not replace the translated command.
        .stdout("curl http://example.com/\n");
}

#[test]
fn curl_translation_is_silent_about_compress_when_not_requested_f9207864() {
    xh().args(["--curl", "http://example.com"])
        .assert()
        .success()
        .stderr(predicate::str::is_empty())
        .stdout("curl http://example.com/\n");
}
