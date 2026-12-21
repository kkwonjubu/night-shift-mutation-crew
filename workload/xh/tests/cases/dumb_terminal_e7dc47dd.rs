//! Tests for how `Buffer::guess_pretty` interprets the `TERM` environment
//! variable: only the literal value `dumb` should turn off colored output.
//!
//! The `--download` flag routes xh's own output (response headers, progress
//! messages) through a buffer that always reports itself as a terminal, so it
//! reaches the `TERM` check even while the test captures its output through a
//! pipe. That makes the colored/plain distinction observable without a pty.
//!
//! Windows builds use console APIs instead of ANSI escapes for this buffer, so
//! the assertions only make sense on unix.
#![cfg(unix)]

use std::fs;

use tempfile::tempdir;

use crate::prelude::*;

/// Runs `xh --download` with the given `TERM` value and returns what it wrote
/// to stderr, plus asserts the downloaded file arrived intact.
fn download_stderr(term: &str) -> String {
    let dir = tempdir().unwrap();
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            .header("Content-Type", "text/plain")
            .header("X-Custom", "custom-value")
            .body("file contents\n".into())
            .unwrap()
    });

    let outfile = dir.path().join("outfile");
    let assert = redirecting_command()
        // A user config or environment must not override the TERM we set.
        .env_remove("NO_COLOR")
        .env("TERM", term)
        .arg("--download")
        .arg("--output")
        .arg(&outfile)
        .arg(server.base_url())
        .assert()
        .success();

    assert_eq!(fs::read_to_string(&outfile).unwrap(), "file contents\n");
    String::from_utf8_lossy(&assert.get_output().stderr).into_owned()
}

#[test]
fn non_dumb_term_gets_colored_output_on_a_terminal_e7dc47dd() {
    let stderr = download_stderr("xterm-256color");

    assert!(
        stderr.contains("\x1b["),
        "expected ANSI colors for TERM=xterm-256color, got: {stderr:?}"
    );
    // The response header is still shown, just colorized.
    assert!(stderr.contains("X-Custom"), "got: {stderr:?}");
}

#[test]
fn dumb_term_disables_colors_e7dc47dd() {
    let stderr = download_stderr("dumb");

    assert!(
        !stderr.contains('\x1b'),
        "expected plain output for TERM=dumb, got: {stderr:?}"
    );
    assert!(stderr.contains("HTTP/1.1 200 OK"), "got: {stderr:?}");
    assert!(stderr.contains("X-Custom: custom-value"), "got: {stderr:?}");
}
