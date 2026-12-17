use crate::{
    mutants::parse_name,
    scope::{self, Scope},
};
use anyhow::{Context, Result};
use serde::Serialize;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, PartialEq, Eq, Serialize)]
pub enum Verdict {
    Killed,
    Survived,
    TestsFail,
    ScopeBad(String),
    NoChange,
    Timeout,
    Error(String),
}
#[derive(Debug, Clone)]
pub struct Config {
    pub cargo_mutants: PathBuf,
    pub timeout: Duration,
    pub features: crate::features::Features,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            cargo_mutants: "cargo-mutants".into(),
            timeout: Duration::from_secs(900),
            features: crate::features::Features::default(),
        }
    }
}
pub fn description_regex(name: &str) -> String {
    regex::escape(parse_name(name).3)
}

pub fn judge(workdir: &Path, name: &str, out_dir: &Path, config: &Config) -> Result<Verdict> {
    config.features.validate()?;
    match scope::check(workdir)? {
        Scope::Ok => {}
        Scope::NoChange => return Ok(Verdict::NoChange),
        Scope::Bad(s) => return Ok(Verdict::ScopeBad(s)),
    }
    let mut test = Command::new("cargo");
    test.args(["test", "-q"]);
    config.features.apply(&mut test)?;
    if !test
        .current_dir(workdir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?
        .success()
    {
        return Ok(Verdict::TestsFail);
    }
    let (file, line, col, description) = parse_name(name);
    if line == 0 || col == 0 || description.is_empty() {
        return Ok(Verdict::Error("invalid mutant name".into()));
    }
    let output = if out_dir.is_absolute() {
        out_dir.to_path_buf()
    } else {
        env::current_dir()?.join(out_dir)
    };
    let mut cmd = Command::new("cargo");
    cmd.args([
        "mutants",
        "-j1",
        "--no-shuffle",
        "--file",
        file,
        "--re",
        &description_regex(name),
        "--output",
    ])
    .arg(&output)
    .current_dir(workdir)
    .stdout(Stdio::null())
    .stderr(Stdio::null());
    config.features.apply(&mut cmd)?;
    if config.cargo_mutants != Path::new("cargo-mutants") {
        let binary = fs::canonicalize(&config.cargo_mutants).context("cargo-mutants path")?;
        if binary.file_name().is_none_or(|n| n != "cargo-mutants") {
            return Ok(Verdict::Error("binary must be named cargo-mutants".into()));
        }
        let mut paths = vec![binary
            .parent()
            .context("binary has no parent")?
            .to_path_buf()];
        paths.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
        cmd.env("PATH", env::join_paths(paths)?);
    }
    let mut child = cmd.spawn()?;
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if start.elapsed() >= config.timeout {
            child.kill()?;
            child.wait()?;
            return Ok(Verdict::Timeout);
        }
        thread::sleep(Duration::from_millis(50));
    };
    // cargo-mutants may return nonzero for missed mutants; caught.txt is authoritative.
    let caught = match fs::read_to_string(output.join("mutants.out/caught.txt")) {
        Ok(s) => s,
        Err(e) => {
            return Ok(Verdict::Error(format!(
                "cargo mutants exited {status}; cannot read caught.txt: {e}"
            )))
        }
    };
    Ok(if caught.lines().any(|l| l == name) {
        Verdict::Killed
    } else {
        Verdict::Survived
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn escape_description() {
        let re = description_regex("a.rs:1:2: replace < with <= in Foo::bar");
        let re = regex::Regex::new(&format!("^{re}$")).unwrap();
        assert!(re.is_match("replace < with <= in Foo::bar"));
        assert!(!re.is_match("replace < with <= in FooX:bar"));
    }
}
