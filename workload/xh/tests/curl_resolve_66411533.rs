//! `--curl` translation of `--resolve`.
//!
//! The translation must emit one `--resolve DOMAIN:PORT:ADDRESS` argument per
//! `--resolve` flag, using the port inferred from the request URL, and warn
//! that the port was inferred. Without `--resolve` the translation is a plain
//! `curl <url>` and carries no such warning.

use std::process::{Command, Output};

fn run_xh_66411533(args: &[&str]) -> Output {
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
        .output()
        .expect("failed to run the xh binary")
}

const INFERRED_PORT_WARNING: &str =
    "Warning: Inferred port number in --resolve from request URL.\n\n";

#[test]
fn curl_translate_keeps_resolve_with_default_port_66411533() {
    let output = run_xh_66411533(&[
        "--curl",
        "--resolve=example.com:127.0.0.1",
        "http://example.com",
    ]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(
        output.status.code(),
        Some(0),
        "stdout: {stdout:?}, stderr: {stderr:?}"
    );
    // The default port for http:// is 80, and the flag must survive into the
    // generated command rather than being silently dropped.
    assert_eq!(
        stdout, "curl http://example.com/ --resolve example.com:80:127.0.0.1\n",
        "the generated curl command must carry the --resolve mapping"
    );
    assert_eq!(
        stderr, INFERRED_PORT_WARNING,
        "the port taken from the request URL must be reported to the user"
    );
}

#[test]
fn curl_translate_keeps_every_resolve_with_explicit_port_66411533() {
    let output = run_xh_66411533(&[
        "--curl",
        "--resolve=example.com:127.0.0.1",
        "--resolve=other.test:127.0.0.2",
        "https://api.example.com:8443/path",
    ]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(
        output.status.code(),
        Some(0),
        "stdout: {stdout:?}, stderr: {stderr:?}"
    );
    // Both mappings are present, in order, and both reuse the URL's port.
    assert_eq!(
        stdout,
        "curl https://api.example.com:8443/path \
         --resolve example.com:8443:127.0.0.1 \
         --resolve other.test:8443:127.0.0.2\n",
        "each --resolve flag must produce one --resolve argument"
    );
    assert_eq!(
        stderr, INFERRED_PORT_WARNING,
        "the inferred port must still be reported when it is explicit in the URL"
    );
}

#[test]
fn curl_translate_without_resolve_has_no_warning_66411533() {
    // A plain request has no mapping to translate, so the generated command is
    // a bare `curl <url>` and no inferred-port warning is printed. Noise here
    // would mean xh is reporting a --resolve port it never used.
    let output = run_xh_66411533(&["--curl", "http://example.com"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(
        output.status.code(),
        Some(0),
        "stdout: {stdout:?}, stderr: {stderr:?}"
    );
    assert_eq!(stdout, "curl http://example.com/\n");
    assert_eq!(stderr, "");
}
