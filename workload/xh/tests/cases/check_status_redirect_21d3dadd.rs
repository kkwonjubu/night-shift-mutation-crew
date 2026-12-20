use crate::prelude::*;

/// Without `--follow` a 3xx response is the final response, so status checking
/// must treat it as a failure: exit code 3 plus a warning on stderr.
#[test]
fn redirect_status_without_follow_exits_3_21d3dadd() {
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            .status(302)
            .header("Location", "/elsewhere")
            .body("".into())
            .unwrap()
    });

    redirecting_command()
        .arg(server.base_url())
        .assert()
        .code(3)
        .stdout("")
        .stderr("xh: warning: HTTP 302 Found\n");
}

/// With `--follow` a redirect that the client refuses to follow is passed
/// through to the user, but it is not a status failure: exit code 0.
#[test]
fn redirect_status_with_follow_is_not_a_failure_21d3dadd() {
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            .status(302)
            .header("location", "//")
            .body("".into())
            .unwrap()
    });

    redirecting_command()
        .arg("--follow")
        .arg(server.base_url())
        .assert()
        .success()
        .stdout("")
        .stderr("xh: warning: Redirect to invalid URL: \"//\"\n");
}
