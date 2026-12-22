//! Black-box tests for the HTTP verb xh picks when `--curl --headers` is used.
//!
//! With `-h/--headers` and no explicit method, `xh --curl` has to decide which
//! method to put in the translated `curl` command. A request that carries a body
//! must be translated to a `POST`, and a bare request to a `GET`. The choice is
//! visible to the user in the printed command line and, when the body forces a
//! `POST`, in the warning telling them `-I/--head` will not send that body.

use std::process::Output;

use assert_cmd::Command;

/// Run `xh` in the same hermetic environment the rest of the CLI test-suite uses.
fn xh(args: &[&str]) -> Output {
    let mut cmd = Command::new(assert_cmd::cargo::cargo_bin!("xh"));
    cmd.env("HOME", "")
        .env("NETRC", "")
        .env("XH_CONFIG_DIR", "")
        .env("RUST_BACKTRACE", "0")
        .args(args);
    cmd.output().expect("failed to run xh")
}

/// Like [`xh`] but asserts the run succeeded and returns `(stdout, stderr)`.
fn xh_ok(args: &[&str]) -> (String, String) {
    let output = xh(args);
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        output.status.success(),
        "xh {args:?} failed with {}: {stderr}",
        output.status
    );
    let stdout = String::from_utf8(output.stdout).expect("xh output was not valid UTF-8");
    (stdout, stderr)
}

const HEAD_INCOMPATIBLE_WARNING: &str =
    "-I/--head is incompatible with sending data. Consider omitting -h/--headers.";

/// A JSON body makes `xh --curl -h` translate the request as a `POST`, and says
/// so by warning that `-I/--head` cannot send that body.
#[test]
fn curl_headers_with_json_body_requests_post_4845f4fb() {
    let (stdout, stderr) = xh_ok(&["--curl", "-h", "example.com", "foo=bar"]);

    assert!(
        stdout.contains("-X POST"),
        "expected the translation to request POST, got: {stdout:?}"
    );
    assert!(
        !stdout.contains("-X GET"),
        "body-carrying request was translated to GET: {stdout:?}"
    );
    assert!(
        stderr.contains(HEAD_INCOMPATIBLE_WARNING),
        "expected the --head/body warning, got: {stderr:?}"
    );
}

/// A form body does the same: the translated verb is `POST`, not the default.
#[test]
fn curl_headers_with_form_body_requests_post_4845f4fb() {
    let (stdout, stderr) = xh_ok(&["--curl", "-h", "-f", "example.com", "foo=bar"]);

    assert!(
        stdout.contains("-X POST"),
        "expected the translation to request POST, got: {stdout:?}"
    );
    assert!(
        stdout.contains("--data-urlencode 'foo=bar'"),
        "form body was not translated: {stdout:?}"
    );
    assert!(
        stderr.contains(HEAD_INCOMPATIBLE_WARNING),
        "expected the --head/body warning, got: {stderr:?}"
    );
}

/// Request items that are only headers do not make a body, so the translated
/// request stays a `GET` and no body warning is printed.
#[test]
fn curl_headers_with_only_headers_requests_get_4845f4fb() {
    let (stdout, stderr) = xh_ok(&["--curl", "-h", "example.com", "X-Custom:hello"]);

    assert!(
        stdout.contains("-X GET"),
        "expected the translation to request GET, got: {stdout:?}"
    );
    assert!(
        stdout.contains(": hello'"),
        "header was not translated: {stdout:?}"
    );
    assert!(
        !stderr.contains(HEAD_INCOMPATIBLE_WARNING),
        "a bodyless request should not warn about --head, got: {stderr:?}"
    );
}

/// A bare request (no request items at all) also stays a `GET` with no warning.
#[test]
fn curl_headers_without_request_items_requests_get_4845f4fb() {
    let (stdout, stderr) = xh_ok(&["--curl", "-h", "example.com"]);

    assert!(
        stdout.contains("-X GET"),
        "expected the translation to request GET, got: {stdout:?}"
    );
    assert!(
        !stderr.contains(HEAD_INCOMPATIBLE_WARNING),
        "a bodyless request should not warn about --head, got: {stderr:?}"
    );
}

/// An explicit method on the command line still wins over the picked default,
/// in both directions, so the picked verb is only a fallback.
#[test]
fn explicit_method_overrides_the_picked_one_4845f4fb() {
    let (stdout, _) = xh_ok(&["--curl", "-h", "PUT", "example.com", "foo=bar"]);
    assert!(
        stdout.contains("-X PUT"),
        "explicit method was not honoured: {stdout:?}"
    );
    assert!(
        !stdout.contains("-X POST"),
        "the picked verb overrode the explicit one: {stdout:?}"
    );

    let (stdout, _) = xh_ok(&["--curl", "-h", "DELETE", "example.com"]);
    assert!(
        stdout.contains("-X DELETE"),
        "explicit method was not honoured: {stdout:?}"
    );
}
