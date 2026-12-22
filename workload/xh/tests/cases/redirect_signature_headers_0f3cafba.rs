use predicates::str::contains;

use crate::prelude::*;

/// Report, in the response body, whether the signature-related headers arrived
/// and what the ordinary headers carried with them. The client prints the body,
/// so the test can tell "headers stripped" apart from "redirect broken".
fn describe(headers: &hyper::HeaderMap) -> String {
    let presence = |name: &str| {
        if headers.contains_key(name) {
            "present"
        } else {
            "absent"
        }
    };
    let value = |name: &str| {
        headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("<none>")
            .to_string()
    };
    format!(
        "signature: {}\nsignature-input: {}\nx-trace: {}\ncookie: {}\n",
        presence("signature"),
        presence("signature-input"),
        value("x-trace"),
        value("cookie"),
    )
}

/// `/first_page` redirects to `/target` with the given status; `/target` echoes
/// what it received as its own request headers.
fn redirecting_server(status: u16) -> server::Server {
    server::http(move |req| async move {
        match req.uri().path() {
            "/first_page" => hyper::Response::builder()
                .status(status)
                .header("Date", "N/A")
                .header("Location", "/target")
                .body("redirecting...".into())
                .unwrap(),
            "/target" => {
                let description = describe(req.headers());
                hyper::Response::builder()
                    .header("Date", "N/A")
                    .header("Content-Type", "text/plain")
                    .body(description.into())
                    .unwrap()
            }
            _ => panic!("unknown path"),
        }
    })
}

/// Follow `--follow` to `/target` with a request that carries message-signature
/// headers plus ordinary control headers.
fn follow_redirect(server: &server::Server) -> assert_cmd::assert::Assert {
    redirecting_command()
        .arg(server.url("/first_page"))
        .args([
            "--follow",
            "Signature: sig1=abc",
            "Signature-Input: sig1=(method path)",
            "X-Trace: keep-me",
            "Cookie: session=abc",
        ])
        .assert()
}

/// A followed 302 must not forward the original exchange's HTTP Message
/// Signature headers to the redirect target, while ordinary same-origin headers
/// (and cookies) still reach it.
#[test]
fn signature_headers_are_removed_by_302_redirect_0f3cafba() {
    let server = redirecting_server(302);

    follow_redirect(&server)
        .success()
        .stdout(contains("signature: absent"))
        .stdout(contains("signature-input: absent"))
        .stdout(contains("x-trace: keep-me"))
        .stdout(contains("cookie: session=abc"));

    server.assert_hits(2);
}

/// Same as above for a 307, where the request body and method are preserved: the
/// signature headers still must not be replayed against the redirect target.
#[test]
fn signature_headers_are_removed_by_307_redirect_0f3cafba() {
    let server = redirecting_server(307);

    follow_redirect(&server)
        .success()
        .stdout(contains("signature: absent"))
        .stdout(contains("signature-input: absent"))
        .stdout(contains("x-trace: keep-me"))
        .stdout(contains("cookie: session=abc"));

    server.assert_hits(2);
}

/// Control: without a redirect the very same signature headers are sent, so the
/// stripping seen above is specific to following a redirect rather than a
/// global header filter.
#[test]
fn signature_headers_are_sent_without_redirect_0f3cafba() {
    let server = redirecting_server(302);

    redirecting_command()
        .arg(server.url("/target"))
        .args([
            "Signature: sig1=abc",
            "Signature-Input: sig1=(method path)",
            "X-Trace: keep-me",
            "Cookie: session=abc",
        ])
        .assert()
        .success()
        .stdout(contains("signature: present"))
        .stdout(contains("signature-input: present"))
        .stdout(contains("x-trace: keep-me"))
        .stdout(contains("cookie: session=abc"));

    server.assert_hits(1);
}
