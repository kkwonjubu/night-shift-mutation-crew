//! Check that `text/css` bodies are routed through the CSS syntax highlighter
//! (the `ContentType::Css` arm of `Printer::print_body_text`) instead of the
//! plain-text fallback used for other content types.

use predicates::str::contains;

use crate::prelude::*;

const CSS_BODY: &str = "body {\n  color: red;\n}\n";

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

fn css_server() -> server::Server {
    server::http(|_req| async move {
        hyper::Response::builder()
            .header("Content-Type", "text/css")
            .body(CSS_BODY.into())
            .unwrap()
    })
}

#[test]
fn css_body_is_syntax_highlighted_5341c29e() {
    let server = css_server();
    let output = color_command()
        .args(["--print=b", "--pretty=colors", &server.base_url()])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let stdout = String::from_utf8(output).unwrap();

    // The CSS was passed through the highlighter, which adds color escapes.
    assert!(
        stdout.contains('\x1b'),
        "expected colored output for a CSS body, got {stdout:?}"
    );
    // ...but the visible text is still the CSS source, unmodified.
    assert!(
        strip_ansi(&stdout).contains(CSS_BODY),
        "expected the CSS source in the output, got {stdout:?}"
    );
}

#[test]
fn plain_text_body_is_not_css_highlighted_5341c29e() {
    // Same payload served as text/plain goes through the generic fallback,
    // which prints it verbatim without highlighting.
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            .header("Content-Type", "text/plain")
            .body(CSS_BODY.into())
            .unwrap()
    });
    color_command()
        .args(["--print=b", "--pretty=colors", &server.base_url()])
        .assert()
        .success()
        .stdout(contains(CSS_BODY));
}
