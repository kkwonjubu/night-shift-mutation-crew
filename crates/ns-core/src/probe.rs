use crate::mutants::Mutant;
use anyhow::Result;
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Debug, PartialEq, Eq, Serialize)]
pub enum Probe {
    Compiled,
    NotCompiled,
    SuspectCfg,
    Unknown(String),
}
struct Restore {
    path: PathBuf,
    bytes: Vec<u8>,
}
impl Drop for Restore {
    fn drop(&mut self) {
        let _ = fs::write(&self.path, &self.bytes);
    }
}

fn instrument(text: &str, start: usize) -> Option<String> {
    let mut offset = 0;
    for (i, line) in text.split_inclusive('\n').enumerate() {
        offset += line.len();
        if i + 1 >= start && line.trim_end().ends_with('{') {
            let mut result = text.to_owned();
            result.insert_str(
                offset,
                if line.ends_with('\n') {
                    "compile_error!(\"ns-probe\");\n"
                } else {
                    "\ncompile_error!(\"ns-probe\");\n"
                },
            );
            return Some(result);
        }
    }
    None
}
fn suspect(text: &str, line: usize) -> bool {
    if line == 0 {
        return false;
    }
    let lines: Vec<_> = text.lines().collect();
    let Some(current) = lines.get(line - 1) else {
        return false;
    };
    if current.contains("Prefix::") || current.contains("Prefix(") {
        return true;
    }
    lines[line.saturating_sub(9)..line.min(lines.len())]
        .iter()
        .rev()
        .find(|l| l.contains("cfg(") || l.contains("cfg!("))
        .is_some_and(|l| l.contains("windows") || l.contains("not(unix)"))
}
pub fn check(workdir: &Path, mutant: &Mutant) -> Result<Probe> {
    check_with_features(workdir, mutant, &crate::features::Features::default())
}

pub fn check_with_features(
    workdir: &Path,
    mutant: &Mutant,
    features: &crate::features::Features,
) -> Result<Probe> {
    features.validate()?;
    let Some(start) = mutant.fn_start_line.filter(|n| *n > 0) else {
        return Ok(Probe::Unknown("nospan".into()));
    };
    let path = workdir.join(&mutant.file);
    let bytes = fs::read(&path)?;
    let text = std::str::from_utf8(&bytes)?;
    let Some(changed) = instrument(text, start) else {
        return Ok(Probe::Unknown("nobrace".into()));
    };
    let cfg = suspect(text, mutant.line);
    let guard = Restore { path, bytes };
    fs::write(&guard.path, changed)?;
    let mut command = Command::new("cargo");
    command.args(["check", "--all-targets", "-q"]);
    features.apply(&mut command)?;
    let output = command.current_dir(workdir).output()?;
    fs::write(&guard.path, &guard.bytes)?;
    drop(guard);
    if output.status.success() {
        Ok(Probe::NotCompiled)
    } else if output.stdout.windows(8).any(|w| w == b"ns-probe")
        || output.stderr.windows(8).any(|w| w == b"ns-probe")
    {
        Ok(if cfg {
            Probe::SuspectCfg
        } else {
            Probe::Compiled
        })
    } else {
        Ok(Probe::Unknown("other".into()))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unknown_span_or_missing_brace_leaves_source_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("source.rs");
        let source = "fn declaration();\n";
        fs::write(&path, source).unwrap();
        let mut mutant = Mutant {
            name: "example".into(),
            file: "source.rs".into(),
            line: 1,
            column: 1,
            function_name: None,
            fn_start_line: None,
            fn_end_line: None,
            genre: "test".into(),
        };
        assert_eq!(
            check(dir.path(), &mutant).unwrap(),
            Probe::Unknown("nospan".into())
        );
        mutant.fn_start_line = Some(1);
        assert_eq!(
            check(dir.path(), &mutant).unwrap(),
            Probe::Unknown("nobrace".into())
        );
        assert_eq!(fs::read_to_string(path).unwrap(), source);
    }
    #[test]
    fn guard_restores_on_unwind() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("source");
        let original = b"original\r\n";
        fs::write(&path, original).unwrap();
        let result = std::panic::catch_unwind(|| {
            let _guard = Restore {
                path: path.clone(),
                bytes: original.to_vec(),
            };
            fs::write(&path, "modified").unwrap();
            panic!("test unwind");
        });
        assert!(result.is_err());
        assert_eq!(fs::read(path).unwrap(), original);
    }
    #[test]
    fn braces() {
        assert_eq!(
            instrument("fn x()\n{  \nbody\n}", 1).unwrap(),
            "fn x()\n{  \ncompile_error!(\"ns-probe\");\nbody\n}"
        );
        assert!(instrument("fn x();", 1).is_none());
    }
    #[test]
    fn cfg_and_prefix() {
        assert!(suspect("#[cfg(windows)]\nfoo", 2));
        assert!(suspect("#[cfg(not(unix))]\nfoo", 2));
        assert!(suspect("Prefix::Disk", 1));
        assert!(suspect("Prefix(x)", 1));
        assert!(!suspect("#[cfg(windows)]\n#[cfg(unix)]\nfoo", 3));
    }
}
