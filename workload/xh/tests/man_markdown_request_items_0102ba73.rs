//! Regression test for `xh --generate man-markdown`.
//!
//! The `[REQUEST_ITEM ...]` entry of the generated manual page must document
//! the request item separators (the help text of the `raw_rest_args`
//! positional), not the help of some other argument.

use assert_cmd::cmd::Command;
use indoc::indoc;

fn xh() -> Command {
    let mut cmd = Command::new(assert_cmd::cargo::cargo_bin!("xh"));
    cmd.env("RUST_BACKTRACE", "0");
    cmd.env("XH_TEST_MODE", "1");
    cmd.env("XH_TEST_MODE_TERM", "1");
    cmd
}

#[test]
fn man_markdown_request_items_document_the_separators_0102ba73() {
    let stdout = xh()
        .args(["--generate", "man-markdown"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let markdown = String::from_utf8(stdout).expect("man-markdown output is not valid UTF-8");

    // Cut out the REQUEST_ITEM entry: from its heading up to the next section.
    let start = markdown
        .find("- `[REQUEST_ITEM ...]`:")
        .expect("the generated markdown does not document [REQUEST_ITEM ...]");
    let section = &markdown[start..];
    let end = section
        .find("\n## OPTIONS")
        .expect("the generated markdown has no OPTIONS section after [REQUEST_ITEM ...]");
    let section = section[..end].trim();

    // Blank lines only carry the help text's indentation, so the comparison is
    // on the non-blank lines: every documented line, its indentation and its
    // position in the list must match.
    let actual: Vec<&str> = section
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty())
        .collect();
    let expected: Vec<&str> = indoc! {r#"
            - `[REQUEST_ITEM ...]`:

              Optional key-value pairs to be included in the request.

              The separator is used to determine the type:

              - `key==value`: Add a query string to the URL.

              - `key=value`: Add a JSON property (--json) or form field (--form) to the request body.

              - `key:=value`: Add a field with a literal JSON value to the request body.

                Example: `numbers:=[1,2,3] enabled:=true`

              - `key@filename`: Upload a file (requires --form or --multipart).

                To set the filename and mimetype, `;type=` and `;filename=` can be used respectively.

                Example: `pfp@ra.jpg;type=image/jpeg;filename=profile.jpg`

              - `@filename`: Use a file as the request body.

              - `header:value`: Add a header, e.g. `user-agent:foobar`

              - `header:`: Unset a header, e.g. `connection:`

              - `header;`: Add a header with an empty value.

              An `@` prefix can be used to read a value from a file. For example: `x-api-key:@api-key.txt`.

              A backslash can be used to escape special characters, e.g. `weird\:key=value`.

              To construct a complex JSON object, the REQUEST_ITEM's key can be set to a JSON path instead of a field name. For more information on this syntax, refer to https://httpie.io/docs/cli/nested-json.
        "#}
    .lines()
    .map(str::trim_end)
    .filter(|line| !line.is_empty())
    .collect();

    assert_eq!(actual, expected);

    // The entry must not fall back to another argument's help (the bug that
    // this test targets): `--json`'s long help is what a generator looking at
    // the wrong argument would emit instead of the separator list.
    assert!(
        !section.contains("Serialize data items from the command line"),
        "the [REQUEST_ITEM ...] entry documents --json instead of the request item separators:\n{section}"
    );
}
