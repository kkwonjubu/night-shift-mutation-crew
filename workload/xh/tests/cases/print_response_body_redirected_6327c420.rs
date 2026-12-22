//! Check the `!buffer.is_terminal()` branch of `Printer::print_response_body`:
//! when stdout is redirected, a text body is decoded and rendered through the
//! requested pretty mode (`--pretty=colors` highlights it, `--pretty=format`
//! pretty-prints it), and only an unformatted body is copied through verbatim.
//!
//! The condition guarding that branch is a disjunction of the pretty flags, so
//! every combination except "all flags off" must render the body. These tests
//! pin the two mixed combinations (`colors` only and `format` only), where a
//! conjunction would silently fall back to printing raw bytes.

use crate::prelude::*;

const JSON_BODY: &str = "{\"key\":1,\"list\":[1,2,3]}";

/// Remove ANSI SGR sequences (`ESC [ ... m`) so the visible text can be checked.
fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            for c in chars.by_ref() {
                if c == 'm' {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn json_server() -> server::Server {
    server::http(|_req| async move {
        hyper::Response::builder()
            .header("Content-Type", "application/json")
            .body(JSON_BODY.into())
            .unwrap()
    })
}

fn stdout_of(args: &[&str]) -> String {
    let server = json_server();
    let output = redirecting_command()
        .args(["--print=b", &server.base_url()])
        .args(args)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    String::from_utf8(output).unwrap()
}

#[test]
fn redirected_output_with_colors_only_is_still_highlighted_6327c420() {
    // Color on, JSON/XML formatting off: the `self.color` operand alone must
    // open the rendering branch, so the body is syntax highlighted.
    let stdout = stdout_of(&["--pretty=colors"]);

    assert!(
        stdout.contains('\x1b'),
        "a redirected body requested with --pretty=colors should still be \
         colorized, got {stdout:?}"
    );
    let visible = strip_ansi(&stdout);
    assert!(
        visible.contains(JSON_BODY),
        "the visible body text should survive highlighting, got {visible:?}"
    );
}

#[test]
fn redirected_output_with_format_only_is_still_pretty_printed_6327c420() {
    // Color off, JSON formatting on: the `self.format_json` operand alone must
    // open the rendering branch, so compact JSON is pretty-printed.
    let stdout = stdout_of(&["--pretty=format"]);

    assert_ne!(
        stdout.trim_end(),
        JSON_BODY,
        "--pretty=format should reformat compact JSON instead of copying it, \
         got {stdout:?}"
    );
    assert!(
        stdout.contains("\n    \"key\": 1"),
        "--pretty=format should indent JSON keys by four spaces, got {stdout:?}"
    );
    assert!(
        stdout.contains("\n    \"list\": ["),
        "--pretty=format should indent JSON arrays, got {stdout:?}"
    );
}

#[test]
fn redirected_output_with_json_formatting_only_is_pretty_printed_6327c420() {
    // Color off and XML formatting off, JSON formatting on specifically: the
    // JSON formatting flag alone must open the rendering branch.
    let stdout = stdout_of(&["--pretty=none", "--format-options=json.format:true"]);

    assert_ne!(
        stdout.trim_end(),
        JSON_BODY,
        "json.format:true should reformat compact JSON instead of copying it, \
         got {stdout:?}"
    );
    assert!(
        stdout.contains("\n    \"key\": 1"),
        "json.format:true should indent JSON keys by four spaces, got {stdout:?}"
    );
    assert!(
        !stdout.contains('\x1b'),
        "--pretty=none should not colorize the body, got {stdout:?}"
    );
}

#[test]
fn redirected_output_with_no_pretty_mode_is_printed_verbatim_6327c420() {
    // Neither color nor formatting: the body is copied through untouched.
    let stdout = stdout_of(&["--pretty=none"]);

    assert_eq!(
        stdout, JSON_BODY,
        "--pretty=none should print the body byte for byte"
    );
}

#[test]
fn redirected_output_with_colors_and_format_is_rendered_6327c420() {
    // Both flags on: formatting and coloring are applied together.
    let stdout = stdout_of(&["--pretty=all"]);

    assert!(
        stdout.contains('\x1b'),
        "--pretty=all should colorize a redirected body, got {stdout:?}"
    );
    let visible = strip_ansi(&stdout);
    assert!(
        visible.contains("\n    \"key\": 1"),
        "--pretty=all should also pretty-print the body, got {visible:?}"
    );
}
