//! Black-box tests for how `xh --curl` translates `--ssl` into curl's TLS flags.
//!
//! The translation is printed to stdout and nothing is requested, so these tests
//! check exactly the command line a user gets from `xh --curl ...`.

use assert_cmd::Command;

/// Run `xh --curl <args...>` in the same hermetic environment the rest of the
/// CLI test-suite uses, and return the command's captured output.
fn curl_translation(args: &[&str]) -> std::process::Output {
    let mut cmd = Command::new(assert_cmd::cargo::cargo_bin!("xh"));
    cmd.env("HOME", "")
        .env("NETRC", "")
        .env("XH_CONFIG_DIR", "")
        .env("RUST_BACKTRACE", "0")
        .env("XH_TEST_MODE", "1")
        .env("XH_TEST_MODE_TERM", "1")
        .arg("--curl")
        .args(args);
    cmd.output().expect("failed to run xh --curl")
}

/// Assert that translating `--ssl=<version>` for `url` produces exactly
/// `expected` on stdout, and that the run succeeded.
fn assert_translation(version: &str, url: &str, expected: &str) {
    let output = curl_translation(&[&format!("--ssl={version}"), url]);
    let stdout = String::from_utf8(output.stdout).expect("translation was not valid UTF-8");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "--curl --ssl={version} failed with {}: {stderr}",
        output.status
    );
    assert_eq!(
        stdout.trim_end(),
        expected,
        "--curl --ssl={version} printed the wrong curl command"
    );
}

/// A configuration that asks for TLS 1.0 must reach curl as `--tlsv1.0
/// --tls-max 1.0`: dropping the TLS 1.0 case would lose that flag entirely.
#[test]
fn curl_translation_keeps_tls_1_0_56ff4df1() {
    assert_translation(
        "tls1",
        "https://example.com",
        "curl --tlsv1.0 --tls-max 1.0 https://example.com/",
    );
}

/// Every forced TLS version gets its matching curl flag pair, so TLS 1.0 keeps
/// translating alongside the versions around it rather than falling through to
/// another (or no) case.
#[test]
fn curl_translation_keeps_every_tls_version_56ff4df1() {
    assert_translation(
        "tls1",
        "https://example.com",
        "curl --tlsv1.0 --tls-max 1.0 https://example.com/",
    );
    assert_translation(
        "tls1.1",
        "https://example.com",
        "curl --tlsv1.1 --tls-max 1.1 https://example.com/",
    );
    assert_translation(
        "tls1.2",
        "https://example.com",
        "curl --tlsv1.2 --tls-max 1.2 https://example.com/",
    );
    assert_translation(
        "tls1.3",
        "https://example.com",
        "curl --tlsv1.3 --tls-max 1.3 https://example.com/",
    );
    // The default ("auto") adds no TLS flag at all, so a TLS 1.0 translation
    // that silently became the default would be visible above.
    assert_translation("auto", "https://example.com", "curl https://example.com/");
}
