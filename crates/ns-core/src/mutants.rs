use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Default, Serialize, PartialEq, Eq)]
pub struct Counts {
    pub caught: usize,
    pub missed: usize,
    pub timeout: usize,
    pub unviable: usize,
    pub total: usize,
}

/// A validated measurement: the outcome counts, the guard limit that was in force, and how many
/// files the guard removed from cargo-mutants' reused copy.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Measurement {
    #[serde(flatten)]
    pub counts: Counts,
    pub test_rss_limit_mb: u64,
    pub left_files_removed: usize,
}

pub fn counts(json: &str) -> Result<Counts> {
    let outcomes: serde_json::Value = serde_json::from_str(json)?;
    let entries = outcomes
        .get("outcomes")
        .and_then(|v| v.as_array())
        .context("missing outcomes")?;
    let mut counts = Counts::default();
    for entry in entries {
        let scenario = entry.get("scenario").context("missing scenario")?;
        let summary = entry
            .get("summary")
            .and_then(|v| v.as_str())
            .context("missing summary")?;
        if scenario.as_str() == Some("Baseline") {
            if summary != "Success" {
                bail!("baseline did not pass");
            }
            continue;
        }
        if !scenario.get("Mutant").is_some_and(|v| v.is_object()) {
            bail!("invalid mutant scenario");
        }
        match summary {
            "CaughtMutant" => counts.caught += 1,
            "MissedMutant" => counts.missed += 1,
            "Timeout" => counts.timeout += 1,
            "Unviable" => counts.unviable += 1,
            _ => bail!("unknown mutant outcome"),
        }
        counts.total += 1;
    }
    Ok(counts)
}

/// Run an unfiltered measurement and publish its outcomes only after validation. Every test
/// binary runs under `ns memguard`, so a mutant that makes a test grow past the limit fails, and
/// the guard sweeps the files a test leaves in cargo-mutants' copy out of `NS_SWEEP_DIR`.
pub fn measure(
    workdir: &Path,
    out: &Path,
    timeout_secs: u64,
    jobs: usize,
    test_rss_limit_mb: u64,
    features: &crate::features::Features,
) -> Result<Measurement> {
    anyhow::ensure!(
        timeout_secs > 0 && jobs > 0,
        "timeout and jobs must be positive"
    );
    crate::memguard::check_limit(test_rss_limit_mb)?;
    features.validate()?;
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let scratch = parent.join(format!(".ns-measure-{}-{nonce}", std::process::id()));
    fs::create_dir(&scratch)?;
    let sweep_dir = scratch.join("sweep");
    fs::create_dir(&sweep_dir)?;
    let result = (|| {
        let mut cmd = Command::new("cargo");
        cmd.arg("mutants")
            .arg("--output")
            .arg(fs::canonicalize(&scratch)?)
            .arg("--timeout")
            .arg(timeout_secs.to_string())
            .arg("--jobs")
            .arg(jobs.to_string())
            .current_dir(workdir)
            .env(crate::sweep::DIR_VARIABLE, fs::canonicalize(&sweep_dir)?)
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        features.apply(&mut cmd)?;
        crate::memguard::apply(&mut cmd, test_rss_limit_mb)?;
        let status = cmd.status().context("running cargo mutants")?;
        anyhow::ensure!(
            matches!(status.code(), Some(0 | 2 | 3)),
            "cargo mutants failed: {status}"
        );
        let text = fs::read_to_string(scratch.join("mutants.out/outcomes.json"))
            .context("reading measured outcomes")?;
        let counts = counts(&text)?;
        let temp = scratch.join("outcomes.json");
        fs::write(&temp, text)?;
        fs::rename(temp, out)?;
        Ok(Measurement {
            counts,
            test_rss_limit_mb,
            left_files_removed: crate::sweep::removed_files(&sweep_dir)?,
        })
    })();
    fs::remove_dir_all(scratch)?;
    result
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mutant {
    pub name: String,
    pub file: String,
    pub line: usize,
    pub column: usize,
    pub function_name: Option<String>,
    pub fn_start_line: Option<usize>,
    pub fn_end_line: Option<usize>,
    pub genre: String,
}

#[derive(Deserialize)]
struct Outcomes {
    outcomes: Vec<Outcome>,
}
#[derive(Deserialize)]
struct Outcome {
    scenario: Scenario,
    summary: String,
}
#[derive(Deserialize)]
enum Scenario {
    Baseline,
    Mutant(RawMutant),
}
#[derive(Deserialize)]
struct RawMutant {
    name: String,
    file: String,
    function: Option<Function>,
    span: Span,
    genre: String,
}
#[derive(Deserialize)]
struct Function {
    function_name: String,
    span: Span,
}
#[derive(Deserialize)]
struct Span {
    start: Position,
    end: Option<Position>,
}
#[derive(Deserialize)]
struct Position {
    line: usize,
    #[serde(default)]
    column: usize,
}

pub fn survivors(outcomes_json: &str) -> Result<Vec<Mutant>> {
    with_summary(outcomes_json, "MissedMutant")
}

pub fn caught(outcomes_json: &str) -> Result<Vec<Mutant>> {
    let mut result = with_summary(outcomes_json, "CaughtMutant")?;
    result.sort_by(|a, b| {
        (&a.file, a.line, a.column, &a.name).cmp(&(&b.file, b.line, b.column, &b.name))
    });
    Ok(result)
}

fn with_summary(outcomes_json: &str, summary: &str) -> Result<Vec<Mutant>> {
    let outcomes: Outcomes = serde_json::from_str(outcomes_json)?;
    Ok(outcomes
        .outcomes
        .into_iter()
        .filter_map(|outcome| {
            if outcome.summary != summary {
                return None;
            }
            let Scenario::Mutant(m) = outcome.scenario else {
                return None;
            };
            let (function_name, fn_start_line, fn_end_line) = match m.function {
                Some(f) => (
                    Some(f.function_name),
                    Some(f.span.start.line),
                    f.span.end.map(|p| p.line),
                ),
                None => (None, None, None),
            };
            Some(Mutant {
                name: m.name,
                file: m.file,
                line: m.span.start.line,
                column: m.span.start.column,
                function_name,
                fn_start_line,
                fn_end_line,
                genre: m.genre,
            })
        })
        .collect())
}

/// Split from the right so paths containing colons remain intact.
pub fn parse_name(name: &str) -> (&str, usize, usize, &str) {
    if let Some((location, description)) = name.split_once(": ") {
        let mut parts = location.rsplitn(3, ':');
        if let (Some(col), Some(line), Some(file)) = (parts.next(), parts.next(), parts.next()) {
            if let (Ok(line), Ok(col)) = (line.parse(), col.parse()) {
                return (file, line, col, description);
            }
        }
    }
    (name, 0, 0, "")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parse_outcomes() {
        let json = r#"{"outcomes":[{"scenario":"Baseline","summary":"Success"},{"scenario":{"Mutant":{"name":"caught","file":"a.rs","span":{"start":{"line":1,"column":1}},"genre":"x"}},"summary":"CaughtMutant"},{"scenario":{"Mutant":{"name":"missed","file":"a.rs","span":{"start":{"line":2,"column":3}},"genre":"x"}},"summary":"MissedMutant"},{"scenario":{"Mutant":{"name":"unviable","file":"a.rs","span":{"start":{"line":3,"column":1}},"genre":"x"}},"summary":"Unviable"}]}"#;
        let ms = survivors(json).unwrap();
        assert_eq!(ms.len(), 1);
        assert_eq!(ms[0].line, 2);
        assert_eq!(ms[0].fn_start_line, None);
    }
    #[test]
    fn count_measurement_outcomes_and_reject_incomplete_data() {
        let json = r#"{"outcomes":[{"scenario":"Baseline","summary":"Success"},{"scenario":{"Mutant":{}},"summary":"CaughtMutant"},{"scenario":{"Mutant":{}},"summary":"MissedMutant"},{"scenario":{"Mutant":{}},"summary":"Timeout"},{"scenario":{"Mutant":{}},"summary":"Unviable"}]}"#;
        assert_eq!(
            counts(json).unwrap(),
            Counts {
                caught: 1,
                missed: 1,
                timeout: 1,
                unviable: 1,
                total: 4
            }
        );
        for bad in [
            "{}",
            r#"{"outcomes":[{"scenario":"Baseline","summary":"Failure"}]}"#,
            r#"{"outcomes":[{"scenario":{"Mutant":{}},"summary":"Unknown"}]}"#,
            r#"{"outcomes":[{"scenario":"Something","summary":"Success"}]}"#,
        ] {
            assert!(counts(bad).is_err());
        }
    }
    #[test]
    fn name() {
        assert_eq!(
            parse_name("src/a.rs:69:5: replace < with <= in Foo::bar"),
            ("src/a.rs", 69, 5, "replace < with <= in Foo::bar")
        );
    }
}
