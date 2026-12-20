//! Tests that link rendering degrades gracefully on terminals without OSC 8
//! hyperlink support instead of dumping raw escape sequences.

use hyper::header::HeaderValue;

use crate::prelude::*;

const FAQ_URL: &str = "https://github.com/ducaale/xh/blob/master/FAQ.md#header-value-encoding";

/// Every environment variable that the terminal capability probe looks at.
/// Clearing all of them makes the "this terminal cannot render OSC 8" path the
/// only possible outcome, regardless of the host we run the tests on.
const HYPERLINK_ENV_VARS: &[&str] = &[
    "FORCE_HYPERLINK",
    "DOMTERM",
    "VTE_VERSION",
    "TERM_PROGRAM",
    "TERM",
    "COLORTERM",
    "WT_SESSION",
    "KONSOLE_VERSION",
];

/// Remove SGR/CSI color escapes so the assertions read as the text the user
/// actually sees. OSC 8 hyperlink sequences (`ESC ] 8 ; ; ...`) are deliberately
/// left alone, since whether they show up is the thing under test.
fn strip_color_codes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' && chars.peek() == Some(&'[') {
            chars.next();
            for c in chars.by_ref() {
                if ('@'..='~').contains(&c) {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Serves a single response whose `Hello` header is valid UTF-8 but not ASCII,
/// which is what makes xh print "(UTF-8: ...)" next to the latin1 rendering.
fn utf8_header_server() -> server::Server {
    server::http(|_req| async move {
        hyper::Response::builder()
            .header(
                "hello",
                HeaderValue::from_bytes("你好呀".as_bytes()).unwrap(),
            )
            .header("Date", "N/A")
            .body("".into())
            .unwrap()
    })
}

/// Run `xh` against `server` with coloring enabled (which is what enables the
/// hyperlink code path) and with `env` applied on top of a hyperlink-free
/// environment.
fn render_with_plain_terminal(server: &server::Server, env: Option<(&str, &str)>) -> String {
    let mut cmd = get_command();
    for var in HYPERLINK_ENV_VARS {
        cmd.env_remove(var);
    }
    if let Some((key, value)) = env {
        cmd.env(key, value);
    }
    let output = cmd
        .arg("--pretty=colors")
        .arg(server.base_url())
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let stdout = String::from_utf8_lossy(&output).into_owned();
    strip_color_codes(&stdout)
}

#[test]
fn utf8_header_hint_has_no_hyperlink_escapes_without_terminal_support_3db7c40f() {
    let server = utf8_header_server();
    let stdout = render_with_plain_terminal(&server, None);

    // No OSC 8 opener/terminator may appear anywhere in the output.
    assert!(
        !stdout.contains("\u{1b}]8;;"),
        "output must not contain OSC 8 hyperlink escapes:\n{stdout:?}"
    );
    assert!(
        !stdout.contains("\u{1b}]"),
        "output must not contain OSC escapes:\n{stdout:?}"
    );

    // The hint is still fully readable: the latin1 rendering of the header
    // (with control characters replaced) plus a plain, copy-pasteable
    // "(UTF-8: <value>)" suggestion, so it survives log viewers and pagers
    // that do not understand escape sequences.
    assert!(
        stdout.contains("Hello: ä½\u{a0}å¥½å\u{fffd}\u{fffd} (UTF-8: 你好呀)\n"),
        "expected the plain Latin-1 and UTF-8 renderings in:\n{stdout:?}"
    );
}

#[test]
fn utf8_header_hint_uses_wellformed_hyperlink_when_supported_3db7c40f() {
    let server = utf8_header_server();
    let stdout = render_with_plain_terminal(&server, Some(("FORCE_HYPERLINK", "1")));

    // Exactly one link: one opener and one terminator.
    assert_eq!(
        stdout.matches("\u{1b}]8;;").count(),
        2,
        "expected exactly one OSC 8 opener/terminator pair in:\n{stdout:?}"
    );
    assert!(
        stdout.contains(&format!(
            "\u{1b}]8;;{FAQ_URL}\u{1b}\\UTF-8\u{1b}]8;;\u{1b}\\"
        )),
        "expected a well-formed hyperlink around 'UTF-8' in:\n{stdout:?}"
    );

    // The link label is the user-visible text and the plain form is gone.
    assert!(
        !stdout.contains("(UTF-8: "),
        "hyperlink-capable output should not use the plain form:\n{stdout:?}"
    );
    assert!(
        stdout.contains(" (") && stdout.contains(": 你好呀)\n"),
        "expected the UTF-8 suggestion right after the link in:\n{stdout:?}"
    );
}
