//! The binary-data banner in `Printer::print_response_body` is reserved for
//! bodies that actually contain binary data. Every other body-read failure has
//! to reach the user as a real error (non-zero exit plus a message saying what
//! went wrong), not as "binary data not shown in terminal".
//!
//! These tests drive the streaming, terminal branch of `print_response_body`,
//! where the printer matches on the error returned by `print_body_stream`: the
//! `FoundBinaryData` sentinel prints the banner, any other error is propagated.
//! Widening that match guard to `true` would hide genuine read/decoding
//! failures behind the banner and exit successfully.

use predicates::prelude::PredicateBooleanExt;
use predicates::str::contains;

use crate::prelude::*;

#[test]
fn gzip_decode_failure_is_not_reported_as_binary_71cc1543() {
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            // The declared encoding keeps the streaming decoder from reading
            // ahead, so the failure happens while the body is being printed.
            .header("Content-Type", "text/plain; charset=utf-8")
            // ...but these bytes are not a gzip stream.
            .header("Content-Encoding", "gzip")
            .body(b"this is not gzip data".as_ref().into())
            .unwrap()
    });

    get_command()
        .args(["--print=b", "--stream", &server.base_url()])
        .assert()
        // The command fails instead of pretending the body was simply binary.
        .failure()
        // The user sees the real decoding error...
        .stderr(contains("error decoding gzip response body"))
        // ...and not the binary-data banner.
        .stdout(contains("NOTE: binary data not shown in terminal").not());
}

#[test]
fn binary_body_still_shows_the_notice_71cc1543() {
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            .header("Content-Type", "text/plain; charset=utf-8")
            .body(b"foo\0bar".as_ref().into())
            .unwrap()
    });

    get_command()
        .args(["--print=b", "--stream", &server.base_url()])
        .assert()
        .success()
        .stdout(BINARY_SUPPRESSOR);
}
