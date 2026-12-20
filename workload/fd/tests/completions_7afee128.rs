//! Integration tests for the hidden `--gen-completions [<shell>]` flag.
//!
//! Asking fd for completions must print a shell completion script on stdout and
//! exit successfully, both when the shell is given explicitly and when it has to
//! be derived from the `SHELL` environment variable.

#![cfg(feature = "completions")]

use std::process::{Command, Output};

const FD_EXE: &str = env!("CARGO_BIN_EXE_fd");

/// Shell values understood by `--gen-completions`, together with a marker that
/// only appears in that shell's completion script.
const SHELL_MARKERS: &[(&str, &str)] = &[
    ("bash", "complete -F _fd"),
    ("zsh", "#compdef fd"),
    ("fish", "complete -c fd"),
    ("powershell", "Register-ArgumentCompleter"),
    ("elvish", "edit:completion:arg-completer"),
];

fn run_fd(args: &[&str]) -> Output {
    Command::new(FD_EXE)
        .args(args)
        .output()
        .expect("failed to run fd")
}

/// Every supported shell must yield a non-empty, shell-specific script and a
/// successful exit code.
#[test]
fn gen_completions_prints_script_for_explicit_shell_7afee128() {
    for (shell, marker) in SHELL_MARKERS {
        let output = run_fd(&["--gen-completions", shell]);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);

        assert!(
            output.status.success(),
            "`fd --gen-completions {shell}` failed\nstderr:\n{stderr}"
        );
        assert!(
            !stdout.trim().is_empty(),
            "`fd --gen-completions {shell}` printed no completion script"
        );
        assert!(
            stdout.contains(marker),
            "`fd --gen-completions {shell}` did not print a {shell} completion script\nstdout:\n{stdout}"
        );
    }
}

/// Without an explicit shell, the shell is taken from `$SHELL` and its script
/// is printed.
#[test]
fn gen_completions_uses_shell_env_var_when_value_omitted_7afee128() {
    let dir = tempfile::tempdir().expect("temp dir");

    let output = Command::new(FD_EXE)
        .current_dir(dir.path())
        .env("SHELL", "/bin/bash")
        .arg("--gen-completions")
        .output()
        .expect("failed to run fd");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        output.status.success(),
        "`fd --gen-completions` with SHELL=/bin/bash failed\nstderr:\n{stderr}"
    );
    assert!(
        stdout.contains("complete -F _fd"),
        "`fd --gen-completions` with SHELL=/bin/bash did not print a bash completion script\nstdout:\n{stdout}"
    );
}

/// If no shell is requested and `$SHELL` does not name a known shell, fd must
/// report the problem instead of silently searching or printing a script.
#[test]
fn gen_completions_without_known_shell_reports_error_7afee128() {
    let dir = tempfile::tempdir().expect("temp dir");
    std::fs::write(dir.path().join("a.foo"), b"").expect("write file");

    let output = Command::new(FD_EXE)
        .current_dir(dir.path())
        .env_remove("SHELL")
        .arg("--gen-completions")
        .output()
        .expect("failed to run fd");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        !output.status.success(),
        "`fd --gen-completions` without $SHELL should fail\nstdout:\n{stdout}"
    );
    assert!(
        stderr.contains("Unable to get shell from environment"),
        "`fd --gen-completions` without $SHELL reported an unexpected error\nstderr:\n{stderr}"
    );
    assert!(
        !stdout.contains("complete -F _fd"),
        "`fd --gen-completions` without $SHELL still printed a completion script"
    );
}

/// Negative control: an ordinary search prints its results and no completion
/// script at all.
#[test]
fn normal_search_prints_no_completion_script_7afee128() {
    let dir = tempfile::tempdir().expect("temp dir");
    std::fs::write(dir.path().join("a.foo"), b"").expect("write file");

    let output = Command::new(FD_EXE)
        .current_dir(dir.path())
        .arg("a.foo")
        .output()
        .expect("failed to run fd");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        output.status.success(),
        "`fd a.foo` failed\nstderr:\n{stderr}"
    );
    assert_eq!(stdout.trim(), "a.foo");
    for (shell, marker) in SHELL_MARKERS {
        assert!(
            !stdout.contains(marker),
            "`fd a.foo` unexpectedly printed a {shell} completion script"
        );
    }
}

/// A shell name that `clap_complete` does not know must be reported as an error.
/// Validating the requested shell is part of "the user asked for completions",
/// so the request must not be discarded as if nothing had been asked for.
#[test]
fn gen_completions_rejects_unknown_shell_7afee128() {
    let output = run_fd(&["--gen-completions", "definitely-not-a-shell"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        !output.status.success(),
        "`fd --gen-completions definitely-not-a-shell` should fail\nstdout:\n{stdout}"
    );
    assert!(
        stderr.contains("definitely-not-a-shell"),
        "the rejected shell name was not reported\nstderr:\n{stderr}"
    );
    assert!(
        !stdout.contains("complete -F _fd"),
        "an unknown shell still printed a bash completion script\nstdout:\n{stdout}"
    );
}
