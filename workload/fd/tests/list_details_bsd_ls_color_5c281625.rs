//! `fd --list-details` must only ask BSD `ls` for colorized output (`-G`) when
//! fd itself is producing colored output.
//!
//! On macOS/BSD, `determine_ls_command` picks between the plain BSD `ls`
//! invocation and the one that additionally carries `-G`, the "colorize the
//! listing" flag. `-G` belongs to the command only when colored output is
//! enabled; if it leaks into the plain case, users who asked for no colors get
//! an ANSI-colored, enhanced listing anyway.
//!
//! A fake `ls` placed alone in `PATH` records the arguments fd hands it and
//! echoes them back (wrapped in an ANSI escape when `-G` was passed, like BSD
//! `ls` would). Keeping `gls` out of `PATH` also makes fd take the BSD-`ls`
//! branch deterministically, even on hosts that happen to have GNU coreutils
//! installed.

#![cfg(any(target_os = "macos", target_os = "dragonfly", target_os = "freebsd"))]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;

use tempfile::TempDir;

const FD_EXE: &str = env!("CARGO_BIN_EXE_fd");

/// Script installed as `ls`. It appends one line per invocation with its full
/// argument list, then prints that list, colorized only if `-G` was requested.
const FAKE_LS: &str = r#"#!/bin/sh
printf '%s\n' "$*" >> "$FAKE_LS_ARGV"
colorize=0
for arg in "$@"; do
    if [ "$arg" = "-G" ]; then
        colorize=1
    fi
done
if [ "$colorize" = "1" ]; then
    printf '\033[1;36m%s\033[0m\n' "$*"
else
    printf '%s\n' "$*"
fi
"#;

/// A throwaway working directory plus a `PATH` that contains nothing but the
/// fake `ls`.
struct Harness {
    root: TempDir,
    work: PathBuf,
    bin: PathBuf,
    argv: PathBuf,
}

impl Harness {
    fn new() -> Harness {
        let root = TempDir::new().expect("create temporary directory");
        let work = root.path().join("work");
        let bin = root.path().join("bin");
        fs::create_dir(&work).expect("create working directory");
        fs::create_dir(&bin).expect("create fake bin directory");

        let fake_ls = bin.join("ls");
        fs::write(&fake_ls, FAKE_LS).expect("write fake ls");
        fs::set_permissions(&fake_ls, fs::Permissions::from_mode(0o755)).expect("chmod fake ls");

        fs::write(work.join("a.foo"), b"hello\n").expect("create file to list");

        Harness {
            argv: root.path().join("argv.log"),
            root,
            work,
            bin,
        }
    }

    /// Run fd with `--list-details` in the fake environment and return
    /// `(stdout, recorded argv lines)`.
    fn run_list_details(&self, color: &str) -> (String, String) {
        let _ = fs::remove_file(&self.argv);

        let output = Command::new(FD_EXE)
            .current_dir(&self.work)
            // Only the fake `ls` is reachable: no real `ls`, and no `gls`.
            .env("PATH", self.bin.as_os_str())
            .env("FAKE_LS_ARGV", self.argv.as_os_str())
            .env("LS_COLORS", "")
            .env_remove("NO_COLOR")
            .args(["--no-global-ignore-file", "--list-details", color, "a.foo"])
            .output()
            .expect("run fd");

        assert!(
            output.status.success(),
            "`fd --list-details {color}` failed\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );

        let argv = fs::read_to_string(&self.argv).unwrap_or_else(|e| {
            panic!(
                "fake `ls` was never invoked (`{e}`); fd used a different command.\n\
                 fd stdout:\n{}",
                String::from_utf8_lossy(&output.stdout)
            )
        });

        let _root = &self.root;
        (String::from_utf8_lossy(&output.stdout).into_owned(), argv)
    }
}

fn recorded_invocations(argv_log: &str) -> Vec<String> {
    let calls: Vec<String> = argv_log
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect();
    assert!(
        !calls.is_empty(),
        "fake `ls` recorded no invocation, so fd never listed anything"
    );
    calls
}

/// With colors disabled, fd must run BSD `ls` in its plain form: no `-G`, and
/// therefore no ANSI-colored output.
#[test]
fn plain_ls_when_colors_disabled_5c281625() {
    let harness = Harness::new();
    let (stdout, argv) = harness.run_list_details("--color=never");

    assert!(
        !stdout.contains('\u{1b}'),
        "plain listing must not contain ANSI escape sequences, got:\n{stdout:?}"
    );

    for call in recorded_invocations(&argv) {
        let words: Vec<&str> = call.split_whitespace().collect();
        assert!(
            !words.contains(&"-G"),
            "fd asked `ls` for colorized output while colors were disabled: {call:?}"
        );
        for required in ["-l", "-h", "-d"] {
            assert!(
                words.contains(&required),
                "long listing argument {required:?} missing from `ls` invocation {call:?}"
            );
        }
    }
}

/// Control: with colors enabled, fd must pass `-G` to BSD `ls`, so the test
/// above is really observing the color decision and not a command fd never
/// varies.
#[test]
fn colored_ls_when_colors_enabled_5c281625() {
    let harness = Harness::new();
    let (stdout, argv) = harness.run_list_details("--color=always");

    for call in recorded_invocations(&argv) {
        let words: Vec<&str> = call.split_whitespace().collect();
        assert!(
            words.contains(&"-G"),
            "fd did not ask `ls` for colorized output while colors were enabled: {call:?}"
        );
    }

    assert!(
        stdout.contains('\u{1b}'),
        "colorized listing should carry ANSI escape sequences, got:\n{stdout:?}"
    );
}
