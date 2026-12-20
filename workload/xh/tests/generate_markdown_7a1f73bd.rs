//! Tests for the man-page markdown generator (`xh --generate man-markdown`),
//! which exercises `generate_markdown` in `src/generation.rs`.
//!
//! The `[possible values: ...]` block must be emitted only for options that
//! really have possible values, do not hide them, and are not `--pretty`.

use std::process::Command;

/// Run `xh --generate man-markdown` and return its stdout.
fn generate_markdown() -> String {
    let mut cmd = Command::new(assert_cmd::cargo::cargo_bin!("xh"));
    cmd.args(["--generate", "man-markdown"]);
    cmd.env("HOME", "");
    cmd.env("NETRC", "");
    cmd.env("XH_CONFIG_DIR", "");
    cmd.env("XH_TEST_MODE", "1");
    let output = cmd
        .output()
        .expect("failed to run `xh --generate man-markdown`");
    assert!(
        output.status.success(),
        "`xh --generate man-markdown` failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("generated markdown is not valid UTF-8")
}

/// Split the generated markdown into option/positional entries.
///
/// Each top-level `- ...` line starts a new entry; the indented lines that
/// follow belong to it.
fn entries(markdown: &str) -> Vec<String> {
    let mut entries: Vec<String> = Vec::new();
    let mut current: Option<String> = None;
    for line in markdown.lines() {
        if line.starts_with("- `") {
            if let Some(entry) = current.take() {
                entries.push(entry);
            }
            current = Some(line.to_owned());
        } else if let Some(entry) = current.as_mut() {
            entry.push('\n');
            entry.push_str(line);
        }
    }
    if let Some(entry) = current {
        entries.push(entry);
    }
    entries
}

/// Return the full markdown entry for the option `--<name>`.
///
/// Only the entry's own header line is consulted, so mentions of an option in
/// another entry's prose do not count.
fn entry_for(markdown: &str, name: &str) -> String {
    let bare = format!("`--{name}`");
    let with_value = format!("`--{name}=");
    entries(markdown)
        .into_iter()
        .find(|entry| {
            let header = entry.lines().next().unwrap_or("");
            header.contains(&bare) || header.contains(&with_value)
        })
        .unwrap_or_else(|| panic!("no markdown entry for `--{name}` in:\n{markdown}"))
}

#[test]
fn options_without_possible_values_do_not_list_them_7a1f73bd() {
    let markdown = generate_markdown();

    // None of these options take a fixed set of values, so the generated
    // documentation must not claim they do.
    for name in ["headers", "verbose", "offline", "body", "download"] {
        let entry = entry_for(&markdown, name);
        assert!(
            !entry.contains("[possible values:"),
            "`--{name}` has no possible values but the docs list some:\n{entry}"
        );
    }

    // A stale "possible values" block would show up as an empty list.
    assert!(
        !markdown.contains("[possible values: ]"),
        "generated docs contain an empty possible-values list"
    );
}

#[test]
fn pretty_option_does_not_list_possible_values_7a1f73bd() {
    let markdown = generate_markdown();
    let entry = entry_for(&markdown, "pretty");

    // `--pretty` enumerates its values in the prose help on purpose, so clap's
    // generated list must be suppressed for it.
    assert!(
        entry.contains("Controls output processing"),
        "unexpected `--pretty` entry:\n{entry}"
    );
    assert!(
        !entry.contains("[possible values:"),
        "`--pretty` must not repeat its values in a possible-values list:\n{entry}"
    );
}

#[test]
fn hidden_possible_values_option_does_not_list_them_7a1f73bd() {
    let markdown = generate_markdown();
    let entry = entry_for(&markdown, "generate");

    // `--generate` sets `hide_possible_values` and spells its values out in the
    // prose help instead.
    assert!(
        entry.contains("Generate shell completions or man pages"),
        "unexpected `--generate` entry:\n{entry}"
    );
    assert!(
        !entry.contains("[possible values:"),
        "`--generate` hides its possible values but the docs list them:\n{entry}"
    );
}

#[test]
fn options_with_possible_values_still_list_them_7a1f73bd() {
    let markdown = generate_markdown();

    let style = entry_for(&markdown, "style");
    assert!(
        style.contains("[possible values: `auto`, `solarized`, `monokai`, `fruity`]"),
        "`--style` is missing its possible values:\n{style}"
    );

    let auth_type = entry_for(&markdown, "auth-type");
    assert!(
        auth_type.contains("[possible values: `basic`, `bearer`, `digest`]"),
        "`--auth-type` is missing its possible values:\n{auth_type}"
    );

    let http_version = entry_for(&markdown, "http-version");
    assert!(
        http_version.contains("[possible values: `1.0`") && http_version.contains("`2`"),
        "`--http-version` is missing its possible values:\n{http_version}"
    );
}
