use predicates::prelude::*;

use crate::prelude::*;

/// The full text of the warning xh prints when `--follow` is combined with an
/// explicit, non-GET request method. The warning is followed by one blank line.
const REDIRECT_METHOD_WARNING: &str = "Warning: Using a combination of -X/--request and -L/--location which may cause unintended side effects.\n\n";

/// Both operands true: `--follow` together with an explicit non-GET method.
///
/// This is the only combination that warns, and the translated command still
/// carries both `-L` and `-X`.
#[test]
fn curl_translation_warns_for_follow_with_non_get_method_6d70a15b() {
    get_command()
        .args(["--follow", "--curl", "POST", "http://example.com"])
        .assert()
        .success()
        .stdout(predicate::eq("curl -L -X POST http://example.com/\n"))
        .stderr(predicate::eq(REDIRECT_METHOD_WARNING));
}

/// Only the first operand true: `--follow` with no explicit request method.
///
/// No method was requested, so there is nothing for `-L` to conflict with: the
/// command must be identical to the non-following basis plus `-L`, and xh must
/// print no warning at all.
#[test]
fn curl_translation_without_request_method_has_no_warning_6d70a15b() {
    get_command()
        .args(["--follow", "--curl", "http://example.com"])
        .assert()
        .success()
        .stdout(predicate::eq("curl -L http://example.com/\n"))
        .stderr(predicate::eq(""));
}

/// Only the first operand true, with an explicit GET: still no warning.
///
/// An explicit GET is spelled out as `-X GET`, but it is a GET, so following
/// redirects cannot turn the request into something else.
#[test]
fn curl_translation_with_get_method_has_no_warning_6d70a15b() {
    get_command()
        .args(["--follow", "--curl", "GET", "http://example.com"])
        .assert()
        .success()
        .stdout(predicate::eq("curl -L -X GET http://example.com/\n"))
        .stderr(predicate::eq(""));
}

/// Only the second operand true: an explicit non-GET method without
/// `--follow`.
///
/// Without `-L` in the command there is no redirect/method combination, so the
/// output must be the baseline `curl -X POST …` and nothing on stderr.
#[test]
fn curl_translation_without_follow_has_no_warning_6d70a15b() {
    get_command()
        .args(["--curl", "POST", "http://example.com"])
        .assert()
        .success()
        .stdout(predicate::eq("curl -X POST http://example.com/\n"))
        .stderr(predicate::eq(""));
}

/// Both operands false: neither `--follow` nor a request method.
///
/// The plain baseline the three cases above are measured against.
#[test]
fn curl_translation_plain_get_has_no_warning_6d70a15b() {
    get_command()
        .args(["--curl", "http://example.com"])
        .assert()
        .success()
        .stdout(predicate::eq("curl http://example.com/\n"))
        .stderr(predicate::eq(""));
}
