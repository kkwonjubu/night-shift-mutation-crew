//! `test_mode()` must be derived from the runtime environment: a normal run has
//! to identify itself with the real package version and send/print the URL's
//! actual host, while a genuine test run keeps the deterministic values.

use predicates::boolean::PredicateBooleanExt;
use predicates::str::contains;

use crate::prelude::*;

/// The User-Agent a production (non-test-mode) build reports.
fn product_user_agent() -> String {
    format!("xh/{}", env!("CARGO_PKG_VERSION"))
}

/// In a normal run the request shown by `--offline` carries the real package
/// User-Agent and the URL's real host, not the test-mode stand-ins.
#[test]
fn offline_request_headers_are_real_outside_test_mode_1a6de449() {
    get_base_command()
        .env_remove("XH_TEST_MODE")
        .env_remove("XH_TEST_MODE_TERM")
        .env_remove("XH_TEST_MODE_COLOR")
        .args(["--offline", "https://example.com/index.html"])
        .assert()
        .success()
        .stdout(contains(format!("User-Agent: {}\n", product_user_agent())))
        .stdout(contains("Host: example.com\n"))
        .stdout(contains("(test mode)").not())
        .stdout(contains("http.mock").not());
}

/// A normal run tells the remote server which program and version is talking to
/// it: the real package User-Agent, not `xh/0.0.0 (test mode)`.
#[test]
fn server_receives_package_user_agent_outside_test_mode_1a6de449() {
    let expected = product_user_agent();
    let server = server::http(move |req| {
        let expected = expected.clone();
        async move {
            assert_eq!(req.headers()["User-Agent"], expected.as_str());
            hyper::Response::builder()
                .header("Content-Type", "text/plain")
                .body("ok".into())
                .unwrap()
        }
    });
    get_base_command()
        .env_remove("XH_TEST_MODE")
        .env_remove("XH_TEST_MODE_TERM")
        .env_remove("XH_TEST_MODE_COLOR")
        .arg(server.base_url())
        .assert()
        .success()
        .stdout(contains("ok"));
}

/// A genuine test run (the binary sees `XH_TEST_MODE`) still gets the
/// deterministic User-Agent and host.
#[test]
fn test_mode_stays_test_mode_in_a_test_run_1a6de449() {
    redirecting_command()
        .args(["--offline", "https://example.com/index.html"])
        .assert()
        .success()
        .stdout(contains("User-Agent: xh/0.0.0 (test mode)\n"))
        .stdout(contains("Host: http.mock\n"));
}
