//! Black-box tests for `xh --generate man`.
//!
//! The man page documents the `REQUEST_ITEM` positional argument. Its section
//! must be filled from that argument's own help text: if the wrong argument is
//! picked when looking the help up, another option's description (e.g.
//! `--json`'s) ends up under the positional arguments and the request-item
//! syntax users need (`key==value`, `key=value`, `key:=value`, `key@filename`,
//! `header:value`, ...) disappears from the manual.

use assert_cmd::cmd::Command;

/// Generate the man page the way a user would, and return it as text.
fn generate_manpage_e0b4b522() -> String {
    let assert = Command::cargo_bin("xh")
        .unwrap()
        .env("HOME", "")
        .env("NETRC", "")
        .env("XH_CONFIG_DIR", "")
        // Keep the embedded date deterministic (see SOURCE_DATE_EPOCH handling).
        .env("SOURCE_DATE_EPOCH", "0")
        .args(["--generate", "man"])
        .assert()
        .success();
    String::from_utf8(assert.get_output().stdout.clone()).expect("man page is not valid UTF-8")
}

/// The part of the man page that documents the positional arguments, i.e.
/// everything between the `POSITIONAL ARGUMENTS` and `OPTIONS` headings.
fn positional_arguments_section_e0b4b522(manpage: &str) -> &str {
    let start = manpage
        .find(".SH POSITIONAL ARGUMENTS")
        .expect("man page is missing the POSITIONAL ARGUMENTS section");
    let rest = &manpage[start..];
    let end = rest
        .find(".SH OPTIONS")
        .expect("man page is missing the OPTIONS section");
    &rest[..end]
}

#[test]
fn man_page_documents_request_item_syntax_e0b4b522() {
    let manpage = generate_manpage_e0b4b522();

    // Compare against the text as a reader sees it, without roff markup and
    // escaping.
    let plain = manpage.replace("\\-", "-").replace("\\fI", "").replace("\\fR", "");
    let positionals = positional_arguments_section_e0b4b522(&plain);

    for expected in [
        "[REQUEST_ITEM ...]",
        "Optional key-value pairs to be included in the request.",
        "key==value",
        "Add a query string to the URL.",
        "key=value",
        "key:=value",
        "key@filename",
        "Upload a file (requires --form or --multipart).",
        "@filename",
        "Use a file as the request body.",
        "header:value",
        "header;",
        "Add a header with an empty value.",
    ] {
        assert!(
            positionals.contains(expected),
            "the REQUEST_ITEM section of the man page is missing {expected:?}\n\
             --- section ---\n{positionals}"
        );
    }

    // The `--json` description belongs to the OPTIONS section, never to the
    // positional arguments.
    assert!(
        plain.contains("(default) Serialize data items from the command line as a JSON object."),
        "the man page no longer documents --json at all"
    );
    assert!(
        positionals.contains("The HTTP method to use for the request."),
        "the METHOD positional is not documented\n--- section ---\n{positionals}"
    );
    assert!(
        positionals.contains("The URL to request."),
        "the URL positional is not documented\n--- section ---\n{positionals}"
    );
    assert!(
        !positionals.contains("Serialize data items from the command line"),
        "the REQUEST_ITEM section documents --json instead of the request items\n\
         --- section ---\n{positionals}"
    );
}
