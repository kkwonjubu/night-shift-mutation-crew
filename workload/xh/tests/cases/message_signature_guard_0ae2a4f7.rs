use crate::get_command;
use predicates::prelude::PredicateBooleanExt;

const UNSUPPORTED_MSG: &str =
    "This binary was built without message signature support. Enable the `http-message-signatures` feature.";

#[test]
fn message_signature_id_and_key_only_rejected_0ae2a4f7() {
    // id and key satisfy the first predicates but not the algorithm predicate.
    get_command()
        .arg("--offline")
        .arg("--unstable-m-sig-id=my-key")
        .arg("--unstable-m-sig-key=secret")
        .arg("get")
        .arg("https://example.com")
        .assert()
        .failure()
        .stderr(predicates::str::contains(UNSUPPORTED_MSG));
}

#[test]
fn message_signature_key_and_algorithm_only_rejected_0ae2a4f7() {
    // key and algorithm are present, without any signature components.
    get_command()
        .arg("--offline")
        .arg("--unstable-m-sig-id=my-key")
        .arg("--unstable-m-sig-key=secret")
        .arg("--unstable-m-sig-alg=hmac-sha256")
        .arg("get")
        .arg("https://example.com")
        .assert()
        .failure()
        .stderr(predicates::str::contains(UNSUPPORTED_MSG));
}

#[test]
fn message_signature_components_only_rejected_0ae2a4f7() {
    // Only the components predicate is satisfied.
    get_command()
        .arg("--offline")
        .arg("--unstable-m-sig-comp=@method")
        .arg("get")
        .arg("https://example.com")
        .assert()
        .failure()
        .stderr(predicates::str::contains(UNSUPPORTED_MSG));
}

#[test]
fn message_signature_all_options_rejected_0ae2a4f7() {
    // All predicates are satisfied.
    get_command()
        .arg("--offline")
        .arg("--unstable-m-sig-id=my-key")
        .arg("--unstable-m-sig-key=secret")
        .arg("--unstable-m-sig-alg=hmac-sha256")
        .arg("--unstable-m-sig-comp=@method")
        .arg("get")
        .arg("https://example.com")
        .assert()
        .failure()
        .stderr(predicates::str::contains(UNSUPPORTED_MSG));
}

#[test]
fn message_signature_no_options_succeeds_0ae2a4f7() {
    // No signature predicate is satisfied: the offline request must proceed.
    get_command()
        .arg("--offline")
        .arg("get")
        .arg("https://example.com")
        .assert()
        .success()
        .stdout(predicates::str::contains("GET / HTTP/1.1"))
        .stderr(predicates::str::contains("message signature").not());
}
