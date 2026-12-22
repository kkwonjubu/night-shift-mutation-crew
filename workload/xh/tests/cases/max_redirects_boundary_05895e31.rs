//! Boundary behaviour of `--max-redirects`: the follower may consume one hop
//! fewer than the requested limit, so a chain one hop too long must surface as
//! a "Too many redirects" error instead of the destination's body.

use predicates::str::contains;

use crate::prelude::*;

/// Chain of `n` redirects ending on `/third_page`.
fn redirecting_server() -> server::Server {
    server::http(|req| async move {
        match req.uri().path() {
            "/" => hyper::Response::builder()
                .status(302)
                .header("Location", "/second_page")
                .body("redirecting...".into())
                .unwrap(),
            "/second_page" => hyper::Response::builder()
                .status(302)
                .header("Location", "/third_page")
                .body("redirecting...".into())
                .unwrap(),
            "/third_page" => hyper::Response::builder()
                .header("Date", "N/A")
                .body("final destination".into())
                .unwrap(),
            _ => panic!("unknown path"),
        }
    })
}

/// Positive control: a limit above the chain length follows every hop and
/// prints the representation of the final destination.
#[test]
fn redirect_chain_is_followed_below_the_limit_05895e31() {
    let server = redirecting_server();

    redirecting_command()
        .args([&server.base_url(), "--follow", "--max-redirects=3"])
        .assert()
        .success()
        .stdout("final destination")
        .stderr("");
}

/// A two-hop chain with `--max-redirects=2` is one hop too long for the
/// follower: the user must get the limit error, not the final body.
#[test]
fn redirect_chain_at_the_limit_is_reported_as_too_long_05895e31() {
    let server = redirecting_server();

    redirecting_command()
        .args([&server.base_url(), "--follow", "--max-redirects=2"])
        .assert()
        .code(6)
        .stdout("")
        .stderr(contains("Too many redirects (--max-redirects=2)"));
}

/// The tightest case: `--max-redirects=1` leaves no hop available, so even a
/// single redirect must be refused instead of being silently followed.
#[test]
fn single_redirect_with_max_redirects_1_is_reported_as_too_long_05895e31() {
    let server = server::http(|req| async move {
        match req.uri().path() {
            "/" => hyper::Response::builder()
                .status(302)
                .header("Location", "/landing-page")
                .body("redirecting...".into())
                .unwrap(),
            "/landing-page" => hyper::Response::builder()
                .header("Date", "N/A")
                .body("landing page body".into())
                .unwrap(),
            _ => panic!("unknown path"),
        }
    });

    redirecting_command()
        .args([&server.base_url(), "--follow", "--max-redirects=1"])
        .assert()
        .code(6)
        .stdout("")
        .stderr(contains("Too many redirects (--max-redirects=1)"));
}
