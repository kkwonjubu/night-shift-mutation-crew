//! Tests for the Markdown manual page produced by `xh --generate man-markdown`.
//!
//! Option help texts may contain an indented block of definitions followed by
//! ordinary prose again (after the block, the text is de-indented). In the
//! generated page such prose lines carry exactly two leading spaces, i.e. they
//! line up with the option description itself, while only the deeper block
//! content is indented further.

use assert_cmd::cmd::Command;

fn get_generate_command() -> Command {
    let mut cmd = Command::new(assert_cmd::cargo::cargo_bin!("xh"));
    cmd.env("HOME", "");
    cmd.env("NETRC", "");
    cmd.env("XH_CONFIG_DIR", "");
    cmd.env("XH_TEST_MODE", "1");
    cmd
}

fn generate_markdown() -> String {
    let output = get_generate_command()
        .args(["--generate", "man-markdown"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "`xh --generate man-markdown` failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn line_containing<'a>(text: &'a str, needle: &str) -> &'a str {
    text.lines()
        .find(|line| line.contains(needle))
        .unwrap_or_else(|| panic!("no line containing {needle:?} in:\n{text}"))
}

/// The `--pretty` help text has an indented list of possible values, and then
/// a final sentence about the default that is *not* indented. That sentence
/// must be rendered with two leading spaces, not as part of the deeper block.
#[test]
fn pretty_option_default_text_keeps_two_space_indent_f047ed79() {
    let markdown = generate_markdown();

    assert_eq!(
        line_containing(&markdown, "Defaults to `format`"),
        "  Defaults to `format` if the NO_COLOR env is set and to `none` if stdout is not tty."
    );
}

/// The `--print` help text has an indented list of format letters, and then an
/// unindented `Example:` line. The example must be rendered with two leading
/// spaces (outside the block), while the block's definitions are bullet items.
#[test]
fn print_option_example_keeps_two_space_indent_f047ed79() {
    let markdown = generate_markdown();

    assert_eq!(
        line_containing(&markdown, "- `H`: request headers"),
        "  - `H`: request headers"
    );
    assert_eq!(
        line_containing(&markdown, "Example: --print=Hb"),
        "  Example: --print=Hb."
    );
}
