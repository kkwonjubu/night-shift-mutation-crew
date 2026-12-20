//! Regression tests for the Markdown manual pages printed by
//! `xh --generate man-markdown` (`generate_markdown` in `src/generation.rs`).
//!
//! The generator normalizes every option's help text so that it ends with a
//! single period. These tests pin down that user-visible contract in both
//! directions: help text that already ends with a period must not gain a second
//! one, and help text that does not end with a period must get exactly one.

use std::process::Command;

/// Runs `xh --generate man-markdown` and returns its stdout.
fn markdown_output() -> String {
    let output = Command::new(assert_cmd::cargo::cargo_bin!("xh"))
        .args(["--generate", "man-markdown"])
        .output()
        .expect("failed to execute `xh --generate man-markdown`");
    assert!(
        output.status.success(),
        "`xh --generate man-markdown` failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("the generated markdown is not valid UTF-8")
}

/// The generated markdown, without trailing whitespace on each line.
fn markdown_lines() -> Vec<String> {
    markdown_output()
        .lines()
        .map(|line| line.trim_end().to_string())
        .collect()
}

#[test]
fn markdown_help_text_gains_exactly_one_period_d6aa635d() {
    let lines = markdown_lines();

    // `--help`'s help text has no final period in the CLI definition, so the
    // generator must add exactly one.
    assert!(
        lines.iter().any(|line| line == "- `--help`: Print help."),
        "expected the --help bullet to end with a single period, got: {:?}",
        lines
            .iter()
            .filter(|line| line.contains("`--help`"))
            .collect::<Vec<_>>()
    );

    // Same for `--http-version`, whose long help is a single sentence without
    // a final period.
    assert!(
        lines
            .iter()
            .any(|line| line == "- `--http-version=VERSION`: HTTP version to use."),
        "expected the --http-version bullet to end with a single period, got: {:?}",
        lines
            .iter()
            .filter(|line| line.contains("`--http-version"))
            .collect::<Vec<_>>()
    );
}

#[test]
fn markdown_help_text_with_period_is_not_doubled_d6aa635d() {
    let lines = markdown_lines();

    // `--curl`'s long help already ends with a period; the generator must
    // leave it alone instead of appending a second one.
    assert!(
        lines.iter().any(|line| line
            == "  For translating the other way, try https://curl2httpie.online/."),
        "expected the --curl help to keep its single trailing period, got: {:?}",
        lines
            .iter()
            .filter(|line| line.contains("curl2httpie"))
            .collect::<Vec<_>>()
    );

    // No help line in the manual page may end up with a doubled period.
    let doubled: Vec<_> = lines.iter().filter(|line| line.ends_with("..")).collect();
    assert!(
        doubled.is_empty(),
        "some help text gained a second trailing period: {doubled:?}"
    );
}
