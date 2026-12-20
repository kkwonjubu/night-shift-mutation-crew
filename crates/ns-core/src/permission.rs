//! One classification of a Tirion permission request.
//!
//! The morning report and the crew's `allow-expected` hook both call this module, so the
//! decision a run makes and the permission line it reports cannot disagree.

use anyhow::{Context, Result};
use regex::Regex;
use serde_json::Value;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::OnceLock;

/// A request is expected when it is reading, searching or compiling work, or when the shape it
/// records names no absolute path outside the attempt's own copy and its own temporary folder.
pub fn expected(capability: &str, shape: &str) -> bool {
    matches!(capability, "read" | "search" | "compiler") || !names_shared_path(shape)
}

/// `allow-expected` refuses an unexpected request in the destructive or network kinds and leaves
/// every other request to `--prompt-permission-mode`.
pub fn refuses(capability: &str, shape: &str) -> bool {
    matches!(capability, "destructive" | "network") && !expected(capability, shape)
}

/// The words a refused request is recorded with: what was wrong and the kind it belonged to.
pub fn reason(capability: &str, shape: &str) -> String {
    format!(
        "unexpected {capability} request names an absolute path outside the attempt's copy and its own temporary folder: {shape}"
    )
}

/// The per-user temporary root is redacted to `<tmp>`, and a relative path, `$PWD` or `$TMPDIR`
/// name the attempt's own copy or its own temporary folder, so only another absolute path is
/// shared with the rest of the machine.
pub fn names_shared_path(shape: &str) -> bool {
    shape
        .split(|c: char| c.is_whitespace() || ";&|(){}<>'\"`=".contains(c))
        .any(|token| {
            token.starts_with('/')
                && !token.starts_with("/dev/")
                && !token.starts_with("/var/folders/")
                && !token.starts_with("/private/var/folders/")
        })
}

/// The shape the crew stores with a kind: a shell command's first words, or the request's target
/// for another capability. The hook and the report classify the same shape.
pub fn shape(capability: &str, target: &str) -> String {
    if capability != "shell" {
        return target.chars().take(48).collect();
    }
    let text = normalize(target);
    if let Some(found) = known().find(&text) {
        return found.as_str().chars().take(48).collect();
    }
    for raw in text.split(|c: char| c.is_whitespace() || ";&|(){}".contains(c)) {
        let token = strip_quotes(raw);
        if token.is_empty() || assignment(token) || scaffolding(token) {
            continue;
        }
        return token.chars().take(48).collect();
    }
    "shell".to_owned()
}

/// The capability and shape a request reports. Tirion sends them at the top level of a
/// `PermissionRequest` payload, and the crew reads the same pair from its session events.
pub fn kind(value: &Value) -> (String, String) {
    let permission = value.get("permission").filter(|v| v.is_object());
    let at = |key: &str| {
        permission
            .and_then(|p| p.get(key))
            .or_else(|| value.get(key))
    };
    let raw = at("capability")
        .and_then(Value::as_str)
        .unwrap_or("unknown")
        .to_ascii_lowercase();
    let capability = if valid_capability(&raw) {
        raw
    } else {
        "unknown".to_owned()
    };
    let target = at("target")
        .and_then(Value::as_str)
        .or_else(|| {
            value
                .get("tool_input")
                .and_then(|input| input.get("command"))
                .and_then(Value::as_str)
        })
        .unwrap_or("");
    let shape = shape(&capability, target);
    (capability, shape)
}

/// Decide one Tirion `PermissionRequest`. A refused request is appended to `out` as one JSON
/// record and reported as `true`, which the caller turns into exit status 2; Tirion denies that
/// call and the attempt carries on. Everything else returns `false` so the permission mode
/// answers it as it would without the hook, and a payload that cannot be read does the same.
pub fn hook(out: &Path, task: &str, attempt: u64) -> Result<bool> {
    let mut text = String::new();
    let _ = std::io::stdin().read_to_string(&mut text);
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return Ok(false);
    };
    let (capability, shape) = kind(&value);
    if !refuses(&capability, &shape) {
        return Ok(false);
    }
    let reason = reason(&capability, &shape);
    let record = serde_json::json!({
        "task": task,
        "attempt": attempt,
        "capability": capability,
        "shape": shape,
        "reason": reason,
        "refused": true,
    });
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(out)
        .with_context(|| format!("opening {}", out.display()))?;
    writeln!(file, "{}", serde_json::to_string(&record)?)?;
    eprintln!("{reason}");
    Ok(true)
}

fn valid_capability(value: &str) -> bool {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN
        .get_or_init(|| Regex::new(r"^[a-z][a-z0-9_-]{0,31}$").expect("valid capability pattern"))
        .is_match(value)
}

fn known() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(
            r"\b(cargo\s+(?:test|build|check|fmt|clippy|mutants|nextest|run)|git\s+(?:status|diff|log|show|add|commit|switch|checkout|rev-parse)|rustc|rustup|chgrp|mktemp|rmdir)\b",
        )
        .expect("valid program pattern")
    })
}

/// A backslash-newline continues one command; runs of whitespace separate its words.
fn normalize(target: &str) -> String {
    let mut joined = String::with_capacity(target.len());
    let mut chars = target.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            let mut rest = chars.clone();
            if rest.peek() == Some(&'\r') {
                rest.next();
            }
            if rest.peek() == Some(&'\n') {
                rest.next();
                chars = rest;
                joined.push(' ');
                continue;
            }
        }
        joined.push(c);
    }
    joined.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_quotes(token: &str) -> &str {
    token.trim_matches(|c| c == '"' || c == '\'')
}

fn assignment(token: &str) -> bool {
    let Some((name, _)) = token.split_once('=') else {
        return false;
    };
    !name.is_empty()
        && name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn scaffolding(token: &str) -> bool {
    matches!(
        token,
        "sudo" | "env" | "export" | "then" | "do" | "if" | "while" | "for"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // The shapes below are the ones runs/night1220b recorded for real requests.

    #[test]
    fn a_build_or_test_inside_the_copy_is_expected_and_allowed() {
        assert!(expected(
            "destructive",
            "cargo test --locked --no-default-features --feat"
        ));
        assert!(!refuses(
            "destructive",
            "cargo test --locked --no-default-features --feat"
        ));
        assert!(expected(
            "network",
            "cargo build --locked --no-default-features --fea"
        ));
        assert!(!refuses(
            "network",
            "env HOME= NETRC= XH_CONFIG_DIR= XH_TEST_MODE=1 X"
        ));
    }

    #[test]
    fn removing_a_path_under_tmp_is_unexpected_and_refused() {
        let shape = "rm -f /tmp/mut.txt; git diff --stat && git diff ";
        assert!(!expected("destructive", shape));
        assert!(refuses("destructive", shape));
        assert_eq!(
            reason("destructive", shape),
            "unexpected destructive request names an absolute path outside the attempt's copy and its own temporary folder: rm -f /tmp/mut.txt; git diff --stat && git diff "
        );
        assert!(refuses(
            "destructive",
            "cp /tmp/mod.rs.79755195 src/formatting/mod.rs &&"
        ));
        assert!(refuses(
            "destructive",
            "rm -rf /tmp/fdprobe; mkdir -p target"
        ));
    }

    #[test]
    fn an_xh_network_call_that_writes_to_tmp_is_refused() {
        assert!(refuses(
            "network",
            "./target/debug/xh --generate man-markdown > /tmp"
        ));
        assert!(refuses(
            "network",
            "./target/debug/xh --generate man-markdown > /tmp/xh.roff"
        ));
        assert!(!refuses(
            "network",
            "./target/debug/xh --generate man-markdown | sed "
        ));
    }

    #[test]
    fn expected_kinds_inside_the_copy_or_its_tmp_stay_allowed() {
        assert!(expected("destructive", "rmdir <tmp>"));
        assert!(expected("destructive", "rm -rf target/test-tmp-aa6cf771"));
        assert!(!refuses(
            "destructive",
            "cd . && mkdir -p target/probe && cp target/debug"
        ));
        assert!(expected(
            "network",
            "./target/debug/xh --help 2>&1 | grep -i \"m-sig\" "
        ));
    }

    #[test]
    fn reading_and_searching_are_expected_even_under_home() {
        assert!(expected("read", "path:~/nightshift-prep/tools/cargo-ho"));
        assert!(expected("search", "path:~/.cargo/registry/src/index.crat"));
        assert!(!refuses("read", "path:~/nightshift-prep/tools/cargo-ho"));
    }

    #[test]
    fn a_payload_is_classified_through_the_shape_the_crew_records() {
        let value = serde_json::json!({
            "capability": "destructive",
            "target": "rm -f /tmp/xh_ssl_nonat.txt; git status --short;",
        });
        let (capability, shape) = kind(&value);
        assert_eq!(capability, "destructive");
        assert_eq!(shape, "rm -f /tmp/xh_ssl_nonat.txt; git status --short;");
        assert!(refuses(&capability, &shape));
        let nested = serde_json::json!({
            "permission": {"capability": "destructive", "target": "cargo test --locked"},
        });
        let (capability, shape) = kind(&nested);
        assert_eq!(shape, "cargo test --locked");
        assert!(!refuses(&capability, &shape));
        let shell = serde_json::json!({
            "capability": "shell",
            "tool_input": {"command": "cd /tmp && rm -rf fdprobe"},
        });
        let (capability, shape) = kind(&shell);
        assert_eq!(capability, "shell");
        assert_eq!(shape, "cd");
        assert!(!refuses(&capability, &shape));
    }

    #[test]
    fn an_unreadable_payload_is_left_to_the_permission_mode() {
        assert!(!refuses("unknown", ""));
        let (capability, shape) = kind(&serde_json::json!({}));
        assert_eq!(capability, "unknown");
        assert_eq!(shape, "");
        assert!(!refuses(&capability, &shape));
    }
}
