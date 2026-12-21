//! End-to-end checks for the markdown manual that `xh --generate man-markdown`
//! prints.
//!
//! The manual is assembled from `doc/md-template.md` plus the CLI's own help
//! text, so these tests compare the produced document against the structure and
//! wording a user actually reads instead of only checking that the command
//! exits successfully.

use std::process::Command;

/// The same clean environment the other CLI tests use, so the generated
/// document doesn't pick up the developer's config files.
fn get_command() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_xh"));
    cmd.env("HOME", "");
    cmd.env("NETRC", "");
    cmd.env("XH_CONFIG_DIR", "");
    cmd.env("XH_TEST_MODE", "1");
    cmd.env("XH_TEST_MODE_TERM", "1");
    cmd.env("RUST_BACKTRACE", "0");
    cmd
}

/// Run `xh --generate man-markdown` and return the markdown it printed.
fn generate_markdown() -> String {
    let output = get_command()
        .args(["--generate", "man-markdown"])
        .output()
        .expect("failed to run xh");
    assert!(
        output.status.success(),
        "xh --generate man-markdown failed with {}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("the generated manual is not valid UTF-8")
}

/// Drop trailing whitespace from every line so that comparisons only depend on
/// the printed text, not on the blank separators the template pads with spaces.
fn normalize(text: &str) -> String {
    text.lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn markdown_manual_has_the_expected_document_structure_a2773e91() {
    let markdown = generate_markdown();
    let normalized = normalize(&markdown);

    // The document starts with the template's name, synopsis and description
    // sections, verbatim.
    let expected_start = "\
## NAME

`xh` - Friendly and fast tool for sending HTTP requests

## SYNOPSIS

```
xh [OPTIONS] [METHOD] URL [REQUEST_ITEM ...]
```

## DESCRIPTION

**xh** is an HTTP client with a friendly command line interface. It strives to
have readable output and easy-to-use options.
";
    assert!(
        normalized.starts_with(expected_start),
        "the manual does not start with the expected name/synopsis/description \
         sections:\n{markdown}"
    );

    // ... and it carries every section of the template.
    for heading in [
        "## POSITIONAL ARGUMENTS",
        "## OPTIONS",
        "## EXIT STATUS",
        "## ENVIRONMENT",
        "## FILES",
        "## EXAMPLES",
        "## REPORTING BUGS",
        "## SEE ALSO",
    ] {
        assert!(
            markdown.contains(&format!("\n{heading}\n")),
            "the manual is missing the {heading:?} section:\n{markdown}"
        );
    }

    // The template's placeholders were replaced with generated content.
    assert!(
        !markdown.contains("{{request_items}}") && !markdown.contains("{{options}}"),
        "the manual still contains unsubstituted template placeholders:\n{markdown}"
    );

    // A full manual, not a truncated stub: the template alone is ~160 lines and
    // the generated options section is longer than that.
    assert!(
        markdown.lines().count() > 300,
        "the manual is suspiciously short ({} lines)",
        markdown.lines().count()
    );

    // The manual ends with the template's closing sections.
    assert!(
        normalized.ends_with(
            "curl(1), http(1)\n\n\
             HTTPie's online documentation https://httpie.io/docs/cli"
        ),
        "the manual does not end with the expected SEE ALSO section:\n{markdown}"
    );
}

#[test]
fn markdown_manual_renders_request_item_and_option_help_a2773e91() {
    let markdown = generate_markdown();

    // REQUEST_ITEM syntax is rendered from the CLI's long help as a nested,
    // indented list.
    for expected in [
        "  Optional key-value pairs to be included in the request.",
        "  The separator is used to determine the type:",
        "  - `key==value`: Add a query string to the URL.",
        "  - `key:=value`: Add a field with a literal JSON value to the request body.",
        "  - `@filename`: Use a file as the request body.",
        "  - `header:value`: Add a header, e.g. `user-agent:foobar`",
        "  A backslash can be used to escape special characters, e.g. `weird\\:key=value`.",
    ] {
        assert!(
            markdown.contains(expected),
            "the manual is missing {expected:?}:\n{markdown}"
        );
    }

    // Options appear with their short and long flags followed by their help.
    assert!(
        markdown.contains(
            "- `-j`, `--json`: (default) Serialize data items from the command line as a JSON object."
        ),
        "the manual does not document --json:\n{markdown}"
    );
    assert!(
        markdown.contains("  Overrides both --form and --multipart."),
        "the manual drops the indented continuation of --json's help:\n{markdown}"
    );
    assert!(
        markdown.contains("  - `all`: (default) Enable both coloring and formatting"),
        "the manual does not render --pretty's possible values as a list:\n{markdown}"
    );

    // Double quotes in the help text are turned into markdown code spans.
    assert!(
        markdown.contains(
            "  Defaults to `format` if the NO_COLOR env is set and to `none` if stdout is not tty."
        ),
        "the manual does not escape the quotes in --pretty's help:\n{markdown}"
    );
    assert!(
        !markdown.contains("Defaults to \"format\""),
        "the manual kept raw double quotes instead of code spans:\n{markdown}"
    );

    // --generate documents itself, including every kind it accepts.
    assert!(
        markdown.contains(
            "- `--generate=KIND`: Generate shell completions or man pages. Possible values are:"
        ),
        "the manual does not document --generate:\n{markdown}"
    );
    for expected in [
        "  - `complete-bash`: Generate completions for bash",
        "  - `complete-elvish`: Generate completions for elvish",
        "  - `complete-fish`: Generate completions for fish",
        "  - `complete-nushell`: Generate completions for nushell",
        "  - `complete-powershell`: Generate completions for powershell",
        "  - `complete-zsh`: Generate completions for zsh",
        "  - `man`: Generate manual page in roff format",
        "  - `man-markdown`: Generate manual page in markdown format",
    ] {
        assert!(
            markdown.contains(expected),
            "the manual is missing {expected:?}:\n{markdown}"
        );
    }
    assert!(
        markdown.contains("  Example: xh --generate=complete-bash > xh.bash."),
        "the manual drops the last line of --generate's help:\n{markdown}"
    );
}
