use crate::{
    mutants::{self, parse_name},
    scope::{self, Scope},
};
use anyhow::{Context, Result};
use serde::Serialize;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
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
    pub test_rss_limit_mb: u64,
    pub features: crate::features::Features,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            cargo_mutants: "cargo-mutants".into(),
            timeout: Duration::from_secs(900),
            test_rss_limit_mb: crate::memguard::DEFAULT_TEST_RSS_LIMIT_MB,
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
    run_mutant(workdir, name, out_dir, config)
}

#[derive(Debug, Serialize)]
pub struct Check {
    pub passed: bool,
    pub tests_passed: usize,
    pub failing_tests: Vec<String>,
    pub mutant: Option<String>,
    pub mutant_result: Option<Verdict>,
    pub reason: String,
}

pub fn check(workdir: &Path, outcomes: &Path, out_dir: &Path, config: &Config) -> Result<Check> {
    config.features.validate()?;
    fs::create_dir_all(out_dir)?;
    let stdout = out_dir.join("baseline.stdout");
    let stderr = out_dir.join("baseline.stderr");
    let mut test = Command::new("cargo");
    test.arg("test")
        .current_dir(workdir)
        .stdout(fs::File::create(&stdout)?)
        .stderr(fs::File::create(&stderr)?);
    config.features.apply(&mut test)?;
    let status = wait(&mut test, config.timeout)?;
    let text = format!(
        "{}\n{}",
        fs::read_to_string(stdout)?,
        fs::read_to_string(stderr)?
    );
    let summary = regex::Regex::new(r"test result: (?:ok|FAILED)\. (\d+) passed;")?;
    let tests_passed = summary
        .captures_iter(&text)
        .filter_map(|c| c[1].parse::<usize>().ok())
        .sum();
    let failed = regex::Regex::new(r"(?m)^test (.+) \.\.\. FAILED\s*$")?;
    let failing_tests = failed
        .captures_iter(&text)
        .take(5)
        .map(|c| c[1].to_owned())
        .collect();
    let mut result = Check {
        passed: false,
        tests_passed,
        failing_tests,
        mutant: None,
        mutant_result: None,
        reason: String::new(),
    };
    if status.is_none() {
        result.reason = "baseline tests timed out".into();
        return Ok(result);
    }
    if !status.is_some_and(|s| s.success()) {
        result.reason = "baseline tests failed".into();
        return Ok(result);
    }
    if tests_passed == 0 {
        result.reason = "baseline ran zero tests".into();
        return Ok(result);
    }
    let Some(mutant) = mutants::caught(&fs::read_to_string(outcomes)?)?
        .into_iter()
        .next()
    else {
        result.reason = "no caught mutant in baseline outcomes".into();
        return Ok(result);
    };
    result.mutant = Some(mutant.name.clone());
    let verdict = run_mutant(workdir, &mutant.name, out_dir, config)?;
    result.passed = verdict == Verdict::Killed;
    result.reason = if result.passed {
        "target check passed".into()
    } else {
        format!("known caught mutant result: {verdict:?}")
    };
    result.mutant_result = Some(verdict);
    Ok(result)
}

fn wait(cmd: &mut Command, timeout: Duration) -> Result<Option<ExitStatus>> {
    let mut child = cmd.spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        if start.elapsed() >= timeout {
            child.kill()?;
            child.wait()?;
            return Ok(None);
        }
        thread::sleep(Duration::from_millis(50));
    }
}

fn run_mutant(workdir: &Path, name: &str, out_dir: &Path, config: &Config) -> Result<Verdict> {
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
    crate::memguard::apply(&mut cmd, config.test_rss_limit_mb)?;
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
    // Never accept a caught list left by a previous invocation.
    let previous = output.join("mutants.out");
    if previous.exists() {
        fs::remove_dir_all(previous)?;
    }
    let Some(status) = wait(&mut cmd, config.timeout)? else {
        return Ok(Verdict::Timeout);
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
