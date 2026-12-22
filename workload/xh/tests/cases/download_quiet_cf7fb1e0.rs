//! `--quiet` must silence the progress reporting that a download otherwise
//! writes to stderr.
//!
//! `run` decides once, before handing the response to `download_file`, whether
//! the download is quiet (`args.quiet > 0`). Getting that comparison backwards
//! (`< 0`, which never holds for the `u8` counter) leaves every download in
//! "chatty" mode, so `--quiet -q` would still print the `Downloading ... to ...`
//! line, the progress bar and the `Done. ...` summary. The assertions below
//! therefore check both sides of that decision as the user sees it: with one or
//! two `--quiet` flags stderr must stay completely empty, and without them the
//! same download must still report its progress (that direction is the control:
//! it holds on both the original and the mutated code).

use std::fs;

use predicates::str::contains;
use tempfile::tempdir;

use crate::prelude::*;

/// Body served by the local test server. `HumanBytes` renders its 14 bytes as
/// `14 B`, which is what the progress messages quote.
const BODY: &str = "file contents\n";

/// A local server that always answers with [`BODY`] and a `Content-Length`, so
/// that the download has a known total size.
fn body_server() -> server::Server {
    server::http(|_req| async move {
        hyper::Response::builder()
            .header(hyper::header::CONTENT_TYPE, "application/octet-stream")
            .body(BODY.into())
            .unwrap()
    })
}

/// Run `xh --download --output <file>` with the given extra flags and return
/// the captured stderr.
fn download_stderr(dir: &tempfile::TempDir, flags: &[&str]) -> String {
    let server = body_server();
    let outfile = dir.path().join("outfile");

    let assertion = get_command()
        .arg("--download")
        .args(flags)
        .arg("--output")
        .arg(&outfile)
        .arg(server.base_url())
        .assert()
        .success();

    assert_eq!(fs::read_to_string(&outfile).unwrap(), BODY);
    String::from_utf8_lossy(&assertion.get_output().stderr).into_owned()
}

#[test]
fn quiet_download_prints_no_progress_cf7fb1e0() {
    let dir = tempdir().unwrap();
    let stderr = download_stderr(&dir, &["--quiet"]);

    assert!(
        stderr.is_empty(),
        "`--quiet` must suppress the download progress output, but stderr was: {stderr:?}"
    );
}

#[test]
fn double_quiet_download_prints_no_progress_cf7fb1e0() {
    let dir = tempdir().unwrap();
    let stderr = download_stderr(&dir, &["-q", "-q"]);

    assert!(
        stderr.is_empty(),
        "`-q -q` must suppress the download progress output, but stderr was: {stderr:?}"
    );
}

#[test]
fn download_without_quiet_still_prints_progress_cf7fb1e0() {
    let dir = tempdir().unwrap();
    let server = body_server();
    let outfile = dir.path().join("outfile");

    get_command()
        .arg("--download")
        .arg("--output")
        .arg(&outfile)
        .arg(server.base_url())
        .assert()
        .success()
        .stderr(contains("Downloading 14 B to"))
        .stderr(contains("Done. 14 B"));

    assert_eq!(fs::read_to_string(&outfile).unwrap(), BODY);
}
