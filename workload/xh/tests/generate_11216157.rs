//! Tests for the `--generate` option.
//!
//! `xh --generate <KIND>` is documented to write shell completions or a man page
//! to stdout, which is then redirected into `completions/` and `doc/`. A
//! generator that silently produces nothing would create an empty file while
//! still exiting successfully, so these tests assert that the generated artifact
//! is actually there and looks like the format it promises.

use std::env;
use std::process::Command;

/// Every value accepted by `--generate`, in documented order.
const GENERATE_KINDS: [&str; 8] = [
    "complete-bash",
    "complete-elvish",
    "complete-fish",
    "complete-nushell",
    "complete-powershell",
    "complete-zsh",
    "man",
    "man-markdown",
];

/// Cargo-cross for ARM runs tests using qemu.
///
/// It sets an environment variable like this:
/// `CARGO_TARGET_ARM_UNKNOWN_LINUX_GNUEABIHF_RUNNER=qemu-arm`
fn find_runner_11216157() -> Option<String> {
    let mut runner = None;
    for (key, value) in env::vars() {
        if key.starts_with("CARGO_TARGET_") && key.ends_with("_RUNNER") && !value.is_empty() {
            runner = Some(value);
        }
    }
    runner
}

fn xh_command_11216157() -> Command {
    let mut cmd = match find_runner_11216157() {
        Some(runner) => {
            let mut runner = runner.split_whitespace();
            let mut cmd = Command::new(runner.next().unwrap());
            for arg in runner {
                cmd.arg(arg);
            }
            cmd.arg(env!("CARGO_BIN_EXE_xh"));
            cmd
        }
        None => Command::new(env!("CARGO_BIN_EXE_xh")),
    };
    // Keep the output independent of the user's configuration and credentials.
    cmd.env("HOME", "");
    cmd.env("NETRC", "");
    cmd.env_remove("XH_CONFIG_DIR");
    cmd.env_remove("XH_HTTPIE_COMPAT_MODE");
    cmd
}

/// Run `xh --generate <kind>` and return its stdout as text.
fn generate_11216157(kind: &str) -> String {
    let mut cmd = xh_command_11216157();
    cmd.args(["--generate", kind]);
    if kind == "man" {
        // Pin the date embedded in the man page header so it is reproducible.
        cmd.env("SOURCE_DATE_EPOCH", "0");
    }

    let output = cmd.output().expect("failed to run the xh binary");
    assert!(
        output.status.success(),
        "`xh --generate {kind}` failed with {}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("generated output should be valid UTF-8")
}

#[test]
fn generate_writes_output_for_every_kind_11216157() {
    for kind in GENERATE_KINDS {
        let output = generate_11216157(kind);
        assert!(
            !output.trim().is_empty(),
            "`xh --generate {kind}` wrote nothing to stdout"
        );
        // Placeholders that the document templates get filled in with.
        for placeholder in [
            "{{request_items}}",
            "{{options}}",
            "{{date}}",
            "{{version}}",
        ] {
            assert!(
                !output.contains(placeholder),
                "`xh --generate {kind}` left the {placeholder} placeholder unsubstituted"
            );
        }
    }
}

#[test]
fn generate_complete_bash_writes_bash_completion_script_11216157() {
    let output = generate_11216157("complete-bash");

    // The script defines a completion function for xh and registers it with bash.
    assert!(
        output.starts_with("_xh() {"),
        "unexpected start of the bash completion script: {output:?}"
    );
    assert!(
        output.contains("complete -F _xh"),
        "the bash completion script does not register the _xh function: {output:?}"
    );
    // And it knows about xh's actual options.
    assert!(
        output.contains("--generate"),
        "the bash completion script is missing xh's options: {output:?}"
    );
}

#[test]
fn generate_man_markdown_writes_manpage_11216157() {
    let output = generate_11216157("man-markdown");

    assert!(
        output.starts_with("## NAME"),
        "unexpected start of the markdown manpage: {output:?}"
    );
    assert!(
        output.contains("## SYNOPSIS"),
        "the markdown manpage has no SYNOPSIS section: {output:?}"
    );
    assert!(
        output.contains("## EXIT STATUS"),
        "the markdown manpage has no EXIT STATUS section: {output:?}"
    );
    // The options section is generated from xh's own CLI definition.
    assert!(
        output.contains("- `--generate=KIND`:"),
        "the markdown manpage does not document --generate: {output:?}"
    );
    assert!(
        output.contains("Generate completions for nushell"),
        "the markdown manpage does not list the --generate values: {output:?}"
    );
}

#[test]
fn generate_man_writes_roff_manpage_11216157() {
    let output = generate_11216157("man");

    // .TH XH 1 <date> <version> "User Commands", with the date pinned above.
    assert!(
        output.starts_with(".TH XH 1 1970-01-01 "),
        "unexpected header of the roff manpage: {output:?}"
    );
    assert!(
        output.contains(".SH SYNOPSIS"),
        "the roff manpage has no SYNOPSIS section: {output:?}"
    );
    assert!(
        output.contains(".SH EXIT STATUS"),
        "the roff manpage has no EXIT STATUS section: {output:?}"
    );
    assert!(
        output.contains(env!("CARGO_PKG_VERSION")),
        "the roff manpage does not mention the xh version: {output:?}"
    );
    // The options section is generated from xh's own CLI definition.
    assert!(
        output.contains("Generate completions for nushell"),
        "the roff manpage does not list the --generate values: {output:?}"
    );
}

#[test]
fn generate_output_depends_on_the_requested_kind_11216157() {
    let outputs: Vec<(&str, String)> = GENERATE_KINDS
        .iter()
        .map(|kind| (*kind, generate_11216157(kind)))
        .collect();

    for (index, (kind_a, output_a)) in outputs.iter().enumerate() {
        for (kind_b, output_b) in outputs.iter().skip(index + 1) {
            assert_ne!(
                output_a, output_b,
                "`xh --generate {kind_a}` and `xh --generate {kind_b}` produced the same output"
            );
        }
    }
}
