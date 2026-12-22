use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use http_body_util::Full;
use hyper::body::Bytes;
use indoc::indoc;
use predicates::str::contains;

use crate::prelude::*;

fn redirect(location: &'static str) -> hyper::Response<Full<Bytes>> {
    hyper::Response::builder()
        .status(302)
        .header("Date", "N/A")
        .header("Location", location)
        .body("redirecting...".into())
        .unwrap()
}

fn destination() -> hyper::Response<Full<Bytes>> {
    hyper::Response::builder()
        .header("Date", "N/A")
        .body("final destination".into())
        .unwrap()
}

/// A redirect chain shorter than the limit is followed through to its end.
#[test]
fn redirect_chain_within_limit_is_followed_c2745605() {
    let requests = Arc::new(AtomicUsize::new(0));
    let counter = requests.clone();
    let server = server::http(move |req| {
        let counter = counter.clone();
        async move {
            counter.fetch_add(1, Ordering::SeqCst);
            match req.uri().path() {
                "/0" => redirect("/1"),
                "/1" => redirect("/2"),
                "/2" => redirect("/3"),
                "/3" => destination(),
                other => panic!("unexpected path {other}"),
            }
        }
    });

    get_command()
        .args([&server.url("/0"), "--follow", "--max-redirects=5"])
        .assert()
        .success()
        .stdout(indoc! {r#"
            HTTP/1.1 200 OK
            Content-Length: 17
            Date: N/A

            final destination
        "#})
        .stderr("");

    assert_eq!(requests.load(Ordering::SeqCst), 4);
}

/// A chain one hop longer than the limit must stop with a "too many redirects"
/// error instead of slipping an extra hop through and returning the 200.
#[test]
fn redirect_chain_over_limit_is_rejected_c2745605() {
    let requests = Arc::new(AtomicUsize::new(0));
    let counter = requests.clone();
    let server = server::http(move |req| {
        let counter = counter.clone();
        async move {
            counter.fetch_add(1, Ordering::SeqCst);
            match req.uri().path() {
                "/0" => redirect("/1"),
                "/1" => redirect("/2"),
                "/2" => redirect("/3"),
                "/3" => redirect("/4"),
                "/4" => redirect("/5"),
                "/5" => destination(),
                other => panic!("unexpected path {other}"),
            }
        }
    });

    get_command()
        .args([&server.url("/0"), "--follow", "--max-redirects=5"])
        .assert()
        .code(6)
        .stdout("")
        .stderr(contains("Too many redirects (--max-redirects=5)"));

    // The client must have stopped as soon as the limit was reached: the
    // initial request plus four followed redirects, and never the final 200.
    assert_eq!(requests.load(Ordering::SeqCst), 5);
}
