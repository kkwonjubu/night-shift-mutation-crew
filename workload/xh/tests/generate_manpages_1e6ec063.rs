//! Tests for `xh --generate man`.
//!
//! The manpage writer terminates every option description with exactly one
//! period: it appends one when the help string does not already end with a
//! period, and it leaves an existing period alone. Both halves of that rule are
//! visible in the generated manpage, so they are checked against the real
//! binary instead of the internal string handling.

use assert_cmd::cmd::Command;
use indoc::indoc;

/// Cargo-cross for ARM runs tests using qemu.
///
/// It sets an environment variable like this:
/// CARGO_TARGET_ARM_UNKNOWN_LINUX_GNUEABIHF_RUNNER=qemu-arm
fn find_runner() -> Option<String> {
    for (key, value) in std::env::vars() {
        if key.starts_with("CARGO_TARGET_") && key.ends_with("_RUNNER") && !value.is_empty() {
            return Some(value);
        }
    }
    None
}

fn base_command() -> Command {
    let mut cmd;
    let path = assert_cmd::cargo::cargo_bin!("xh");
    if let Some(runner) = find_runner() {
        let mut runner = runner.split_whitespace();
        cmd = Command::new(runner.next().unwrap());
        for arg in runner {
            cmd.arg(arg);
        }
        cmd.arg(path);
    } else {
        cmd = Command::new(path);
    }
    cmd.env("HOME", "");
    cmd.env("NETRC", "");
    cmd.env("XH_CONFIG_DIR", "");
    #[cfg(target_os = "windows")]
    cmd.env("XH_TEST_MODE_WIN_HOME_DIR", "");
    cmd.env("RUST_BACKTRACE", "0");
    cmd
}

/// Run `xh --generate man` and return the manpage it prints on stdout.
fn generate_manpage() -> String {
    let output = base_command()
        .arg("--generate")
        .arg("man")
        .output()
        .expect("failed to run `xh --generate man`");

    assert!(
        output.status.success(),
        "`xh --generate man` exited unsuccessfully: {:?}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr),
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "",
        "`xh --generate man` should not write to stderr",
    );

    let manpage = String::from_utf8(output.stdout).expect("manpage is not valid UTF-8");
    assert!(
        manpage.starts_with(".TH XH 1 "),
        "stdout does not look like a roff manpage:\n{}",
        &manpage[..manpage.len().min(200)],
    );
    manpage
}

/// The description of an option whose help text lacks a final period must still
/// end with exactly one period in the manpage.
#[test]
fn manpage_adds_missing_period_to_option_help_1e6ec063() {
    let manpage = generate_manpage();

    // `--style`'s help is "Output coloring style" (no trailing period).
    let expected = indoc! {r#"
        \fB\-s\fR, \fB\-\-style\fR=\fITHEME\fR
        Output coloring style.
    "#};
    assert!(
        manpage.contains(expected),
        "the --style description is not terminated with a period:\n{}",
        manpage
            .split("\n.TP")
            .find(|block| block.contains("\n\\fB\\-\\-style\\fR="))
            .unwrap_or("<--style section not found>"),
    );
}

/// The descriptions of options whose help text already ends with a period must
/// not get a second one.
#[test]
fn manpage_does_not_double_existing_period_1e6ec063() {
    let manpage = generate_manpage();

    // `--multipart`'s help is "Like --form, but force a multipart/form-data
    // request even without files." (already ends with a period).
    let expected = indoc! {r#"
        \fB\-\-multipart\fR
        Like \-\-form, but force a multipart/form\-data request even without files.
    "#};
    assert!(
        manpage.contains(expected),
        "the --multipart description was not kept at exactly one period:\n{}",
        manpage
            .split("\n.TP")
            .find(|block| block.contains("\n\\fB\\-\\-multipart\\fR\n"))
            .unwrap_or("<--multipart section not found>"),
    );

    // A multi-line help text that ends with a period is treated the same way.
    let pretty_help = indoc! {r#"
        Defaults to "format" if the NO_COLOR env is set and to "none" if stdout is not tty.
    "#};
    assert!(
        manpage.contains(pretty_help),
        "the --pretty description was not kept at exactly one period",
    );
    assert!(
        !manpage.contains("not tty.."),
        "the --pretty description ends with a duplicated period",
    );
    assert!(
        !manpage.contains("files.."),
        "the --multipart description ends with a duplicated period",
    );
}
