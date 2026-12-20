//! Tests for the manual page emitted by `xh --generate man`.
//!
//! The generated roff page is the artifact users install as `xh(1)`. Its
//! `OPTIONS` section must document the command line flags; the positional
//! arguments belong to the separate "POSITIONAL ARGUMENTS" section of the
//! template.

use std::process::Command;

fn generate_manpage() -> String {
    let output = Command::new(assert_cmd::cargo::cargo_bin!("xh"))
        .args(["--generate", "man"])
        // Keep the page independent of the user's environment, and its
        // embedded date independent of the current time.
        .env("HOME", "")
        .env("NETRC", "")
        .env("XH_CONFIG_DIR", "")
        .env("SOURCE_DATE_EPOCH", "0")
        .output()
        .expect("failed to run xh");

    assert!(
        output.status.success(),
        "`xh --generate man` failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("the manpage is not valid UTF-8")
}

/// The portion of the manpage that documents the command line options,
/// i.e. everything after the `.SH OPTIONS` header up to the next section.
fn options_section(manpage: &str) -> &str {
    let header = ".SH OPTIONS";
    let start = manpage
        .find(header)
        .expect("the manpage has no OPTIONS section")
        + header.len();
    let rest = &manpage[start..];
    let end = rest.find("\n.SH ").unwrap_or(rest.len());
    &rest[..end]
}

/// The header line of every option entry in the OPTIONS section, e.g.
/// `\fB\-j\fR, \fB\-\-json\fR`.
fn option_entries(section: &str) -> Vec<&str> {
    section
        .lines()
        .filter(|line| line.starts_with("\\fB\\-"))
        .collect()
}

#[test]
fn manpage_options_section_documents_flags_23786b31() {
    let manpage = generate_manpage();

    assert!(
        manpage.starts_with(".TH XH 1"),
        "the manpage does not start with a TH header"
    );
    for section in [".SH NAME", ".SH SYNOPSIS", ".SH OPTIONS", ".SH EXIT STATUS"] {
        assert!(
            manpage.contains(section),
            "the manpage is missing the {section} section"
        );
    }

    let options = options_section(&manpage);
    let entries = option_entries(options);
    assert!(
        !entries.is_empty(),
        "the OPTIONS section documents no command line options:\n{options}"
    );

    // The flags are documented as their own entries, with the long form in
    // bold, e.g. `\fB\-\-download\fR`.
    for long_flag in ["json", "print", "auth", "download", "verbose"] {
        let expected = format!("\\fB\\-\\-{long_flag}\\fR");
        assert!(
            entries.iter().any(|entry| entry.contains(&expected)),
            "the OPTIONS section has no entry for --{long_flag}:\n{options}"
        );
    }

    // Short flags are listed next to their long form, e.g. `-j, --json`.
    assert!(
        entries
            .iter()
            .any(|entry| entry.starts_with("\\fB\\-j\\fR")),
        "the OPTIONS section has no entry for -j"
    );
}

#[test]
fn manpage_options_section_excludes_positional_arguments_23786b31() {
    let manpage = generate_manpage();
    let options = options_section(&manpage);

    // The positional arguments are documented in the POSITIONAL ARGUMENTS
    // section of the template, not in the middle of the options.
    assert!(
        !options.contains("[METHOD] URL"),
        "the OPTIONS section documents the positional [METHOD] URL argument:\n{options}"
    );
    assert!(
        !options.contains("\\fIREQUEST_ITEM\\fR"),
        "the OPTIONS section documents the positional REQUEST_ITEM argument:\n{options}"
    );
    assert!(
        !options.contains("Optional key\\-value pairs to be included in the request."),
        "the OPTIONS section contains the REQUEST_ITEM help text"
    );

    // Every entry in the section is a flag.
    assert!(
        option_entries(options)
            .iter()
            .all(|entry| entry.starts_with("\\fB\\-")),
        "the OPTIONS section contains non-flag entries"
    );
}
