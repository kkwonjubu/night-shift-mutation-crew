//! Tests for the markdown man page produced by `xh --generate man-markdown`.
//!
//! Every option's help is rendered as a Markdown list item, and the paragraphs
//! of that help are nested below it:
//!
//! ```text
//! - `-p`, `--print=FORMAT`: String specifying what the output should contain
//!
//!   - `H`: request headers
//!
//!   Example: --print=Hb.
//! ```
//!
//! A continuation paragraph of an option sits exactly one level below the list
//! item (two spaces), while content that belongs to a structurally indented
//! block (a nested list) sits one level deeper (four spaces).

use std::process::{Command, Stdio};

/// Render the markdown man page the way a user would, through the CLI entry point.
fn generated_markdown() -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_xh"))
        .args(["--generate", "man-markdown"])
        .env("HOME", "")
        .env("NETRC", "")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run `xh --generate man-markdown`");
    assert!(
        output.status.success(),
        "`xh --generate man-markdown` failed with {}:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("generated markdown must be valid UTF-8")
}

/// The rendered markdown block of a single option: the lines from its
/// `- `--flag`:` list item up to (excluding) the next option list item.
fn option_block(markdown: &str, header: &str) -> String {
    let mut lines = markdown
        .lines()
        .skip_while(|line| !line.starts_with(header));
    let first = lines
        .next()
        .unwrap_or_else(|| panic!("no markdown block found for {header}"));
    let mut block = vec![first];
    for line in lines {
        if line.starts_with("- `") {
            break;
        }
        block.push(line);
    }
    block.join("\n")
}

/// The paragraph after an option's summary is a sibling of that summary, so it
/// stays at two spaces of indentation instead of being pushed one level deeper.
#[test]
fn markdown_manpage_top_level_option_help_is_two_spaces_deep_f047ed79() {
    let markdown = generated_markdown();

    assert_eq!(
        option_block(&markdown, "- `-j`, `--json`:"),
        [
            "- `-j`, `--json`: (default) Serialize data items from the command line as a JSON object.",
            "  ",
            "  Overrides both --form and --multipart.",
            // The blank line that separates this option from the next one.
            "",
        ]
        .join("\n"),
        "the blank separator and the paragraph after an option's summary line must be \
         indented by exactly two spaces, not four"
    );
}

/// Structurally nested content keeps its deeper indentation, so the check above
/// cannot be satisfied by flattening everything to two spaces.
#[test]
fn markdown_manpage_nested_option_help_keeps_four_space_indent_f047ed79() {
    let markdown = generated_markdown();

    assert_eq!(
        option_block(&markdown, "- `-p`, `--print=FORMAT`:"),
        [
            "- `-p`, `--print=FORMAT`: String specifying what the output should contain",
            "  ",
            "  - `H`: request headers",
            "  - `B`: request body",
            "  - `h`: response headers",
            "  - `b`: response body",
            "  - `m`: response metadata",
            "    ",
            "  Example: --print=Hb.",
            // The blank line that separates this option from the next one.
            "",
        ]
        .join("\n"),
        "nested list items belong at two spaces below their option, the block that contains \
         them continues at four spaces, and the trailing paragraph returns to two"
    );
}

/// The whole OPTIONS section: four spaces of indentation are reserved for
/// content that is structurally nested inside an indented block. A text line
/// indented that far is a paragraph whose indentation was over-applied.
#[test]
fn markdown_manpage_options_indent_only_nested_content_f047ed79() {
    let markdown = generated_markdown();
    let options = markdown
        .split_once("\n## OPTIONS\n")
        .expect("the markdown man page must have an OPTIONS section")
        .1;
    let options = options
        .split_once("\n## EXIT STATUS\n")
        .expect("the OPTIONS section must be followed by the EXIT STATUS section")
        .0;

    let mut wrongly_indented = Vec::new();
    let mut nested_continuations = 0;
    for line in options.lines() {
        let Some(rest) = line.strip_prefix("    ") else {
            continue;
        };
        if rest.trim().is_empty() {
            nested_continuations += 1;
        } else {
            wrongly_indented.push(line.to_string());
        }
    }

    assert!(
        wrongly_indented.is_empty(),
        "option help text must be indented by two spaces, but four-space indentation \
         (reserved for structurally nested content) was applied to: {wrongly_indented:#?}"
    );
    assert!(
        nested_continuations > 0,
        "expected some option help to contain structurally nested content, whose blank \
         separator lines are indented by four spaces"
    );
}
