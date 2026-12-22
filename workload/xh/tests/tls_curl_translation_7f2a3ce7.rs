use std::process::{Command, Output, Stdio};

/// Translate a request for `url` with the given `--ssl` value into a curl
/// command, without ever performing a request.
fn run_curl_translation_7f2a3ce7(ssl: &str) -> Output {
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
    cmd.args(["--curl", &format!("--ssl={ssl}"), "http://example.com"])
        .stdin(Stdio::null())
        .output()
        .expect("failed to run xh")
}

fn assert_curl_uses_7f2a3ce7(ssl: &str, version: &str) -> String {
    let output = run_curl_translation_7f2a3ce7(ssl);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(0),
        "--ssl={ssl} translation failed; stdout: {stdout:?}, stderr: {stderr:?}"
    );
    assert_eq!(stderr, "", "--ssl={ssl} produced stderr: {stderr:?}");

    let command = stdout.trim_end();
    assert_eq!(
        command,
        format!("curl --tlsv{version} --tls-max {version} http://example.com/"),
        "--ssl={ssl} did not map to its curl flag"
    );

    // No contradictory version flag may be emitted alongside (or instead of)
    // the expected one.
    for other in ["1.0", "1.1", "1.2", "1.3"] {
        if other == version {
            continue;
        }
        assert!(
            !command.contains(&format!("--tlsv{other}")),
            "--ssl={ssl} leaked the {other} flag: {command:?}"
        );
        assert!(
            !command.contains(&format!("--tls-max {other}")),
            "--ssl={ssl} leaked `--tls-max {other}`: {command:?}"
        );
    }
    command.to_owned()
}

/// A TLS 1.1 request must translate to `--tlsv1.1 --tls-max 1.1`. Deleting the
/// `TLS_1_1` match arm in `to_curl::translate` sends this input to the
/// `unreachable!()` fallback, so xh either panics or emits a different flag.
#[test]
fn tls_1_1_translates_to_curl_tlsv1_1_7f2a3ce7() {
    let command = assert_curl_uses_7f2a3ce7("tls1.1", "1.1");

    // The translated invocation must still be a complete, valid curl command
    // for the original request.
    assert!(
        command.starts_with("curl "),
        "not a curl invocation: {command:?}"
    );
    assert!(
        command.ends_with(" http://example.com/"),
        "request URL missing from the translation: {command:?}"
    );
    assert!(
        command.split_whitespace().any(|arg| arg == "--tlsv1.1"),
        "missing the TLS 1.1 flag: {command:?}"
    );
}

/// `--ssl=auto` keeps curl's default negotiation: no TLS flag at all.
#[test]
fn auto_tls_translates_to_no_tls_flag_7f2a3ce7() {
    let output = run_curl_translation_7f2a3ce7("auto");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stdout: {stdout:?}, stderr: {stderr:?}"
    );
    assert_eq!(stderr, "");
    assert!(
        !stdout.contains("--tls"),
        "--ssl=auto should not pin a TLS version: {stdout:?}"
    );
}

/// The other supported versions keep their own distinct flags, so only the
/// TLS 1.1 mapping above distinguishes the mutant from the original.
#[test]
fn other_tls_versions_translate_to_their_flags_7f2a3ce7() {
    for (ssl, version) in [("tls1", "1.0"), ("tls1.2", "1.2"), ("tls1.3", "1.3")] {
        assert_curl_uses_7f2a3ce7(ssl, version);
    }
}
