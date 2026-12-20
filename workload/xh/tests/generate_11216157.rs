//! Black-box tests for `xh --generate KIND`.
//!
//! `--generate` renders a machine-readable artifact (shell completion script or
//! man page) to stdout and exits successfully. These tests only inspect that
//! stdout, i.e. exactly what a user piping `xh --generate ...` into a file gets.

use std::process::Output;

use assert_cmd::Command;

/// Run `xh --generate <kind>` in the same hermetic environment the rest of the
/// CLI test-suite uses, with a pinned `SOURCE_DATE_EPOCH` so the man page date
/// (and therefore the whole output) is reproducible.
fn generate_output(kind: &str) -> Output {
    let mut cmd = Command::new(assert_cmd::cargo::cargo_bin!("xh"));
    cmd.env("HOME", "")
        .env("NETRC", "")
        .env("XH_CONFIG_DIR", "")
        .env("RUST_BACKTRACE", "0")
        .env("SOURCE_DATE_EPOCH", "0")
        .args(["--generate", kind]);
    cmd.output().expect("failed to run xh --generate")
}

/// Like [`generate_output`] but asserts the run succeeded cleanly and returns
/// stdout as a `String`.
fn generate_stdout(kind: &str) -> String {
    let output = generate_output(kind);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "--generate {kind} failed with {}: {stderr}",
        output.status
    );
    assert!(
        output.stderr.is_empty(),
        "--generate {kind} unexpectedly wrote to stderr: {stderr}"
    );
    String::from_utf8(output.stdout).expect("generated output was not valid UTF-8")
}

#[test]
fn bash_completions_are_generated_11216157() {
    let out = generate_stdout("complete-bash");

    assert!(!out.trim().is_empty(), "bash completion output was empty");
    assert!(
        out.starts_with("_xh() {"),
        "expected a bash completion function, got: {:?}",
        out.chars().take(60).collect::<String>()
    );
    // The completion is actually registered for the binary...
    assert!(
        out.contains("complete -F _xh -o bashdefault -o default xh"),
        "bash completion script never registers itself for xh"
    );
    // ...and it knows about real xh options, so it is a rendered completion
    // script and not a placeholder.
    assert!(
        out.contains("--offline"),
        "bash completion script is missing xh options"
    );
    assert!(
        out.contains("--generate"),
        "bash completion script is missing the --generate option"
    );
    assert!(
        out.lines().count() > 50,
        "bash completion script is suspiciously short: {} lines",
        out.lines().count()
    );
}

#[test]
fn fish_completions_include_at_data_preamble_11216157() {
    let out = generate_stdout("complete-fish");

    // The fish script is the only one with an "@ completion" preamble.
    assert_eq!(
        out.lines().next(),
        Some("# Complete paths after @ in options:"),
        "fish completion output did not start with the @-completion preamble"
    );
    assert!(
        out.contains("function __xh_complete_data"),
        "fish completion preamble is missing its helper function"
    );
    assert!(
        out.contains(r"string match -qr '^(?<prefix>.*@)(?<path>.*)'"),
        "fish completion preamble is missing the @ matching rule"
    );
    // clap's generated part must follow the preamble.
    assert!(
        out.contains("complete -c xh -l offline"),
        "fish completion script is missing xh options"
    );
}

#[test]
fn man_page_is_generated_11216157() {
    let out = generate_stdout("man");

    assert!(!out.trim().is_empty(), "man page output was empty");
    // Reproducible date comes from $SOURCE_DATE_EPOCH = 0.
    assert!(
        out.starts_with(".TH XH 1 1970-01-01 "),
        "unexpected man page header: {:?}",
        out.lines().next().unwrap_or_default()
    );
    assert!(
        out.contains(env!("CARGO_PKG_VERSION")),
        "man page is missing the xh version"
    );
    assert!(out.contains(".SH NAME"), "man page is missing .SH NAME");
    assert!(
        out.contains(r"xh \- Friendly and fast tool for sending HTTP requests"),
        "man page is missing the one-line description"
    );
    assert!(
        out.contains(".SH SYNOPSIS"),
        "man page is missing .SH SYNOPSIS"
    );
    assert!(
        out.contains(r"\-\-generate"),
        "man page is missing the --generate option"
    );
}

#[test]
fn markdown_man_page_is_generated_11216157() {
    let out = generate_stdout("man-markdown");

    assert!(!out.trim().is_empty(), "markdown man page output was empty");
    assert!(
        out.starts_with("## NAME"),
        "unexpected markdown header: {:?}",
        out.lines().next().unwrap_or_default()
    );
    assert!(
        out.contains("`xh` - Friendly and fast tool for sending HTTP requests"),
        "markdown man page is missing the one-line description"
    );
    assert!(
        out.contains("## SYNOPSIS"),
        "markdown man page is missing the SYNOPSIS section"
    );
    assert!(
        out.contains("`--generate=KIND`"),
        "markdown man page is missing the --generate option"
    );
}

#[test]
fn generated_output_is_deterministic_and_kind_specific_11216157() {
    let bash_first = generate_stdout("complete-bash");
    let bash_second = generate_stdout("complete-bash");
    assert_eq!(
        bash_first, bash_second,
        "two runs of --generate complete-bash disagreed"
    );
    assert!(
        bash_first.ends_with('\n'),
        "bash completion output did not end with a newline"
    );

    let man_first = generate_stdout("man");
    let man_second = generate_stdout("man");
    assert_eq!(
        man_first, man_second,
        "two runs of --generate man disagreed"
    );

    // Each kind renders its own artifact, so the requested kind is honoured.
    let zsh = generate_stdout("complete-zsh");
    assert!(!zsh.trim().is_empty(), "zsh completion output was empty");
    assert!(
        zsh.starts_with("#compdef xh"),
        "unexpected zsh completion header: {:?}",
        zsh.lines().next().unwrap_or_default()
    );
    assert_ne!(
        bash_first, zsh,
        "--generate produced identical output for bash and zsh"
    );
}
