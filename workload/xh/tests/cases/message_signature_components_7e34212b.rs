use predicates::prelude::PredicateBooleanExt as _;
use predicates::str::contains;

use crate::prelude::*;

/// The error xh reports for a request that asks for message signature
/// components without the key pair those components would be signed with.
///
/// Which of the two messages appears depends on how xh was built, but either
/// way the command must fail: a signature component was supplied.
#[cfg(not(feature = "http-message-signatures"))]
const COMPONENTS_SUPPLIED_ERROR: &str = "This binary was built without message signature support";

#[cfg(feature = "http-message-signatures")]
const COMPONENTS_SUPPLIED_ERROR: &str =
    "Message signature components require both --unstable-m-sig-id and --unstable-m-sig-key";

/// A message signature with components is reported as such: xh rejects the
/// request instead of constructing it.
#[test]
fn message_signature_with_components_is_reported_7e34212b() {
    get_command()
        .args(["get", "--offline", "--unstable-m-sig-comp=@method"])
        .arg(":")
        .assert()
        .failure()
        .stderr(contains(COMPONENTS_SUPPLIED_ERROR));
}

/// The same message signature without any components is reported as having
/// none: xh builds the request and reports nothing about signature components.
#[test]
fn message_signature_without_components_is_reported_7e34212b() {
    let assert = get_command()
        .args(["get", "--offline", ":"])
        .assert()
        .success()
        .stderr(contains(COMPONENTS_SUPPLIED_ERROR).not());

    // The request really was built, rather than rejected.
    assert.stdout(contains("GET / HTTP/1.1"));
}

/// The `--curl` translation reports the ignored component flag only when the
/// signature actually carries components.
#[test]
fn curl_translation_reports_components_7e34212b() {
    get_command()
        .args(["--curl", "--unstable-m-sig-comp=@method"])
        .arg(":")
        .assert()
        .success()
        .stderr(contains("Ignored --unstable-m-sig-comp"));

    get_command()
        .args(["--curl"])
        .arg(":")
        .assert()
        .success()
        .stderr(contains("Ignored --unstable-m-sig-comp").not());
}
