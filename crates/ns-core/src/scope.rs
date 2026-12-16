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
            } else if in_hunk && line.starts_with('+') && source_read(&line[1..]) {
                return Ok(Scope::Bad("srcread".into()));
            }
        }
    }
    for file in &untracked {
        let data = fs::read(workdir.join(file)).with_context(|| format!("reading {file}"))?;
        if String::from_utf8_lossy(&data).lines().any(source_read) {
            return Ok(Scope::Bad("srcread".into()));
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
}
