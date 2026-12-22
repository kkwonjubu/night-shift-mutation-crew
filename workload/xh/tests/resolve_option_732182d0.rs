//! End-to-end checks for the `--resolve <HOST>:<ADDRESS>` option.
//!
//! `--resolve` is parsed by `impl FromStr for Resolve`, which first rejects
//! values that contain exactly two colons (curl-style `<HOST>:<PORT>:<ADDRESS>`)
//! and then splits the value on the first colon into a domain and an address.
//! These tests drive the real binary so that the parse result is observable the
//! way a user sees it: either as the request/curl argument xh builds from the
//! mapping, or as the diagnostic printed for a malformed value.

use std::process::{Command, Output, Stdio};

fn run_xh_732182d0(args: &[&str]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_xh"));
    cmd.env("HOME", "")
        .env("NETRC", "")
        .env("XH_CONFIG_DIR", "")
        .env("RUST_BACKTRACE", "0")
        .env("XH_TEST_MODE", "1")
        .env("XH_TEST_MODE_TERM", "1");
    for proxy_var in [
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "NO_PROXY",
        "http_proxy",
        "https_proxy",
        "all_proxy",
        "no_proxy",
    ] {
        cmd.env_remove(proxy_var);
    }
    cmd.args(args)
        .stdin(Stdio::null())
        .output()
        .expect("failed to run xh")
}

/// The value advertised by `--help` (`--resolve=example.com:127.0.0.1`) is
/// accepted and forwarded as a host/port/address mapping. This is the baseline
/// the other cases are built on.
#[test]
fn resolve_accepts_documented_value_732182d0() {
    let output = run_xh_732182d0(&[
        "--curl",
        "--resolve=example.com:127.0.0.1",
        "get",
        "http://example.com/",
    ]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(
        output.status.code(),
        Some(0),
        "stdout: {stdout:?}, stderr: {stderr:?}"
    );
    assert!(
        stdout.contains("--resolve example.com:80:127.0.0.1"),
        "the address mapping from the documented value is missing: {stdout:?}"
    );
    assert!(
        !stderr.contains("invalid value"),
        "the documented value must not be rejected: {stderr:?}"
    );
}

/// An address may itself contain colons (an unbracketed IPv6 address), so the
/// "too many colons" rejection must count colons, not other characters. Here
/// `<HOST>:<ADDRESS>` is `h:::1`: three colons but only the documented single
/// separator followed by the address `::1`, which must be accepted.
#[test]
fn resolve_accepts_unbracketed_ipv6_address_732182d0() {
    let output = run_xh_732182d0(&["--curl", "--resolve", "h:::1", "get", "http://h/"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(
        output.status.code(),
        Some(0),
        "stdout: {stdout:?}, stderr: {stderr:?}"
    );
    assert!(
        stdout.contains("--resolve h:80:::1"),
        "expected the domain to map to the ::1 address: {stdout:?}"
    );
    assert!(
        !stderr.contains("invalid value"),
        "a host mapped to an IPv6 address must not be rejected: {stderr:?}"
    );
}

/// A curl-style value that carries a port is rejected, and the diagnostic must
/// say so instead of blaming the address part.
#[test]
fn resolve_rejects_value_with_port_732182d0() {
    let output = run_xh_732182d0(&[
        "--resolve",
        "example.com:80:127.0.0.1",
        "get",
        "http://example.com/",
    ]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_ne!(
        output.status.code(),
        Some(0),
        "a <HOST>:<PORT>:<ADDRESS> value must be rejected, stdout: {stdout:?}"
    );
    assert!(
        stderr.contains("(not <HOST>:<PORT>:<ADDRESS>)"),
        "expected the port diagnostic: {stderr:?}"
    );
    assert!(
        !stderr.contains("Invalid address"),
        "the two-colon value must be rejected before the address is examined: {stderr:?}"
    );
}

/// A value that has no separator at all is rejected as a formatting problem,
/// not as a two-colon value.
#[test]
fn resolve_rejects_value_without_address_732182d0() {
    // Two characters and no colon: rejected for lacking `<HOST>:<ADDRESS>`.
    let output = run_xh_732182d0(&["--resolve", "ab", "get", "http://example.com/"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_ne!(
        output.status.code(),
        Some(0),
        "a value without a separator must be rejected, stdout: {stdout:?}"
    );
    assert!(
        stderr.contains("Value should be formatted as <HOST>:<ADDRESS>"),
        "expected the <HOST>:<ADDRESS> diagnostic: {stderr:?}"
    );
    assert!(
        !stderr.contains("(not <HOST>:<PORT>:<ADDRESS>)"),
        "a value without a separator has no port to complain about: {stderr:?}"
    );
}
