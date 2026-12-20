//! A build without the `http-message-signatures` feature cannot sign requests, so any
//! message-signature option on the command line must fail loudly instead of silently
//! sending an unsigned request.
#![cfg(not(feature = "http-message-signatures"))]

use assert_cmd::cmd::Command;
use predicates::str::contains;

const UNSUPPORTED: &str = "This binary was built without message signature support. Enable the `http-message-signatures` feature.";

/// xh with the isolated environment `tests/cli.rs` uses, but offline so that nothing
/// is ever sent: a regression here should show up as a printed request and exit 0.
fn xh_offline() -> Command {
    let mut cmd = Command::new(assert_cmd::cargo::cargo_bin!("xh"));
    cmd.env("HOME", "");
    cmd.env("NETRC", "");
    cmd.env("XH_CONFIG_DIR", "");
    cmd.env("XH_TEST_MODE", "1");
    cmd.env("XH_TEST_MODE_TERM", "1");
    cmd.env("RUST_BACKTRACE", "0");
    cmd.arg("--offline");
    cmd.arg("--ignore-stdin");
    cmd
}

#[test]
fn signing_components_are_rejected_c3f63301() {
    xh_offline()
        .arg("--unstable-m-sig-comp=@method")
        .arg("http://example.invalid/")
        .assert()
        .code(1)
        .stdout(predicates::str::is_empty())
        .stderr(contains(UNSUPPORTED));
}

#[test]
fn key_pair_is_rejected_c3f63301() {
    xh_offline()
        .arg("--unstable-m-sig-id=my-key")
        .arg("--unstable-m-sig-key=secret")
        .arg("http://example.invalid/")
        .assert()
        .code(1)
        .stdout(predicates::str::is_empty())
        .stderr(contains(UNSUPPORTED));
}

#[test]
fn plain_request_is_still_allowed_c3f63301() {
    xh_offline()
        .arg("http://example.invalid/")
        .assert()
        .code(0)
        .stdout(contains("GET / HTTP/1.1"));
}
