//! Coverage for the generated markdown manual (`xh --generate man-markdown`).
//!
//! The manual's `OPTIONS` section is built from the command line *options*
//! only: every entry there is rendered as ``- `--flag`: description``. The
//! positional arguments (`[METHOD]`, `URL`, `REQUEST_ITEM`) are documented
//! separately by the template's `POSITIONAL ARGUMENTS` section and must never
//! be rendered as option entries.

use std::process::Command;

fn run_generate_man_markdown() -> String {
    let mut cmd = Command::new(assert_cmd::cargo::cargo_bin!("xh"));
    // Keep the environment from leaking into the generated manual.
    cmd.env("HOME", "");
    cmd.env("NETRC", "");
    cmd.env("XH_CONFIG_DIR", "");
    cmd.env("RUST_BACKTRACE", "0");
    cmd.args(["--generate", "man-markdown"]);

    let output = cmd
        .output()
        .expect("failed to run xh --generate man-markdown");
    assert!(
        output.status.success(),
        "xh --generate man-markdown failed with {}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr),
    );
    String::from_utf8(output.stdout).expect("generated manual is not valid UTF-8")
}

/// The body of the `## <name>` section, up to the next level-2 heading.
fn section<'a>(doc: &'a str, name: &str) -> &'a str {
    let heading = format!("## {name}\n");
    let start = doc[..]
        .find(&heading)
        .unwrap_or_else(|| panic!("generated manual has no `{name}` section:\n{doc}"));
    let rest = &doc[start + heading.len()..];
    let end = rest.find("\n## ").unwrap_or(rest.len());
    &rest[..end]
}

#[test]
fn man_markdown_options_section_documents_only_options_4216dc72() {
    let doc = run_generate_man_markdown();

    let positional = section(&doc, "POSITIONAL ARGUMENTS");
    let options = section(&doc, "OPTIONS");

    // The positional arguments stay where the template puts them.
    for expected in ["- `[METHOD]`:", "- `URL`:", "- `[REQUEST_ITEM ...]`:"] {
        assert!(
            positional.contains(expected),
            "POSITIONAL ARGUMENTS lost {expected:?}:\n{positional}"
        );
    }

    let entries: Vec<&str> = options
        .lines()
        .filter(|line| line.starts_with("- "))
        .collect();

    // Every entry of the options list is a flag entry such as
    // "- `-j`, `--json`: ..." or "- `--raw=RAW`: ...".
    for entry in &entries {
        assert!(
            entry.starts_with("- `"),
            "OPTIONS entry is not an option header: {entry:?}\nOPTIONS section:\n{options}"
        );
    }
    assert!(
        entries.len() >= 40,
        "expected the manual to document many options, got {}\nOPTIONS section:\n{options}",
        entries.len()
    );

    // Options that must be documented, byte for byte.
    for expected in [
        "- `-j`, `--json`: (default) Serialize data items from the command line as a JSON object.",
        "- `-f`, `--form`: Serialize data items from the command line as form fields.",
        "- `--raw=RAW`: Pass raw request data without extra processing.",
        "- `-h`, `--headers`: Print only the response headers. Shortcut for --print=h.",
        "- `-v`, `--verbose`: Print the whole request as well as the response.",
    ] {
        assert!(
            entries.contains(&expected),
            "OPTIONS is missing the entry {expected:?}\nOPTIONS section:\n{options}"
        );
    }

    // None of the positional arguments may be rendered as an option.
    for forbidden in ["[METHOD]", "REQUEST_ITEM", "The request URL"] {
        assert!(
            !options.contains(forbidden),
            "positional arguments leaked into OPTIONS: found {forbidden:?}\nOPTIONS section:\n{options}"
        );
    }
}
