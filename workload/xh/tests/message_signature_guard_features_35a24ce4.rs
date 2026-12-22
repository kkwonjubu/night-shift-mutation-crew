//! Guard behaviour for message-signature options in a build with the
//! `http-message-signatures` feature enabled.
//!
//! The default test build does not compile that feature, so when it is absent
//! this test builds the feature-enabled binary into a temporary file and runs
//! the CLI against it.

use std::path::{Path, PathBuf};
use std::process::Command;

fn base_command(binary: &Path) -> Command {
    let mut cmd = Command::new(binary);
    cmd.env("HOME", "");
    cmd.env("NETRC", "");
    cmd.env("XH_CONFIG_DIR", "");
    cmd.env("XH_TEST_MODE", "1");
    cmd.env("XH_TEST_MODE_TERM", "1");
    cmd.env("RUST_BACKTRACE", "0");
    cmd
}

fn feature_enabled_binary() -> PathBuf {
    if cfg!(feature = "http-message-signatures") {
        return PathBuf::from(assert_cmd::cargo::cargo_bin!("xh"));
    }

    let out = std::env::temp_dir().join(if cfg!(windows) {
        "xh-feature-35a24ce4.exe"
    } else {
        "xh-feature-35a24ce4"
    });
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let build = Command::new(cargo)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "rustc",
            "--locked",
            "--offline",
            "--no-default-features",
            "--features",
            "rustls,network-interface,http-message-signatures",
            "--bin",
            "xh",
            "--",
            "-o",
        ])
        .arg(&out)
        .output()
        .expect("failed to invoke cargo to build the feature-enabled xh");
    assert!(
        build.status.success(),
        "building xh with http-message-signatures failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    out
}

#[test]
fn message_signature_guard_allows_valid_requests_35a24ce4() {
    let binary = feature_enabled_binary();

    // A key pair together with signature components is a complete signature
    // configuration: the request must be built and signed.
    let signed = base_command(&binary)
        .args([
            "--offline",
            "--print=H",
            "--unstable-m-sig-id=my-key",
            "--unstable-m-sig-key=secret-key-material",
            "--unstable-m-sig-comp=@method",
            "get",
            "https://example.com",
        ])
        .output()
        .unwrap();
    let signed_stderr = String::from_utf8_lossy(&signed.stderr);
    let signed_stdout = String::from_utf8_lossy(&signed.stdout);
    assert!(
        signed.status.success(),
        "a complete signature configuration must succeed, stderr:\n{signed_stderr}"
    );
    assert!(
        signed_stdout.contains("Signature-Input:"),
        "expected a signed request, stdout:\n{signed_stdout}"
    );
    assert!(
        signed_stdout.contains(r#"keyid="my-key""#),
        "expected the supplied key id in Signature-Input, stdout:\n{signed_stdout}"
    );

    // No signature options at all: an ordinary request must still be allowed.
    let plain = base_command(&binary)
        .args(["--offline", "get", "https://example.com"])
        .output()
        .unwrap();
    let plain_stderr = String::from_utf8_lossy(&plain.stderr);
    let plain_stdout = String::from_utf8_lossy(&plain.stdout);
    assert!(
        plain.status.success(),
        "a request without signature options must succeed, stderr:\n{plain_stderr}"
    );
    assert!(
        plain_stdout.contains("GET / HTTP/1.1"),
        "expected the request to be printed, stdout:\n{plain_stdout}"
    );
    assert!(
        !plain_stderr.contains("Message signature components require"),
        "unexpected signature error, stderr:\n{plain_stderr}"
    );

    // Components without a key pair remain invalid and must be rejected.
    let incomplete = base_command(&binary)
        .args([
            "--offline",
            "--unstable-m-sig-comp=@method",
            "get",
            "https://example.com",
        ])
        .output()
        .unwrap();
    let incomplete_stderr = String::from_utf8_lossy(&incomplete.stderr);
    assert!(!incomplete.status.success());
    assert!(
        incomplete_stderr.contains(
            "Message signature components require both --unstable-m-sig-id and --unstable-m-sig-key."
        ),
        "expected the missing key pair error, stderr:\n{incomplete_stderr}"
    );
}
