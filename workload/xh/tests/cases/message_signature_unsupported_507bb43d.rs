//! Behaviour of the `--unstable-m-sig-*` options in builds that do not have the
//! `http-message-signatures` feature compiled in.
//!
//! Such a build must refuse *any* of those options with a clear error instead of
//! silently ignoring them, and it must refuse them before sending a request.

use predicates::str::contains;

use crate::prelude::*;

const UNSUPPORTED: &str = "This binary was built without message signature support";

/// Only `--unstable-m-sig-comp` is given: no key id, no key, no algorithm.
#[test]
fn m_sig_components_alone_are_rejected_507bb43d() {
    get_command()
        .arg("--offline")
        .arg("--unstable-m-sig-comp=@method,@path")
        .arg(":")
        .assert()
        .failure()
        .stderr(contains(UNSUPPORTED));
}

/// Control: with the full key material (and components) the error still happens.
#[test]
fn m_sig_key_pair_is_rejected_507bb43d() {
    get_command()
        .arg("--offline")
        .arg("--unstable-m-sig-id=my-key")
        .arg("--unstable-m-sig-key=secret-key-material")
        .arg("--unstable-m-sig-alg=hmac-sha256")
        .arg("--unstable-m-sig-comp=@method,@path")
        .arg(":")
        .assert()
        .failure()
        .stderr(contains(UNSUPPORTED));
}

/// Control: a plain request without any message-signature option is unaffected.
#[test]
fn plain_request_without_m_sig_options_still_works_507bb43d() {
    let server = server::http(|_| async move { hyper::Response::new(Default::default()) });

    get_command()
        .arg("get")
        .arg(server.base_url())
        .assert()
        .success();

    server.assert_hits(1);
}

/// The rejection happens while building the request, so nothing is sent.
#[test]
fn m_sig_components_are_rejected_before_sending_507bb43d() {
    let mut server = server::http(|_| async move { hyper::Response::new(Default::default()) });
    server.disable_hit_checks();

    get_command()
        .arg("--unstable-m-sig-comp=@method")
        .arg("get")
        .arg(server.base_url())
        .assert()
        .failure()
        .stderr(contains(UNSUPPORTED));

    server.assert_hits(0);
}
