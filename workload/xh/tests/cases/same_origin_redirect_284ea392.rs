use std::sync::{Arc, Mutex};

use predicates::str::contains;

use crate::prelude::*;

/// `(path, authorization header, cookie header)` as received by the stub server.
type SeenRequests = Arc<Mutex<Vec<(String, Option<String>, Option<String>)>>>;
type SeenRequest = (String, Option<String>, Option<String>);

fn record_request(req: &hyper::Request<hyper::body::Incoming>, seen: &SeenRequests) {
    let header = |name: &str| {
        req.headers()
            .get(name)
            .map(|value| value.to_str().unwrap().to_owned())
    };
    seen.lock().unwrap().push((
        req.uri().path().to_owned(),
        header("authorization"),
        header("cookie"),
    ));
}

fn seen_requests(seen: &SeenRequests) -> Vec<SeenRequest> {
    seen.lock().unwrap().clone()
}

/// A redirect between two paths on the same origin is not a cross-domain hop,
/// so the credentials of the original request must be forwarded to the target:
/// the user is not silently logged out and does not have to re-authenticate.
#[test]
fn same_origin_302_redirect_keeps_credentials_284ea392() {
    let seen: SeenRequests = Arc::default();

    let server = {
        let seen = seen.clone();
        server::http(move |req| {
            let seen = seen.clone();
            async move {
                record_request(&req, &seen);
                match req.uri().path() {
                    "/first_page" => hyper::Response::builder()
                        .status(302)
                        .header("Location", "/second_page")
                        .body("redirecting...".into())
                        .unwrap(),
                    "/second_page" => hyper::Response::builder()
                        .body("final destination".into())
                        .unwrap(),
                    _ => panic!("unknown path"),
                }
            }
        })
    };

    get_command()
        .arg(server.url("/first_page"))
        .args(["--follow", "--auth=user:pass"])
        .arg("cookie:session=abc123")
        .assert()
        // The destination body is shown directly: no error status, no
        // "you are leaving this site" interstitial to click through.
        .success()
        .stdout(contains("final destination"));

    server.assert_hits(2);

    let requests = seen_requests(&seen);
    assert_eq!(
        requests.len(),
        2,
        "both the redirecting response and its target must be requested"
    );
    assert_eq!(requests[1].0, "/second_page");

    let authorization = &requests[0].1;
    assert!(
        authorization.is_some(),
        "the first request should carry an Authorization header"
    );
    assert_eq!(
        &requests[1].1, authorization,
        "a same-origin redirect must keep the Authorization header"
    );
    assert!(
        requests[1]
            .2
            .as_deref()
            .map_or(false, |cookie| cookie.contains("session=abc123")),
        "a same-origin redirect must keep the session cookie, got {:?}",
        requests[1].2
    );
}

/// The same holds for a 307 redirect, whose body and method are preserved:
/// credentials are preserved too.
#[test]
fn same_origin_307_redirect_keeps_credentials_284ea392() {
    let seen: SeenRequests = Arc::default();

    let server = {
        let seen = seen.clone();
        server::http(move |req| {
            let seen = seen.clone();
            async move {
                record_request(&req, &seen);
                match req.uri().path() {
                    "/first_page" => hyper::Response::builder()
                        .status(307)
                        .header("Location", "/second_page")
                        .body("redirecting...".into())
                        .unwrap(),
                    "/second_page" => hyper::Response::builder()
                        .body("final destination".into())
                        .unwrap(),
                    _ => panic!("unknown path"),
                }
            }
        })
    };

    get_command()
        .arg(server.url("/first_page"))
        .args(["--follow", "--auth=user:pass"])
        .assert()
        .success()
        .stdout(contains("final destination"));

    server.assert_hits(2);

    let requests = seen_requests(&seen);
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[1].0, "/second_page");
    assert!(
        requests[0].1.is_some(),
        "the first request should carry an Authorization header"
    );
    assert_eq!(
        &requests[1].1, &requests[0].1,
        "a same-origin (307) redirect must keep the Authorization header"
    );
}

/// Control: a redirect to a different origin still counts as cross-domain, so
/// the credentials are stripped there. This keeps the same-origin assertions
/// honest: they distinguish the two branches instead of asserting that
/// nothing is ever treated as cross-domain.
#[test]
fn cross_origin_redirect_strips_credentials_284ea392() {
    let seen: SeenRequests = Arc::default();

    let target = {
        let seen = seen.clone();
        server::http(move |req| {
            let seen = seen.clone();
            async move {
                record_request(&req, &seen);
                hyper::Response::builder()
                    .body("final destination".into())
                    .unwrap()
            }
        })
    };

    let target_url = target.url("/second_page");
    let server = server::http(move |req| {
        let target_url = target_url.clone();
        async move {
            assert!(req.headers().get("authorization").is_some());
            hyper::Response::builder()
                .status(302)
                .header("Location", target_url)
                .body("redirecting...".into())
                .unwrap()
        }
    });

    get_command()
        .arg(server.base_url())
        .args(["--follow", "--auth=user:pass"])
        .assert()
        .success()
        .stdout(contains("final destination"));

    server.assert_hits(1);
    target.assert_hits(1);

    let requests = seen_requests(&seen);
    assert_eq!(requests.len(), 1);
    assert_eq!(
        requests[0].1, None,
        "a cross-origin redirect must strip the Authorization header"
    );
}
