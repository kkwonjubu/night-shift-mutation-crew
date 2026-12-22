use anyhow::{bail, Context, Result};
use serde::Serialize;
use std::{fs, path::Path, process::Command};

#[derive(Debug, PartialEq, Eq, Serialize)]
pub enum Scope {
    Ok,
    NoChange,
    Bad(String),
}

fn git(dir: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let out = Command::new("git").args(args).current_dir(dir).output()?;
    if !out.status.success() {
        bail!("git {:?}: {}", args, String::from_utf8_lossy(&out.stderr));
    }
    Ok(out.stdout)
}
fn source_read(line: &str) -> bool {
    line.contains("include_str!")
        || line.contains("include_bytes!")
        || (line.contains("src/")
            && ["read_to_string(", "fs::read(", "File::open("]
                .iter()
                .any(|s| line.contains(s)))
}

const BUILD_PROGRAMS: [&str; 3] = ["cargo", "rustc", "rustup"];
const BUILD_VARIABLES: [&str; 2] = ["CARGO", "RUSTC"];

/// An added line that starts a build: a test that runs `cargo` or `rustc` tests a program this
/// build did not make, so it can pass here and fail wherever it runs for real.
fn nested_build(line: &str) -> bool {
    let code = code_only(line);
    starts_program(code.trim())
        || build_literal(&code)
        || build_variable(&code)
        || shell_build(&code)
}

/// The macros that name the crate's own binary; the `cargo` in front of them is a macro path,
/// not the program a line starts with.
const CARGO_ENV_MACROS: [&str; 2] = ["cargo::cargo_bin!", "cargo::cargo_bin_cmd!"];

fn starts_program(text: &str) -> bool {
    let text = CARGO_ENV_MACROS
        .iter()
        .find_map(|prefix| text.strip_prefix(prefix))
        .unwrap_or(text);
    let name = text
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .next();
    name.is_some_and(|name| BUILD_PROGRAMS.contains(&name))
}

fn build_literal(code: &str) -> bool {
    literals(code).iter().any(|value| program(value))
}

fn program(value: &str) -> bool {
    BUILD_PROGRAMS.iter().any(|name| {
        value == *name
            || value.ends_with(&format!("/{name}"))
            || value.ends_with(&format!("\\{name}"))
    })
}

/// A `"CARGO"` or `"RUSTC"` literal read through `var`, `var_os`, `env!` or `option_env!` is a
/// build started by name; `CARGO_BIN_EXE_*`, `CARGO_MANIFEST_DIR` and `CARGO_PKG_*` are not.
fn build_variable(code: &str) -> bool {
    BUILD_VARIABLES.iter().any(|name| {
        code.match_indices(&format!("\"{name}\""))
            .any(|(at, _)| reads(&code[..at]))
    })
}

fn reads(prefix: &str) -> bool {
    let Some(before) = prefix.trim_end().strip_suffix('(') else {
        return false;
    };
    let callee: String = before
        .trim_end()
        .chars()
        .rev()
        .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '!')
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    matches!(callee.as_str(), "var" | "var_os" | "env!" | "option_env!")
}

/// The calls that start another program, and the shell operators a command can follow.
const COMMAND_CALLS: [&str; 3] = ["Command::new(", ".arg(", ".args("];
const SHELL_SEPARATORS: [&str; 3] = ["&&", ";", "|"];

/// A line that starts a program through `Command::new`, `.arg` or `.args` and keeps a shell
/// command in a string literal, as `Command::new("sh").args(["-c", "cargo build"])` does.
fn shell_build(code: &str) -> bool {
    COMMAND_CALLS.iter().any(|call| code.contains(call))
        && literals(code).iter().any(|value| runs_build(value))
}

/// A shell command line held in a string literal: `cargo test`, `cd x && cargo build`,
/// `a; rustc b`, `a | rustup run stable rustc b`.
fn runs_build(value: &str) -> bool {
    let mut text = value.trim_start();
    while !starts_command(text) {
        let Some(at) = next_separator(text) else {
            return false;
        };
        text = text[at..].trim_start_matches(['&', '|', ';']).trim_start();
    }
    true
}

/// The first shell operator in a command line.
fn next_separator(text: &str) -> Option<usize> {
    SHELL_SEPARATORS
        .iter()
        .filter_map(|separator| text.find(separator))
        .min()
}

/// True when a shell command begins by naming a build program, as `cargo build` does.
fn starts_command(text: &str) -> bool {
    BUILD_PROGRAMS.iter().any(|name| {
        text.strip_prefix(name)
            .is_some_and(|rest| rest.starts_with(char::is_whitespace))
    })
}

fn literals(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut start = None;
    let mut escaped = false;
    for (at, byte) in code.bytes().enumerate() {
        match (start, byte) {
            (None, b'"') => start = Some(at + 1),
            (Some(begin), b'"') if !escaped => {
                out.push(code[begin..at].to_owned());
                start = None;
            }
            _ => {}
        }
        escaped = byte == b'\\' && !escaped;
    }
    out
}

/// The line without its comments, keeping string literals so their contents can be read.
fn code_only(line: &str) -> String {
    let mut out = String::new();
    let mut chars = line.chars().peekable();
    let mut in_string = false;
    let mut escaped = false;
    while let Some(c) = chars.next() {
        if !in_string && c == '/' && chars.peek() == Some(&'/') {
            break;
        }
        if !in_string && c == '/' && chars.peek() == Some(&'*') {
            chars.next();
            let mut previous = ' ';
            for c in chars.by_ref() {
                if previous == '*' && c == '/' {
                    break;
                }
                previous = c;
            }
            continue;
        }
        if in_string && escaped {
            escaped = false;
        } else if in_string && c == '\\' {
            escaped = true;
        } else if c == '"' {
            in_string = !in_string;
        }
        out.push(c);
    }
    out
}

/// The first ban an added line breaks, checked the same way in changed and in new files.
fn banned(line: &str) -> Option<&'static str> {
    if source_read(line) {
        Some("srcread")
    } else if nested_build(line) {
        Some("nested_build")
    } else {
        None
    }
}
fn paths(bytes: &[u8]) -> Result<Vec<String>> {
    bytes
        .split(|b| *b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| Ok(std::str::from_utf8(p)?.to_owned()))
        .collect()
}

pub fn check(workdir: &Path) -> Result<Scope> {
    let changed = paths(&git(
        workdir,
        &["diff", "HEAD", "--name-only", "-z", "--no-renames"],
    )?)?;
    let untracked = paths(&git(
        workdir,
        &["ls-files", "--others", "--exclude-standard", "-z"],
    )?)?;
    if changed.is_empty() && untracked.is_empty() {
        return Ok(Scope::NoChange);
    }
    // Check the ban first, including untracked files regardless of location.
    for file in &changed {
        let diff = git(
            workdir,
            &[
                "diff",
                "HEAD",
                "-U0",
                "--no-ext-diff",
                "--no-renames",
                "--",
                file,
            ],
        )?;
        let mut in_hunk = false;
        for line in String::from_utf8_lossy(&diff).lines() {
            if line.starts_with("@@ ") {
                in_hunk = true;
            } else if in_hunk && line.starts_with('+') {
                if let Some(reason) = banned(&line[1..]) {
                    return Ok(Scope::Bad(reason.into()));
                }
            }
        }
    }
    for file in &untracked {
        let data = fs::read(workdir.join(file)).with_context(|| format!("reading {file}"))?;
        let text = String::from_utf8_lossy(&data);
        if let Some(reason) = text.lines().find_map(banned) {
            return Ok(Scope::Bad(reason.into()));
        }
    }
    for file in changed.iter().chain(untracked.iter()) {
        if file.starts_with("tests/") {
            continue;
        }
        if !file.starts_with("src/") || !file.ends_with(".rs") || untracked.contains(file) {
            return Ok(Scope::Bad(format!("file:{file}")));
        }
        let head = match git(workdir, &["show", &format!("HEAD:{file}")]) {
            Ok(v) => v,
            Err(_) => return Ok(Scope::Bad(format!("file:{file}"))),
        };
        let text = String::from_utf8(head)?;
        let limit = text
            .lines()
            .position(|l| l.contains("#[cfg(test)]"))
            .map(|n| n + 1)
            .unwrap_or_else(|| text.lines().count() + 1);
        let diff = git(
            workdir,
            &[
                "diff",
                "HEAD",
                "-U0",
                "--no-ext-diff",
                "--no-renames",
                "--",
                file,
            ],
        )?;
        let diff = String::from_utf8(diff)?;
        if diff.contains("Binary files ") {
            return Ok(Scope::Bad(format!("file:{file}")));
        }
        let mut old = 0usize;
        let mut in_hunk = false;
        for line in diff.lines() {
            if line.starts_with("@@ ") {
                in_hunk = true;
                let range = line
                    .split_whitespace()
                    .nth(1)
                    .context("bad hunk header")?
                    .trim_start_matches('-');
                let (start, count) = range.split_once(',').unwrap_or((range, "1"));
                old = start.parse()?;
                if count == "0" {
                    old += 1;
                }
            } else if !in_hunk {
                continue;
            } else if line.starts_with('-') {
                if old < limit {
                    return Ok(Scope::Bad(format!("del:{file}:{old}")));
                }
                old += 1;
            } else if line.starts_with('+') && old < limit {
                return Ok(Scope::Bad(format!("pos:{file}:{old}")));
            } else if line.starts_with(' ') {
                old += 1;
            }
        }
    }
    Ok(Scope::Ok)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    fn repo() -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        let p = t.path();
        for args in [
            &["init", "-q"][..],
            &["config", "user.email", "test@example.com"],
            &["config", "user.name", "Test"],
        ] {
            assert!(Command::new("git")
                .args(args)
                .current_dir(p)
                .status()
                .unwrap()
                .success());
        }
        fs::create_dir(p.join("src")).unwrap();
        fs::write(
            p.join("src/a.rs"),
            "fn a() {}\n#[cfg(test)]\nmod tests {}\n",
        )
        .unwrap();
        Command::new("git")
            .args(["add", "."])
            .current_dir(p)
            .status()
            .unwrap();
        assert!(Command::new("git")
            .args(["commit", "-qm", "base"])
            .current_dir(p)
            .status()
            .unwrap()
            .success());
        t
    }
    #[test]
    fn insertion_before_cfg_is_bad() {
        let t = repo();
        fs::write(
            t.path().join("src/a.rs"),
            "added\nfn a() {}\n#[cfg(test)]\nmod tests {}\n",
        )
        .unwrap();
        assert_eq!(
            check(t.path()).unwrap(),
            Scope::Bad("pos:src/a.rs:1".into())
        );
    }
    #[test]
    fn tracked_source_read_is_bad() {
        let t = repo();
        fs::write(
            t.path().join("src/a.rs"),
            "fn a() {}\n#[cfg(test)]\ninclude_str!(\"src/a.rs\");\nmod tests {}\n",
        )
        .unwrap();
        assert_eq!(check(t.path()).unwrap(), Scope::Bad("srcread".into()));
    }
    #[test]
    fn include_str_without_src_is_bad() {
        let t = repo();
        fs::write(
            t.path().join("src/a.rs"),
            "fn a() {}\n#[cfg(test)]\nlet source = include_str!(\"output.rs\");\nmod tests {}\n",
        )
        .unwrap();
        assert_eq!(check(t.path()).unwrap(), Scope::Bad("srcread".into()));
    }
    #[test]
    fn include_bytes_without_src_is_bad() {
        let t = repo();
        fs::write(
            t.path().join("src/a.rs"),
            "fn a() {}\n#[cfg(test)]\nlet source = include_bytes!(\"../README.md\");\nmod tests {}\n",
        )
        .unwrap();
        assert_eq!(check(t.path()).unwrap(), Scope::Bad("srcread".into()));
    }
    #[test]
    fn runtime_reads_require_src_on_same_line() {
        for operation in ["read_to_string(", "fs::read(", "File::open("] {
            assert!(!source_read(&format!("{operation}\"output.rs\")")));
            assert!(source_read(&format!("{operation}\"src/output.rs\")")));
        }
    }
    #[test]
    fn no_change() {
        let t = repo();
        assert_eq!(check(t.path()).unwrap(), Scope::NoChange);
    }
    #[test]
    fn tests_allowed() {
        let t = repo();
        fs::create_dir(t.path().join("tests")).unwrap();
        fs::write(t.path().join("tests/a.rs"), "test").unwrap();
        assert_eq!(check(t.path()).unwrap(), Scope::Ok);
    }
    #[test]
    fn cfg_allowed() {
        let t = repo();
        fs::write(
            t.path().join("src/a.rs"),
            "fn a() {}\n#[cfg(test)]\nmod tests { fn x() {} }\n",
        )
        .unwrap();
        assert_eq!(check(t.path()).unwrap(), Scope::Ok);
    }
    #[test]
    fn above_bad() {
        let t = repo();
        fs::write(
            t.path().join("src/a.rs"),
            "fn b() {}\n#[cfg(test)]\nmod tests {}\n",
        )
        .unwrap();
        assert_eq!(
            check(t.path()).unwrap(),
            Scope::Bad("del:src/a.rs:1".into())
        );
    }
    #[test]
    fn new_src_bad() {
        let t = repo();
        fs::write(t.path().join("src/b.rs"), "x").unwrap();
        assert_eq!(check(t.path()).unwrap(), Scope::Bad("file:src/b.rs".into()));
    }
    #[test]
    fn other_bad() {
        let t = repo();
        fs::write(t.path().join("other"), "x").unwrap();
        assert_eq!(check(t.path()).unwrap(), Scope::Bad("file:other".into()));
    }
    #[test]
    fn read_bad() {
        let t = repo();
        fs::create_dir(t.path().join("tests")).unwrap();
        fs::write(t.path().join("tests/a.rs"), "include_str!(\"src/a.rs\")").unwrap();
        assert_eq!(check(t.path()).unwrap(), Scope::Bad("srcread".into()));
    }

    #[test]
    fn programs_are_refused() {
        for line in [
            "let _ = Command::new(\"cargo\");",
            "let _ = Command::new(\"rustc\");",
            "let _ = Command::new(\"rustup\")?.args([\"run\"]);",
            "let _ = Command::new(\"/usr/local/bin/cargo\");",
            "cargo test --offline",
            "rustc --version",
        ] {
            assert!(nested_build(line), "{line}");
        }
    }

    #[test]
    fn environment_builds_are_refused() {
        for line in [
            "let cargo = std::env::var_os(\"CARGO\").unwrap_or_else(|| \"cargo\".into());",
            "let rustc = std::env::var(\"RUSTC\").unwrap();",
            "let tool = env!(\"CARGO\");",
            "let tool = option_env!(\"RUSTC\").unwrap();",
        ] {
            assert!(nested_build(line), "{line}");
        }
    }

    #[test]
    fn names_that_are_not_programs_are_allowed() {
        for line in [
            "let bin = assert_cmd::cargo::cargo_bin!(\"xh\");",
            "let mut cmd = Command::cargo_bin(\"xh\").unwrap();",
            "let exe = env!(\"CARGO_BIN_EXE_xh\");",
            "let root = env!(\"CARGO_MANIFEST_DIR\");",
            "let version = env!(\"CARGO_PKG_VERSION\");",
            "// cargo test would build another xh",
            "/* run cargo check */ let _ = 1;",
            "assert!(out.status.success(), \"the cargo build failed\");",
            "let path = \"target/debug/xh\";",
            "let repo = \"cargo-mutants\";",
        ] {
            assert!(!nested_build(line), "{line}");
        }
    }

    // The macros that name this crate's own binary are paths under `cargo::`, not programs.
    #[test]
    fn the_cargo_binary_macros_are_allowed() {
        for line in [
            "cargo::cargo_bin!(\"xh\")",
            "cargo::cargo_bin_cmd!(\"xh\")",
            "let bin = cargo::cargo_bin!(\"xh\");",
            "let mut cmd = cargo::cargo_bin_cmd!(\"xh\");",
        ] {
            assert!(!nested_build(line), "{line}");
        }
        for line in [
            "cargo.arg(\"build\");",
            "cargo test --offline",
            "let _ = Command::new(\"cargo\");",
        ] {
            assert!(nested_build(line), "{line}");
        }
    }

    // `sh -c "cargo build"` runs the same build a bare `cargo build` line does.
    #[test]
    fn a_build_in_a_shell_command_is_refused() {
        for line in [
            "let out = Command::new(\"sh\").args([\"-c\", \"cargo build --features x\"]);",
            "let out = Command::new(\"sh\").args([\"-c\", \"cd x && cargo test\"]);",
            "let out = Command::new(\"sh\").arg(\"-c\").arg(\"true; rustc --version\");",
            "let out = Command::new(\"sh\").args([\"-c\", \"ls | rustup run stable rustc\"]);",
        ] {
            assert!(nested_build(line), "{line}");
        }
        for line in [
            "assert!(out.status.success(), \"cargo build failed\");",
            "let out = Command::new(\"sh\").args([\"-c\", \"ls -l\"]);",
            "let out = Command::new(\"sh\").args([\"-c\", \"cargo-mutants --list\"]);",
            "let name = \"cargo-build.log\";",
        ] {
            assert!(!nested_build(line), "{line}");
        }
    }

    #[test]
    fn nested_build_in_tracked_source_is_bad() {
        let t = repo();
        fs::write(
            t.path().join("src/a.rs"),
            "fn a() {}\n#[cfg(test)]\nmod tests { fn builds() { let _ = Command::new(\"rustc\"); } }\n",
        )
        .unwrap();
        assert_eq!(check(t.path()).unwrap(), Scope::Bad("nested_build".into()));
    }

    #[test]
    fn nested_build_in_a_new_file_is_bad() {
        let t = repo();
        fs::create_dir(t.path().join("tests")).unwrap();
        fs::write(
            t.path().join("tests/a.rs"),
            "fn builds() { let _ = std::env::var_os(\"CARGO\"); }\n",
        )
        .unwrap();
        assert_eq!(check(t.path()).unwrap(), Scope::Bad("nested_build".into()));
    }

    // The two lines a test used to build another `xh` with the feature on.
    #[test]
    fn the_signature_guard_test_is_refused() {
        let t = repo();
        fs::create_dir(t.path().join("tests")).unwrap();
        fs::write(
            t.path().join("tests/a.rs"),
            "let cargo = std::env::var_os(\"CARGO\").unwrap_or_else(|| \"cargo\".into());\nlet build = Command::new(cargo);\n",
        )
        .unwrap();
        assert_eq!(check(t.path()).unwrap(), Scope::Bad("nested_build".into()));
    }
}
