//! `Printer::print_response_body` decides whether the response body is eligible
//! for its formatting/coloring path with the guard
//!
//! ```text
//! (self.color || self.format_json || self.format_xml) && content_type.is_text()
//! ```
//!
//! When the output is redirected (not a terminal) *any single* one of those
//! switches being on must be enough to pretty print the body. If the second
//! `||` degrades into an `&&`, the guard only holds when both the JSON *and* the
//! XML formatter are enabled, so a user who asked for just one of them silently
//! gets the raw, unformatted payload instead.

use indoc::indoc;

use crate::prelude::*;

/// `json.format:true` alone (color and XML formatting off) must still pretty
/// print a JSON body that is written to a redirected (non-terminal) stdout.
#[test]
fn redirected_json_body_is_formatted_when_json_format_is_the_only_switch_f84dfb32() {
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            .header("content-type", "application/json")
            .body(r#"{"hello":"world"}"#.into())
            .unwrap()
    });
    redirecting_command()
        .args([
            "--print=b",
            "--pretty=none",
            "--format-options=json.format:true",
            &server.base_url(),
        ])
        .assert()
        .stdout(indoc! {r#"
            {
                "hello": "world"
            }

        "#});
}

/// `xml.format:true` alone (color and JSON formatting off) must still pretty
/// print an XML body that is written to a redirected (non-terminal) stdout.
#[test]
fn redirected_xml_body_is_formatted_when_xml_format_is_the_only_switch_f84dfb32() {
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            .header("content-type", "application/xml")
            .body("<root><a>text</a></root>".into())
            .unwrap()
    });
    redirecting_command()
        .args([
            "--print=b",
            "--pretty=none",
            "--format-options=xml.format:true",
            &server.base_url(),
        ])
        .assert()
        .stdout(indoc! {r#"
            <root>
              <a>text</a>
            </root>

        "#});
}

/// Control: with every switch off the guard must still gate the formatting, so
/// the body is emitted verbatim (and without the blank line the formatting path
/// appends) rather than being prettified unconditionally.
#[test]
fn redirected_json_body_is_raw_when_all_switches_are_off_f84dfb32() {
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            .header("content-type", "application/json")
            .body(r#"{"hello":"world"}"#.into())
            .unwrap()
    });
    redirecting_command()
        .args(["--print=b", "--pretty=none", &server.base_url()])
        .assert()
        .stdout(r#"{"hello":"world"}"#);
}
