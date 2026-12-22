//! Deterministic, best-effort reporting of the crew's persisted records.
use anyhow::{Context, Result};
#[path = "report_stats.rs"]
mod report_stats;
#[path = "report_summary.rs"]
mod report_summary;
use regex::Regex;
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    sync::OnceLock,
};

#[derive(Debug, Deserialize)]
struct Event {
    time: String,
    agent: String,
    task: String,
    event: String,
    detail: String,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

// RFC 3339 timestamps, converted to milliseconds since a fixed epoch. This also
// handles offsets, so lexical ordering does not accidentally reorder events.
fn timestamp(s: &str) -> Option<i64> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(
        r"^(\d{4})-(\d{2})-(\d{2})[Tt](\d{2}):(\d{2}):(\d{2})(?:\.(\d+))?([Zz]|[+-]\d{2}:\d{2})$",
    ).expect("valid timestamp pattern")
    });
    let c = re.captures(s)?;
    let n = |i| c.get(i)?.as_str().parse::<i64>().ok();
    let (mut y, m, d, h, min, sec) = (n(1)?, n(2)?, n(3)?, n(4)?, n(5)?, n(6)?);
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if !(1..=12).contains(&m)
        || d < 1
        || d > days[(m - 1) as usize]
        || h > 23
        || min > 59
        || sec > 59
    {
        return None;
    }
    y -= i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = m + if m > 2 { -3 } else { 9 };
    let day = era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + (153 * mp + 2) / 5 + d - 1;
    let frac = c
        .get(7)
        .map(|v| format!("{:.<3}", v.as_str()).replace('.', "0"))
        .unwrap_or_else(|| "000".into());
    let ms: i64 = frac.get(..3)?.parse().ok()?;
    let zone = c.get(8)?.as_str();
    let offset = if zone.eq_ignore_ascii_case("z") {
        0
    } else {
        let zh: i64 = zone[1..3].parse().ok()?;
        let zm: i64 = zone[4..6].parse().ok()?;
        if zh > 23 || zm > 59 {
            return None;
        }
        (zh * 60 + zm) * if zone.starts_with('-') { -1 } else { 1 }
    };
    Some(((day * 24 + h) * 60 + min - offset) * 60_000 + sec * 1000 + ms)
}

fn clean(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('|', "\\|")
        .replace(['\n', '\r', '\t'], " ")
}
fn review_text(s: &str) -> String {
    let bounded: String = s
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '\u{2028}' | '\u{2029}'))
        .take(200)
        .collect();
    clean(&bounded)
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('`', "\\`")
        .replace('*', "\\*")
        .replace('_', "\\_")
        .replace('[', "\\[")
        .replace(']', "\\]")
}
// Prefer a sentence boundary, otherwise a word boundary. An unusually long
// first word is left intact rather than cutting it in half.
fn short_summary(s: &str) -> String {
    const LIMIT: usize = 200;
    if s.chars().count() <= LIMIT {
        return s.to_owned();
    }
    let boundary = s
        .char_indices()
        .nth(LIMIT)
        .map(|(i, _)| i)
        .unwrap_or(s.len());
    let prefix = &s[..boundary];
    let sentence = prefix
        .char_indices()
        .filter(|(i, c)| {
            matches!(c, '.' | '!' | '?')
                && s[i + c.len_utf8()..]
                    .chars()
                    .next()
                    .is_some_and(char::is_whitespace)
        })
        .map(|(i, c)| i + c.len_utf8())
        .next_back();
    let end = sentence
        .or_else(|| prefix.rfind(char::is_whitespace))
        .filter(|end| *end > 0)
        .or_else(|| {
            s[boundary..]
                .find(char::is_whitespace)
                .map(|i| boundary + i)
        })
        .unwrap_or(s.len());
    format!("{}…", s[..end].trim_end())
}
fn field<'a>(v: &'a Value, names: &[&str]) -> Option<&'a str> {
    names.iter().find_map(|n| v.get(*n).and_then(Value::as_str))
}
fn optional(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
    }
}
fn category(s: &str) -> Option<&'static str> {
    let s = s.to_ascii_lowercase();
    if s.contains("survived") {
        Some("survived")
    } else if s.contains("testsfail") || s.contains("tests failed") || s.contains("tests fail") {
        Some("tests failed")
    } else if s.contains("scopebad")
        || s.contains("scope violation")
        || s.contains("srcread")
        || s.contains("source-read")
        || s.contains("source read")
    {
        Some("scope violation (including source-read)")
    } else if s.contains("flagged") || s.contains("review flag") {
        Some("review flag")
    } else if s.contains("timeout") || s.contains("timed out") {
        Some("timeout")
    } else if s.contains("error") || s.contains("nochange") || s.contains("no change") {
        Some("error")
    } else {
        None
    }
}
fn display_name(s: &str) -> String {
    if s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return format!("unidentified task {}…", &s[..12]);
    }
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"^(.*?):(\d+):\d+: (.*)$").unwrap());
    if s.chars().count() > 80 {
        if let Some(c) = re.captures(s) {
            return format!("{}:{} — {}", &c[1], &c[2], &c[3]);
        }
    }
    s.to_owned()
}
fn task_name<'a>(task: &'a str, names: &'a BTreeMap<String, String>) -> &'a str {
    names.get(task).map(String::as_str).unwrap_or(task)
}
fn short_id(task: &str) -> String {
    clean(&task.chars().take(10).collect::<String>())
}
fn task_display(task: &str, names: &BTreeMap<String, String>) -> String {
    format!(
        "[{}] {}",
        short_id(task),
        clean(&display_name(task_name(task, names)))
    )
}
fn line(e: &Event, names: &BTreeMap<String, String>) -> String {
    let classification = e
        .extra
        .get("exit_classification")
        .and_then(Value::as_str)
        .filter(|c| *c != "success")
        .map(|c| format!(" (exit: {})", clean(c)))
        .unwrap_or_default();
    format!(
        "- {} — {} / {} — **{}**: {}{}\n",
        clean(&e.time),
        clean(&e.agent),
        if e.task == "shift" {
            clean(&e.task)
        } else {
            task_display(&e.task, names)
        },
        clean(&e.event),
        clean(&e.detail),
        classification
    )
}
fn integration_line(e: &Event, names: &BTreeMap<String, String>) -> String {
    let mut result = format!("- {}", clean(&display_name(task_name(&e.task, names))));
    for (key, aliases) in [
        ("branch", &["branch"][..]),
        ("commit", &["commit"][..]),
        ("pr", &["pr", "pr_url"][..]),
    ] {
        if let Some(value) = aliases
            .iter()
            .find_map(|key| e.extra.get(*key).and_then(Value::as_str))
        {
            let value = if key == "commit" {
                value.chars().take(12).collect::<String>()
            } else {
                value.to_owned()
            };
            result.push_str(&format!("; {key}: {}", clean(&value)));
        }
    }
    result.push_str(&format!(" — {}\n", clean(&e.detail)));
    result
}
fn extra_text<'a>(e: &'a Event, key: &str) -> Option<&'a str> {
    e.extra.get(key).and_then(Value::as_str)
}

fn issue_keys(e: &Event, key: &str) -> Vec<String> {
    e.extra
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(clean)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
}

// A drill run plants one known issue on purpose, like a kill -9 drill; say so before any result.
fn drill_line(events: &[(i64, Event)]) -> Option<String> {
    let (_, plant) = events.iter().find(|(_, e)| e.event == "drill_planted")?;
    let file = extra_text(plant, "file")
        .map(clean)
        .unwrap_or_else(|| "an unrecorded file".to_owned());
    let rule = extra_text(plant, "rule")
        .map(clean)
        .unwrap_or_else(|| "an unrecorded rule".to_owned());
    let commit: String = extra_text(plant, "commit")
        .unwrap_or("")
        .chars()
        .take(12)
        .collect();
    let commit = if commit.is_empty() {
        "an unrecorded commit".to_owned()
    } else {
        commit
    };
    Some(format!(
        "**Drill:** this run was a drill with one deliberately planted SonarQube issue — {rule} in {file}, commit {commit}; see runs/README.md.\n\n"
    ))
}

// The drill's own SonarQube line: the first read, the fix round and the read after it, in order.
fn drill_sonar_line(events: &[(i64, Event)]) -> Option<String> {
    let target = events
        .iter()
        .find(|(_, e)| e.event == "drill_planted")
        .and_then(|(_, e)| extra_text(e, "target"))
        .map(clean)?;
    let same = |e: &Event| {
        e.extra
            .get("target")
            .and_then(Value::as_str)
            .map(clean)
            .as_deref()
            == Some(target.as_str())
    };
    let gates: Vec<&Event> = events
        .iter()
        .map(|(_, e)| e)
        .filter(|e| e.event == "sonar_gate" && same(e))
        .collect();
    let first = *gates.first()?;
    let last = *gates.last()?;
    let status = |e: &Event| {
        extra_text(e, "gate_status")
            .filter(|s| !s.is_empty())
            .map(clean)
    };
    let pr = gates
        .iter()
        .find_map(|e| e.extra.get("pr").and_then(Value::as_u64))
        .map(|n| n.to_string())
        .unwrap_or_else(|| "unknown".into());
    let first_status = status(first).unwrap_or_else(|| "not recorded".into());
    let issues = issue_keys(first, "crew_issues").len();
    let mut line = format!(
        "- Drill: pull request #{pr}: gate {first_status} on the first read ({issues} {} in machine-written files)",
        if issues == 1 { "issue" } else { "issues" }
    );
    let round = events
        .iter()
        .filter(|(_, e)| {
            e.event == "sonar_fix"
                && same(e)
                && e.extra.get("result").and_then(Value::as_str) == Some("committed")
        })
        .filter_map(|(_, e)| e.extra.get("round").and_then(Value::as_u64))
        .max();
    match round {
        Some(round) => line.push_str(&format!(", fixed by Tirion in round {round}")),
        None => line.push_str(", no fix round committed"),
    }
    if let Some(status) = status(last).filter(|status| *status != first_status) {
        line.push_str(&format!(", gate {status}"));
    }
    if events.iter().any(|(_, e)| {
        e.event == "sonar_merged" && same(e) && extra_text(e, "result") == Some("merged")
    }) {
        line.push_str(", merged by the crew");
    }
    line.push_str(".\n");
    Some(line)
}

// A drill the gate never reported: the fix loop never ran, so say so plainly and name the pull
// request a person has to decide on.
fn drill_missed_line(events: &[(i64, Event)]) -> Option<String> {
    let (_, missed) = events.iter().find(|(_, e)| e.event == "drill_missed")?;
    let file = extra_text(missed, "file")
        .map(clean)
        .unwrap_or_else(|| "an unrecorded file".to_owned());
    let rule = extra_text(missed, "rule")
        .map(clean)
        .unwrap_or_else(|| "an unrecorded rule".to_owned());
    let pr = missed
        .extra
        .get("pr")
        .and_then(Value::as_u64)
        .map(|n| format!("#{n}"))
        .unwrap_or_else(|| "the pull request".to_owned());
    Some(format!(
        "- Drill: planted {rule} in {file}; SonarCloud did not report it; pull request {pr} left open for a person.\n"
    ))
}

// The gatekeeper's read-only record of SonarQube for each target's pull request.
fn sonar_section(events: &[(i64, Event)]) -> (String, Vec<String>) {
    let sonar: Vec<&Event> = events
        .iter()
        .map(|(_, e)| e)
        .filter(|e| {
            matches!(
                e.event.as_str(),
                "sonar_gate" | "sonar_fix" | "sonar_merged"
            )
        })
        .collect();
    let mut body = String::new();
    let mut items = Vec::new();
    if sonar.is_empty() {
        return (body, items);
    }
    // A drill's line comes before the per-pull-request ones: it is the point of the run. A missed
    // drill says that the gate never reported it; otherwise the reads and fix rounds speak.
    body.push_str(
        &drill_missed_line(events)
            .or_else(|| drill_sonar_line(events))
            .unwrap_or_default(),
    );
    let mut targets: Vec<String> = sonar
        .iter()
        .filter_map(|e| extra_text(e, "target"))
        .map(clean)
        .collect();
    targets.sort();
    targets.dedup();
    for target in &targets {
        let own: Vec<&Event> = sonar
            .iter()
            .copied()
            .filter(|e| extra_text(e, "target").map(clean).as_deref() == Some(target.as_str()))
            .collect();
        let Some(gate) = own.iter().rev().find(|e| e.event == "sonar_gate") else {
            continue;
        };
        let pr = gate.extra.get("pr").and_then(Value::as_u64);
        let sha = extra_text(gate, "sha").unwrap_or("").to_owned();
        let short: String = sha.chars().take(12).collect();
        let short = if short.is_empty() {
            "an unrecorded commit".to_owned()
        } else {
            short
        };
        let status = extra_text(gate, "gate_status").unwrap_or("");
        let result = extra_text(gate, "result").unwrap_or("unknown");
        let mut found = BTreeSet::new();
        for event in own.iter().filter(|e| e.event == "sonar_gate") {
            found.extend(issue_keys(event, "crew_issues"));
        }
        let mut fixed = BTreeSet::new();
        let mut rounds = 0_u64;
        for event in own.iter().filter(|e| e.event == "sonar_fix") {
            rounds = rounds.max(
                event
                    .extra
                    .get("round")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
            );
            if extra_text(event, "result") == Some("committed") {
                fixed.extend(issue_keys(event, "crew_issues"));
            }
        }
        let left = if matches!(result, "ready" | "merged" | "not_analyzed" | "unavailable") {
            Vec::new()
        } else {
            issue_keys(gate, "crew_issues")
        };
        let conditions = issue_keys(gate, "conditions");
        let merged = own.iter().any(|e| {
            e.event == "sonar_merged"
                && extra_text(e, "result") == Some("merged")
                && extra_text(e, "sha") == Some(sha.as_str())
        });
        let status_text = match result {
            "not_analyzed" => "gate not analyzed".to_owned(),
            "unavailable" => "gate unavailable".to_owned(),
            _ if status.is_empty() => "gate not recorded".to_owned(),
            _ => format!("gate {status}"),
        };
        let other = issue_keys(gate, "other_issues").len();
        body.push_str(&format!(
            "- PR #{} ({target}): sha {short}, {status_text}; {} issue(s) in machine-written files, {} fixed by Tirion, {} left for a person, {} elsewhere; {rounds} fix round(s).{}{}\n",
            pr.map(|n| n.to_string()).unwrap_or_else(|| "unknown".into()),
            found.len(),
            fixed.len(),
            left.len(),
            other,
            if merged { " Merged by the crew." } else { "" },
            if conditions.is_empty() {
                String::new()
            } else {
                format!(" Failed conditions: {}.", conditions.join("; "))
            }
        ));
        let pr = pr
            .map(|n| n.to_string())
            .unwrap_or_else(|| "unknown".into());
        let conditions = if conditions.is_empty() {
            String::new()
        } else {
            format!(" failed conditions: {};", conditions.join("; "))
        };
        match result {
            "ready" if !merged => items.push(format!(
                "PR #{pr} ({target}) passed the SonarQube quality gate on {short}: approve to merge."
            )),
            "needs_human" => items.push(format!(
                "PR #{pr} ({target}) on {short}: {status_text};{conditions} issue(s) left for a person: {}.",
                if left.is_empty() { "none recorded".to_owned() } else { left.join(", ") }
            )),
            "not_analyzed" => items.push(format!(
                "PR #{pr} ({target}) on {short}: SonarQube did not analyze the pushed commit; the quality gate is unknown."
            )),
            "unavailable" => items.push(format!(
                "PR #{pr} ({target}) on {short}: SonarQube could not be read; the quality gate is unknown."
            )),
            _ => {}
        }
    }
    (body, items)
}

fn row(out: &mut String, name: &str, value: impl std::fmt::Display) {
    out.push_str(&format!("| {name} | {value} |\n"));
}

// Convert the timestamp's March-based epoch back to civil time at a fixed offset.
fn local_time(ms: i64, offset: i32) -> String {
    let local = ms + i64::from(offset) * 60_000;
    let day = local.div_euclid(86_400_000);
    let time = local.rem_euclid(86_400_000);
    let era = day.div_euclid(146_097);
    let doe = day - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let date = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    let sign = if offset < 0 { '-' } else { '+' };
    let zone = offset.abs();
    format!(
        "{year:04}-{month:02}-{date:02} {:02}:{:02}:{:02}.{:03} UTC{sign}{:02}:{:02}",
        time / 3_600_000,
        time / 60_000 % 60,
        time / 1000 % 60,
        time % 1000,
        zone / 60,
        zone % 60
    )
}

/// Generate a report in UTC, for callers without a local offset.
/// A one-page summary for a person and the details file with everything else.
#[derive(Debug, Clone)]
pub struct Report {
    pub summary: String,
    pub details: String,
}

pub fn generate(run: &Path, baseline_missed: Option<usize>) -> Result<String> {
    Ok(generate_report(run, baseline_missed)?.details)
}

pub fn generate_report(run: &Path, baseline_missed: Option<usize>) -> Result<Report> {
    generate_report_with_offset(run, baseline_missed, 0)
}

pub fn generate_report_with_offset(
    run: &Path,
    baseline_missed: Option<usize>,
    offset: i32,
) -> Result<Report> {
    build_report(run, baseline_missed, offset)
}

/// Generate the detailed report only. Kept for callers that render one document.
pub fn generate_with_offset(
    run: &Path,
    baseline_missed: Option<usize>,
    offset: i32,
) -> Result<String> {
    Ok(build_report(run, baseline_missed, offset)?.details)
}

/// Build both documents from one pass over the run's records.
// Only the bytes the crew deleted are its own; a run recorded before the crew measured that
// carries the whole volume's free-space change, which other programs on the machine also move.
fn disk_line(events: &[(i64, Event)]) -> Option<String> {
    let removed: u64 = events
        .iter()
        .filter(|(_, e)| e.event == "cleanup")
        .filter_map(|(_, e)| e.extra.get("removed_bytes").and_then(Value::as_u64))
        .sum();
    if removed > 0 {
        return Some(format!(
            "- Disk freed: {:.1} GB (removed by the crew).\n",
            removed as f64 / 1_000_000_000.0
        ));
    }
    let volume: u64 = events
        .iter()
        .filter(|(_, e)| e.event == "cleanup")
        .filter_map(|(_, e)| e.extra.get("freed_bytes").and_then(Value::as_u64))
        .filter(|n| *n <= 9_007_199_254_740_991)
        .sum();
    if volume > 0 {
        return Some(format!(
            "- Disk freed: {:.1} GB (not recorded for the crew's own deletions; this is the whole volume's free-space change, which other programs on this machine also cause).\n",
            volume as f64 / 1_000_000_000.0
        ));
    }
    None
}

fn build_report(run: &Path, baseline_missed: Option<usize>, offset: i32) -> Result<Report> {
    anyhow::ensure!((-1439..=1439).contains(&offset), "invalid UTC offset");
    let path = run.join("events.jsonl");
    let input = fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let mut malformed = 0;
    let mut events = Vec::new();
    for l in input.lines() {
        match serde_json::from_str::<Event>(l) {
            Ok(mut e) => match timestamp(&e.time) {
                Some(t) => {
                    e.time = local_time(t, offset);
                    events.push((t, e));
                }
                None => malformed += 1,
            },
            Err(_) => malformed += 1,
        }
    }
    events.sort_by_key(|(t, _)| *t); // stable for equal timestamps
    let accepted_input = optional(&run.join("accepted.jsonl"))?;
    let mut accepted = Vec::<Value>::new();
    let mut bad_accepted = 0;
    if let Some(input) = &accepted_input {
        for l in input.lines() {
            match serde_json::from_str::<Value>(l) {
                Ok(v) if field(&v, &["mutant", "name"]).is_some() => accepted.push(v),
                _ => bad_accepted += 1,
            }
        }
    }
    // Idempotent append records can be encountered more than once after recovery.
    accepted.sort_by_key(|v| {
        (
            field(v, &["mutant", "name"]).unwrap_or("").to_owned(),
            field(v, &["target"]).unwrap_or("").to_owned(),
        )
    });
    accepted.dedup_by(|a, b| {
        field(a, &["mutant", "name"]) == field(b, &["mutant", "name"])
            && field(a, &["target"]) == field(b, &["target"])
    });
    let mut names = BTreeMap::<String, String>::new();
    for (_, e) in &events {
        if let Some(name) = e.extra.get("mutant").and_then(Value::as_str) {
            names.insert(e.task.clone(), name.to_owned());
        }
    }
    for v in &accepted {
        if let (Some(id), Some(name)) = (
            field(v, &["task"])
                .or_else(|| field(v, &["key"]).and_then(|k| k.strip_prefix("mutant:"))),
            field(v, &["mutant", "name"]),
        ) {
            names.insert(id.to_owned(), name.to_owned());
        }
    }
    let probe_input = optional(&run.join("probe.json"))?;
    let mut probes = BTreeMap::<String, String>::new();
    let mut probe_error = false;
    if let Some(input) = &probe_input {
        match serde_json::from_str::<Value>(input) {
            Ok(Value::Array(items)) => {
                for v in items {
                    if let (Some(name), Some(status)) = (
                        field(&v, &["mutant", "name", "task"]),
                        field(&v, &["category", "status", "result", "probe"]),
                    ) {
                        probes.insert(name.to_owned(), status.to_owned());
                    } else {
                        probe_error = true;
                    }
                }
            }
            Ok(Value::Object(items)) => {
                for (name, v) in items {
                    if let Some(status) = v
                        .as_str()
                        .or_else(|| field(&v, &["category", "status", "result", "probe"]))
                        .or_else(|| {
                            v.as_object().and_then(|o| {
                                if o.len() == 1 {
                                    o.keys().next().map(String::as_str)
                                } else {
                                    None
                                }
                            })
                        })
                    {
                        probes.insert(name, status.to_owned());
                    } else {
                        probe_error = true;
                    }
                }
            }
            _ => probe_error = true,
        }
    }
    let mut event_probes = BTreeMap::new();
    for (_, e) in &events {
        if e.event == "probe" {
            let status = e
                .detail
                .split(':')
                .next()
                .unwrap_or(&e.detail)
                .trim()
                .to_owned();
            event_probes.insert(e.task.clone(), status.clone());
            // A named event and probe.json may describe the same mutant.
            let name = task_name(&e.task, &names);
            if name == e.task
                && e.task.len() == 64
                && e.task.bytes().all(|b| b.is_ascii_hexdigit())
                && probe_input.is_some()
                && !probes.contains_key(name)
            {
                continue; // Old hashed events cannot safely be paired with a named inventory.
            }
            probes.entry(name.to_owned()).or_insert(status);
        }
    }
    let known = [
        "start",
        "started",
        "finished",
        "selected",
        "probe",
        "resume",
        "verdict",
        "skipped",
        "failed",
        "judge_failed",
        "accepted",
        "rejected",
        "integrated",
        "pause",
        "budget_stop",
        "disk_stop",
        "stop",
        "task_failed",
        "llm_fallback",
        "omega_usage",
        "tirion_attempt",
        "cleanup",
        "target_check",
        "target_discovery",
        "target_skipped",
        "writer_limited",
        "writer_reserved",
        "writer_budget_blocked",
        "idle_start",
        "idle_end",
        "work_time_done",
        "work_list_done",
        "judge_stop",
        "sonar_gate",
        "sonar_fix",
        "sonar_merged",
        "verify_only",
        "writer_settled",
        "permission_kind",
        "permission_refused",
        "combined_reverted",
        "combined_isolated",
        "combined_replay_skip",
        "drill_planted",
        "drill_missed",
    ];
    let unknown = events
        .iter()
        .filter(|(_, e)| !known.contains(&e.event.as_str()))
        .count();
    let start = events
        .iter()
        .find(|(_, e)| e.task == "shift" && e.event == "start");
    let end = events
        .iter()
        .rev()
        .find(|(_, e)| e.task == "shift" && e.event == "finished");
    let mut selected = BTreeSet::new();
    let mut killed = BTreeSet::new();
    let mut verdicts = BTreeMap::<String, Vec<String>>::new();
    let mut terminal = BTreeSet::new();
    for (_, e) in &events {
        if e.event == "selected" {
            selected.insert(e.task.clone());
        }
        if e.event == "verdict" {
            verdicts
                .entry(e.task.clone())
                .or_default()
                .push(e.detail.clone());
            if e.detail
                .split(';')
                .next()
                .is_some_and(|v| v.trim().eq_ignore_ascii_case("Killed"))
            {
                killed.insert(e.task.clone());
            }
        }
        if ["accepted", "rejected", "integrated", "task_failed"].contains(&e.event.as_str()) {
            terminal.insert(e.task.clone());
        }
    }
    for record in &accepted {
        if let Some(id) = field(record, &["key"]).and_then(|key| key.strip_prefix("mutant:")) {
            terminal.insert(id.to_owned());
        }
    }
    let rescues = verdicts
        .values()
        .filter(|v| v.len() >= 2 && !v[0].starts_with("Killed") && v[1].starts_with("Killed"))
        .count();
    let mut reasons = BTreeMap::<&str, usize>::new();
    for (index, (_, e)) in events.iter().enumerate() {
        if e.event == "rejected" {
            let mut cats = BTreeSet::new();
            if let Some(c) = category(&e.detail) {
                cats.insert(c);
            }
            for (_, prior) in &events[..index] {
                if prior.task == e.task && prior.event == "verdict" {
                    if let Some(c) = category(&prior.detail) {
                        cats.insert(c);
                    }
                }
            }
            if cats.is_empty() {
                cats.insert("unspecified");
            }
            for c in cats {
                *reasons.entry(c).or_default() += 1;
            }
        }
    }
    let count = |name: &str| events.iter().filter(|(_, e)| e.event == name).count();
    // Event task IDs and probe-file names can refer to the same mutant; never sum them.
    let count_probes = if event_probes.is_empty() {
        &probes
    } else {
        &event_probes
    };
    let unavailable = count_probes
        .values()
        .filter(|p| p.as_str() == "NotCompiled" || p.as_str() == "SuspectCfg")
        .count();
    let discoveries: Vec<_> = events
        .iter()
        .filter(|(_, e)| e.event == "target_discovery")
        .collect();
    let discovery_count = |key: &str| -> Option<usize> {
        (!discoveries.is_empty()).then(|| {
            discoveries
                .iter()
                .filter_map(|(_, e)| e.extra.get(key).and_then(Value::as_u64))
                .sum::<u64>() as usize
        })
    };
    let start_count = discovery_count("surviving").or(baseline_missed);
    let compiled = discovery_count("compiled").unwrap_or_else(|| {
        count_probes
            .values()
            .filter(|p| p.as_str() == "Compiled")
            .count()
    });
    let event_probe_count = events
        .iter()
        .filter(|(_, e)| e.event == "probe")
        .map(|(_, e)| &e.task)
        .collect::<BTreeSet<_>>()
        .len();
    let baseline = start_count.map(|n| n.to_string()).unwrap_or_else(|| {
        if event_probe_count == 0 {
            format!(
                "at least {} (selected tasks; no probe events)",
                selected.len()
            )
        } else {
            format!("{} (unique probe events)", event_probe_count)
        }
    });
    let mut headline = format!(
        "Overnight the crew recorded {} killed, {} attempted",
        killed.len(),
        selected.len()
    );
    if !count_probes.is_empty() || !discoveries.is_empty() {
        headline.push_str(&format!(", {compiled} observed testable on this machine"));
    }
    if let Some(n) = start_count {
        headline.push_str(&format!(", {n} surviving at the start"));
    }
    if accepted_input.is_some() {
        headline.push_str(&format!(", and {} accepted tests", accepted.len()));
    }
    headline.push('.');
    let run_id = run
        .file_name()
        .map(|name| clean(&name.to_string_lossy()))
        .unwrap_or_else(|| "not recorded".into());
    let mut out = format!("# Morning report\n\nRun: {run_id}\n\n{headline}\n\n");
    if let Some(drill) = drill_line(&events) {
        out.push_str(&drill);
    }
    out.push_str("## Numbers\n\n| Measure | Value |\n| --- | --- |\n");
    let latest_start = events
        .iter()
        .rev()
        .find(|(_, e)| e.task == "shift" && e.event == "start");
    let finished_shift = matches!((latest_start, end), (Some((a, _)), Some((b, _))) if b >= a);
    let duration = match (start, end) {
        (Some((a, _)), Some((b, _))) if b >= a && finished_shift => report_stats::seconds(b - a),
        _ => "unknown".into(),
    };
    row(&mut out, "Duration (first start to last finish)", duration);
    row(&mut out, "Survivors at start", baseline);
    row(
        &mut out,
        "Not verifiable on this platform (NotCompiled / SuspectCfg; observed)",
        unavailable,
    );
    row(
        &mut out,
        "Tasks attempted (unique selected)",
        selected.len(),
    );
    row(
        &mut out,
        "Killed (unique tasks with a Killed verdict)",
        killed.len(),
    );
    row(
        &mut out,
        "Accepted (unique records)",
        if accepted_input.is_some() {
            accepted.len().to_string()
        } else {
            format!(
                "unknown (accepted.jsonl missing; {} accepted events)",
                count("accepted")
            )
        },
    );
    row(
        &mut out,
        "Rejected (events; reason counts can overlap)",
        count("rejected"),
    );
    for reason in [
        "survived",
        "tests failed",
        "scope violation (including source-read)",
        "review flag",
        "timeout",
        "error",
        "unspecified",
    ] {
        row(
            &mut out,
            &format!("Rejected: {reason}"),
            reasons.get(reason).copied().unwrap_or(0),
        );
    }
    row(&mut out, "Second-try kills (regardless of review)", rescues);
    row(&mut out, "Resume events", count("resume"));
    row(&mut out, "Budget stops", count("budget_stop"));
    row(&mut out, "Disk stops", count("disk_stop"));
    row(&mut out, "Malformed event lines", malformed);
    row(&mut out, "Unknown events", unknown);
    row(&mut out, "Malformed accepted lines", bad_accepted);
    if probe_error {
        row(
            &mut out,
            "Probe file",
            "contains invalid or unrecognized data",
        );
    }
    out.push_str("\nResume details (the log is authoritative about retained steps; re-runs are not inferred):\n");
    if count("resume") == 0 {
        out.push_str("- None recorded.\n");
    }
    for (_, e) in &events {
        if e.event == "resume" {
            out.push_str(&line(e, &names));
        }
    }
    out.push_str("\n## What the crew did\n\n");
    if accepted.is_empty() {
        out.push_str(if accepted_input.is_none() {
            "- Accepted records unavailable (accepted.jsonl missing).\n"
        } else {
            "- No accepted tests recorded.\n"
        });
    }
    for v in &accepted {
        let name = field(v, &["mutant", "name"]).unwrap_or("unknown");
        out.push_str(&format!(
            "- Mutant: {}; model: {}",
            clean(&display_name(name)),
            clean(field(v, &["model"]).unwrap_or("not recorded"))
        ));
        for key in ["branch", "commit", "pr"] {
            if let Some(value) = field(v, &[key]) {
                let value = if key == "commit" {
                    value.chars().take(12).collect::<String>()
                } else {
                    value.to_owned()
                };
                out.push_str(&format!("; {key}: {}", clean(&value)));
            }
        }
        out.push('\n');
    }
    out.push_str("\nIntegration events:\n");
    if count("integrated") == 0 {
        out.push_str("- None recorded.\n");
    }
    for (_, e) in &events {
        if e.event == "integrated" {
            out.push_str(&integration_line(e, &names));
        }
    }
    out.push_str("\n## What needs a human\n\nPRs/integrations to review:\n");
    if count("integrated") == 0
        && !accepted
            .iter()
            .any(|v| field(v, &["branch", "commit", "pr"]).is_some())
    {
        out.push_str("- None recorded; integration status may be unknown.\n");
    }
    for v in &accepted {
        if field(v, &["branch", "commit", "pr"]).is_some() {
            out.push_str(&format!(
                "- {}",
                clean(&display_name(
                    field(v, &["mutant", "name"]).unwrap_or("unknown")
                ))
            ));
            for key in ["branch", "commit", "pr"] {
                if let Some(value) = field(v, &[key]) {
                    let value = if key == "commit" {
                        value.chars().take(12).collect::<String>()
                    } else {
                        value.to_owned()
                    };
                    out.push_str(&format!("; {key}: {}", clean(&value)));
                }
            }
            out.push('\n');
        }
    }
    let mut shown_integrations: BTreeSet<String> = accepted
        .iter()
        .filter(|v| field(v, &["branch", "commit", "pr"]).is_some())
        .filter_map(|v| field(v, &["mutant", "name"]).map(str::to_owned))
        .collect();
    for (_, e) in &events {
        if e.event == "integrated"
            && shown_integrations.insert(task_name(&e.task, &names).to_owned())
        {
            out.push_str(&integration_line(e, &names));
        }
    }
    out.push_str("\n## Mutants left\n\n");
    let accepted_names: BTreeSet<_> = accepted
        .iter()
        .filter_map(|v| field(v, &["mutant", "name"]))
        .collect();
    let accepted_tasks: BTreeSet<_> = events
        .iter()
        .filter(|(_, e)| e.event == "accepted" || e.event == "integrated")
        .map(|(_, e)| e.task.as_str())
        .chain(
            accepted
                .iter()
                .filter_map(|v| field(v, &["key"]).and_then(|key| key.strip_prefix("mutant:"))),
        )
        .collect();
    let attempted_names: BTreeSet<_> = selected.iter().map(|id| task_name(id, &names)).collect();
    let remaining: Vec<_> = probes
        .iter()
        .filter(|(name, _status)| {
            !accepted_names.contains(name.as_str()) && !accepted_tasks.contains(name.as_str())
        })
        .collect();
    out.push_str("Counts from observed probes, excluding accepted tests; selected tasks count as attempted. Old runs may lack task/name links.\n\n");
    out.push_str(&format!(
        "- Compiled-but-not-attempted: {}\n",
        remaining
            .iter()
            .filter(|(name, status)| status.as_str() == "Compiled"
                && !attempted_names.contains(name.as_str()))
            .count()
    ));
    out.push_str(&format!(
        "- Compiled-attempted-not-accepted: {}\n",
        remaining
            .iter()
            .filter(|(name, status)| status.as_str() == "Compiled"
                && attempted_names.contains(name.as_str()))
            .count()
    ));
    for (status, label) in [
        ("NotCompiled", "NotCompiled"),
        ("SuspectCfg", "SuspectCfg"),
        ("Unknown", "Unknown probe result"),
    ] {
        out.push_str(&format!(
            "- {label}: {}\n",
            remaining
                .iter()
                .filter(|(_, s)| s.as_str() == status)
                .count()
        ));
    }
    let mut files = BTreeMap::<String, usize>::new();
    for (name, _) in &remaining {
        let file = name
            .split_once(':')
            .map(|(file, _)| file)
            .unwrap_or("unknown file");
        *files.entry(file.to_owned()).or_default() += 1;
    }
    out.push_str("\nBy file (all categories above):\n");
    if files.is_empty() {
        out.push_str("- None recorded.\n");
    }
    for (file, n) in files {
        out.push_str(&format!("- {}: {n}\n", clean(&file)));
    }
    out.push_str("\nCompiled examples (up to 15):\n");
    let examples: Vec<_> = remaining
        .iter()
        .filter(|(_, s)| s.as_str() == "Compiled")
        .take(15)
        .collect();
    if examples.is_empty() {
        out.push_str("- None recorded.\n");
    }
    for (name, _) in examples {
        out.push_str(&format!("- {}\n", clean(&display_name(name))));
    }
    out.push_str("\n## Likely equivalent mutants (need a human's judgement)\n\nNoChange means the writer produced no diff; it is not proof of equivalence.\n");
    let mut equivalents = 0;
    for (task, vs) in &verdicts {
        let attempts = events
            .iter()
            .filter(|(_, e)| e.task == *task && e.event == "tirion_attempt")
            .count();
        if !vs.is_empty()
            && vs
                .iter()
                .all(|v| v.split(';').next().unwrap_or("").trim() == "NoChange")
            && (attempts == 0 || attempts == vs.len())
            && (!selected.contains(task) || terminal.contains(task))
            && !events.iter().any(|(_, e)| {
                e.task == *task
                    && ["failed", "task_failed", "judge_failed"].contains(&e.event.as_str())
            })
        {
            equivalents += 1;
            out.push_str(&format!(
                "- {} — {} NoChange verdict(s){}\n",
                task_display(task, &names),
                vs.len(),
                if attempts == 0 {
                    "; attempt count unavailable"
                } else {
                    ""
                }
            ));
        }
    }
    if equivalents == 0 {
        out.push_str("- None identifiable.\n");
    }
    out.push_str("\n## What needs a human (continued)\n");
    out.push_str("\nStuck or unfinished:\n");
    let shift_unfinished = events
        .iter()
        .rev()
        .find(|(_, e)| {
            e.task == "shift"
                && (e.event == "start" || e.event == "finished" || report_stats::stop_event(e))
        })
        .is_some_and(|(_, e)| e.event == "start");
    if shift_unfinished {
        out.push_str("- The latest shift start has no matching finish.\n");
    }
    let unfinished: Vec<_> = selected.difference(&terminal).collect();
    if unfinished.is_empty() && count("pause") == 0 && !shift_unfinished {
        out.push_str("- None recorded.\n");
    }
    for task in unfinished {
        out.push_str(&format!(
            "- {} — selected but no terminal event recorded.\n",
            task_display(task, &names)
        ));
    }
    for (_, e) in &events {
        if e.event == "pause" {
            out.push_str(&line(e, &names));
        }
    }
    out.push_str("\n## Failure details\n\n");
    let failures: Vec<_> = events
        .iter()
        .filter(|(_, e)| {
            [
                "failed",
                "judge_failed",
                "task_failed",
                "rejected",
                "llm_fallback",
                "budget_stop",
                "disk_stop",
                "stop",
            ]
            .contains(&e.event.as_str())
                || (e.event == "tirion_attempt"
                    && e.extra
                        .get("exit_classification")
                        .and_then(Value::as_str)
                        .is_some_and(|v| v != "success"))
                || (e.event == "omega_usage" && e.detail.contains("failed"))
                || (e.event == "verdict"
                    && (category(&e.detail).is_some() || e.detail.contains("review unavailable")))
        })
        .collect();
    if failures.is_empty() && malformed == 0 && bad_accepted == 0 && !probe_error {
        out.push_str("- No failures or rejections recorded.\n");
    }
    for (_, e) in failures {
        out.push_str(&line(e, &names));
    }
    if malformed > 0 {
        out.push_str(&format!(
            "- {malformed} malformed event lines could not be interpreted.\n"
        ));
    }
    if bad_accepted > 0 {
        out.push_str(&format!(
            "- {bad_accepted} malformed accepted lines could not be interpreted.\n"
        ));
    }
    if probe_error {
        out.push_str("- probe.json contains invalid or unrecognized data.\n");
    }
    out.push_str("\n## Cost and time\n\n");
    match (start, end) {
        (Some((a, _)), Some((b, _))) if b >= a && finished_shift => out.push_str(&format!(
            "- Total shift wall time: {} (first start to last finish; includes pauses).\n",
            report_stats::seconds(b - a)
        )),
        _ => out.push_str("- Total shift wall time: unknown (start or finish missing).\n"),
    }
    out.push_str("- Per-task elapsed wall time (includes any process downtime; not work time):\n");
    if selected.is_empty() {
        out.push_str("  - None recorded.\n");
    }
    for task in &selected {
        let begin = events
            .iter()
            .find(|(_, e)| e.task == *task && e.event == "selected")
            .map(|(t, _)| *t);
        let finish = events
            .iter()
            .rev()
            .find(|(_, e)| {
                e.task == *task
                    && ["accepted", "rejected", "task_failed"].contains(&e.event.as_str())
            })
            .map(|(t, _)| *t);
        let last = finish.or_else(|| {
            events
                .iter()
                .rev()
                .find(|(_, e)| e.task == *task)
                .map(|(t, _)| *t)
        });
        if let (Some(a), Some(b)) = (begin, last) {
            out.push_str(&format!(
                "  - {}: {}{}\n",
                task_display(task, &names),
                report_stats::seconds(b - a),
                if finish.is_none() {
                    " (incomplete)"
                } else {
                    ""
                }
            ));
        }
    }
    let attempts: Vec<_> = events
        .iter()
        .filter(|(_, e)| e.event == "tirion_attempt")
        .collect();
    let mut estimated = 0.0;
    let mut covered = 0.0;
    let mut billed = 0.0;
    let mut cost_missing = 0;
    for (_, e) in &attempts {
        let total = e.extra.get("estimated_usd_micros").and_then(Value::as_f64);
        let subscription = e
            .extra
            .get("subscription_covered_usd_micros")
            .and_then(Value::as_f64);
        if let Some(value) = total {
            estimated += value;
        }
        if let Some(value) = subscription {
            covered += value;
        }
        if let (Some(total), Some(subscription)) = (total, subscription) {
            billed += total - subscription;
        } else {
            cost_missing += 1;
        }
    }
    if attempts.is_empty() {
        out.push_str("- Tirion estimated USD: unavailable (no attempt usage recorded).\n");
    } else {
        out.push_str(&format!("- Tirion estimated USD: ${:.6} total, ${:.6} subscription-covered, ${:.6} estimated billed (difference for attempts with both values); {} attempt(s) missing a cost component; totals may be partial.\n", estimated / 1_000_000.0, covered / 1_000_000.0, billed / 1_000_000.0, cost_missing));
    }
    let omega: Vec<_> = events
        .iter()
        .filter(|(_, e)| e.event == "omega_usage")
        .collect();
    let mut tokens = 0.0;
    let mut omega_cost = 0.0;
    let mut missing_tokens = 0;
    let mut missing_cost = 0;
    let mut estimated_cost = false;
    for (_, e) in &omega {
        let usage = e.extra.get("usage");
        let total = usage
            .and_then(|u| u.get("totalTokens"))
            .and_then(Value::as_f64)
            .or_else(|| {
                let u = usage?;
                let input = u.get("inputTokens").and_then(Value::as_f64)?;
                let output = u.get("outputTokens").and_then(Value::as_f64)?;
                Some(
                    input
                        + output
                        + u.get("reasoningTokens")
                            .and_then(Value::as_f64)
                            .unwrap_or(0.0),
                )
            });
        if let Some(n) = total {
            tokens += n;
        } else {
            missing_tokens += 1;
        }
        if let Some(n) = e.extra.get("cost_usd").and_then(Value::as_f64) {
            if n == 0.0 && total.is_some_and(|t| t > 0.0) {
                missing_cost += 1;
            } else {
                omega_cost += n;
                estimated_cost |=
                    e.extra.get("cost_source").and_then(Value::as_str) == Some("estimate");
            }
        } else {
            missing_cost += 1;
        }
    }
    if omega.is_empty() {
        out.push_str("- Omega tokens and cost: unavailable (no usage recorded).\n");
    } else if missing_cost == omega.len() {
        out.push_str(&format!("- Omega: {:.0} tokens, cost not reported by the provider; {} call(s) missing tokens, {} missing cost.\n", tokens, missing_tokens, missing_cost));
    } else if estimated_cost {
        out.push_str(&format!("- Omega: {:.0} tokens, ~${:.6} (estimated; may include recorded costs); {} call(s) missing tokens, {} missing cost.\n", tokens, omega_cost, missing_tokens, missing_cost));
    } else {
        out.push_str(&format!("- Omega: {:.0} tokens, ${:.6} recorded cost; {} call(s) missing tokens, {} missing cost.\n", tokens, omega_cost, missing_tokens, missing_cost));
    }
    out.push_str("\n## Timeline\n\nProbe events are summarized in Mutants left.\n\n");
    for (_, e) in &events {
        if e.event != "probe"
            && (!["started", "finished"].contains(&e.event.as_str()) || e.task == "shift")
        {
            out.push_str(&line(e, &names));
        }
    }
    if events.is_empty() {
        out.push_str("- No valid events recorded.\n");
    }
    // Keep the detailed ledger intact in the appendix, while presenting decisions first.
    let (opening, ledger) = out.split_once("## Numbers\n").expect("numbers heading");
    let unfinished: Vec<_> = selected.difference(&terminal).collect();
    let review_rejections: Vec<_> = events
        .iter()
        .filter(|(_, e)| {
            e.event == "rejected"
                && (category(&e.detail) == Some("review flag")
                    || events.iter().any(|(_, prior)| {
                        prior.task == e.task
                            && prior.event == "verdict"
                            && prior.detail.contains("review flagged")
                    }))
        })
        .collect();
    let flagged_tasks: BTreeSet<_> = events
        .iter()
        .filter(|(_, e)| e.event == "verdict" && e.detail.contains("review flagged"))
        .map(|(_, e)| e.task.as_str())
        .collect();
    let fixed_tasks: BTreeSet<_> = accepted
        .iter()
        .filter(|v| {
            v.get("attempt").and_then(Value::as_u64) == Some(2)
                && field(v, &["review"]) == Some("passed")
                && field(v, &["key"])
                    .and_then(|k| k.strip_prefix("mutant:"))
                    .is_some_and(|id| {
                        events.iter().any(|(_, e)| {
                            e.task == id
                                && e.event == "verdict"
                                && e.detail.contains("review flagged")
                                && e.extra.get("attempt").and_then(Value::as_u64) == Some(1)
                        })
                    })
        })
        .filter_map(|v| field(v, &["key"]).and_then(|k| k.strip_prefix("mutant:")))
        .collect();
    let equivalent_text = out
        .split("## Likely equivalent mutants (need a human's judgement)\n\n")
        .nth(1)
        .and_then(|s| s.split("\n## What needs a human (continued)").next())
        .unwrap_or("");
    let mut human_items = Vec::new();
    if shift_unfinished {
        human_items.push(
            "Latest shift has no matching finish — check the run and resume or close it."
                .to_owned(),
        );
    }
    for task in unfinished {
        human_items.push(format!("{} — selected but no terminal event recorded; inspect the task and resume or resolve it.", task_display(task, &names)));
    }
    for (_, e) in &review_rejections {
        human_items.push(format!(
            "{} — rejected by review: {}; inspect the review feedback and revise the test.",
            if e.task == "shift" {
                clean(&e.task)
            } else {
                task_display(&e.task, &names)
            },
            review_text(&e.detail)
        ));
    }
    for line in equivalent_text
        .lines()
        .filter(|l| l.starts_with("- ") && !l.contains("None identifiable"))
    {
        human_items.push(format!(
            "{}; inspect the mutant and decide whether it is equivalent.",
            line.trim_start_matches("- ")
        ));
    }
    if let Some(decision) =
        report_stats::end_decision(end.filter(|_| finished_shift).map(|(_, e)| e))
    {
        human_items.push(decision.to_owned());
    }
    // Per-attempt permission evidence belongs in the details file, not in this list.
    // The gatekeeper's verdicts are a person's decision unless the crew was allowed to merge.
    let (sonar_body, sonar_items) = sonar_section(&events);
    human_items.extend(sonar_items);
    let needs = human_items.len();
    let verify_window = report_summary::verify_only_window(&events);
    let verify_identity = report_summary::verify_only_identity_matched(&events);
    let verification_text = report_summary::verification_line(&events);
    let permission_text = report_summary::permission_line(&events);
    let longest_text = report_summary::longest_attempt(&events, &names);
    let permission_rows = report_summary::permission_attempts(&events);
    let top_reason = reasons
        .iter()
        .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
        .map(|(r, n)| format!("{r}: {n} (reason counts can overlap)"))
        .unwrap_or_else(|| "none recorded".into());
    let tirion_summary = if attempts.is_empty() {
        "Tirion cost unavailable".to_owned()
    } else if cost_missing > 0 {
        format!(
            "Tirion ~${:.2} (partial; some costs not reported)",
            estimated / 1_000_000.0
        )
    } else if billed.abs() < 0.000001 {
        format!(
            "Tirion ~${:.2} (all covered by the subscription)",
            estimated / 1_000_000.0
        )
    } else {
        format!(
            "Tirion ~${:.2} (~${:.2} estimated billed)",
            estimated / 1_000_000.0,
            billed / 1_000_000.0
        )
    };
    let omega_summary = if omega.is_empty() {
        "Omega usage unavailable".to_owned()
    } else {
        let digits = format!("{tokens:.0}");
        let grouped = digits
            .chars()
            .rev()
            .enumerate()
            .fold(String::new(), |mut s, (i, ch)| {
                if i > 0 && i % 3 == 0 {
                    s.push(',');
                }
                s.push(ch);
                s
            })
            .chars()
            .rev()
            .collect::<String>();
        let token_text = if missing_tokens == omega.len() {
            "tokens not reported".to_owned()
        } else if missing_tokens > 0 {
            format!("{grouped} tokens (partial)")
        } else {
            format!("{grouped} tokens")
        };
        let cost_text = if missing_cost == omega.len() {
            "cost not reported by the provider".to_owned()
        } else if estimated_cost {
            format!(
                "~${omega_cost:.2} (estimated{})",
                if missing_cost > 0 { "; partial" } else { "" }
            )
        } else if missing_cost > 0 {
            format!("~${omega_cost:.2} recorded; partial")
        } else {
            format!("~${omega_cost:.2}")
        };
        format!("Omega {token_text} ({cost_text})")
    };
    let restarts = events
        .iter()
        .filter(|(_, e)| e.event == "resume" && e.task == "shift")
        .count();
    // Only a stage that finished before a resume and started again after it is a re-run.
    let rerun_list = report_summary::resume_reruns(&events, &names);
    let rerun_count = rerun_list.len();
    let mut human = opening.to_owned();
    let stats = report_stats::summarize(run, &events, &accepted, &names, baseline_missed);
    human.push_str(&stats.top);
    human.push_str("## At a glance\n\n");
    human.push_str(&format!(
        "- Killed / attempted: {} / {}.\n- Rejected: {}; top reason: {}.\n",
        killed.len(),
        selected.len(),
        count("rejected"),
        top_reason
    ));
    human.push_str(&format!(
        "- Review: {} test(s) flagged; {} fixed on the second try.\n",
        flagged_tasks.len(),
        fixed_tasks.len()
    ));
    let work = if rerun_count == 0 {
        "no re-run steps recorded".to_owned()
    } else {
        format!(
            "{rerun_count} step(s) re-run: {}",
            rerun_list
                .iter()
                .take(8)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    human.push_str(&format!(
        "- Money: {tirion_summary}, {omega_summary}\n- Recorded shift resumes: {restarts} ({work}).\n"
    ));
    if let Some(disk) = disk_line(&events) {
        human.push_str(&disk);
    }
    let accepted_display = if accepted_input.is_some() {
        accepted.len().to_string()
    } else {
        "an unknown number of".to_owned()
    };
    human.push_str(&format!(
        "- Needs you: {needs} item(s), plus {accepted_display} accepted test(s) to review.\n\n"
    ));
    let combined: Vec<_> = events
        .iter()
        .filter(|(_, e)| {
            matches!(
                e.event.as_str(),
                "combined_measured"
                    | "combined_measure_failed"
                    | "combined_failed"
                    | "combined_not_run"
                    | "combined_reverted"
                    | "combined_isolated"
                    | "combined_replay_skip"
                    | "flake_check"
            )
        })
        .collect();
    if !combined.is_empty() {
        if verify_window.is_some() {
            human.push_str("## Combined verification (verified after the shift)\n\n");
        } else {
            human.push_str("## Combined verification\n\n");
        }
        if let Some((start, finish)) = &verify_window {
            human.push_str(&format!("- Verification window: {start} → {finish}.\n"));
        }
        if let Some(identity) = verify_identity {
            human.push_str(&format!(
                "- Full configuration: {}.\n",
                if identity {
                    "matched"
                } else {
                    "differs (writer notes, models or limits are not used by verification)"
                }
            ));
        }
        for (_, event) in combined {
            let target = event
                .extra
                .get("target")
                .and_then(Value::as_str)
                .map(clean)
                .unwrap_or_else(|| "unknown".into());
            match event.event.as_str() {
                "combined_measured" => {
                    let before = event.extra.get("baseline_missed").and_then(Value::as_u64);
                    let after = event.extra.get("missed").and_then(Value::as_u64);
                    if let (Some(before), Some(after)) = (before, after) {
                        human.push_str(&format!(
                            "- {target}: measured surviving {before} → {after}."
                        ));
                        if let (Some(old), Some(new)) = (
                            event.extra.get("baseline_total").and_then(Value::as_u64),
                            event.extra.get("total").and_then(Value::as_u64),
                        ) {
                            if old != new {
                                human.push_str(&format!(" Mutant total changed from {old} to {new}; added tests must not change it."));
                            }
                        }
                        human.push('\n');
                    }
                }
                "flake_check" => {
                    let passes = event
                        .extra
                        .get("passes")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    let failed = event
                        .extra
                        .get("failed_tests")
                        .and_then(Value::as_array)
                        .map(|items| {
                            items
                                .iter()
                                .filter_map(Value::as_str)
                                .map(clean)
                                .collect::<Vec<_>>()
                                .join(", ")
                        })
                        .unwrap_or_default();
                    human.push_str(&format!(
                        "- {target}: {passes} flake-check passes; {}.\n",
                        if failed.is_empty() {
                            "no test failures recorded".to_owned()
                        } else {
                            format!("failed: {failed}")
                        }
                    ));
                }
                "combined_not_run" => human.push_str(&format!(
                    "- {target}: {} not run: {}.\n",
                    event
                        .extra
                        .get("step")
                        .and_then(Value::as_str)
                        .map(clean)
                        .unwrap_or_else(|| "step".into()),
                    clean(&event.detail)
                )),
                "combined_failed"
                | "combined_measure_failed"
                | "combined_reverted"
                | "combined_isolated"
                | "combined_replay_skip" => human.push_str(&format!(
                    "- {target}: {}: {}.\n",
                    match event.event.as_str() {
                        "combined_failed" => "combined check failed",
                        "combined_measure_failed" => "measurement failed",
                        "combined_isolated" => "commit isolated",
                        "combined_replay_skip" => "replay skipped a commit",
                        _ => "commit reverted",
                    },
                    clean(&event.detail)
                )),
                _ => {}
            }
        }
        human.push('\n');
    }
    if !sonar_body.is_empty() {
        human.push_str("## SonarQube on tonight's pull requests\n\n");
        human.push_str(&sonar_body);
        human.push('\n');
    }
    human.push_str(&stats.targets);
    human.push_str("## Tirion permissions\n\n");
    human.push_str(&format!("- {}.\n", permission_text));
    if permission_rows.is_empty() {
        human.push_str("- No writer attempts recorded.\n");
    }
    for row in &permission_rows {
        human.push_str(&format!(
            "- {} attempt {} ({}; session {}): auto-approved {}, denied {}, approval bypass {}, degraded sandbox {}; kinds: {}.\n",
            task_display(&row.task, &names),
            clean(&row.attempt),
            clean(&row.model),
            clean(&row.session),
            clean(&row.auto),
            clean(&row.denied),
            row.bypass,
            row.degraded,
            row.kinds
        ));
    }
    human.push('\n');
    human.push_str("## Start here — new tests to review\n\n");
    let mut ordered: Vec<_> = accepted.iter().collect();
    let strings = |v: &Value, key: &str| -> String {
        v.get(key)
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(clean)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "not recorded".into())
    };
    ordered.sort_by_key(|v| {
        (
            v.get("test_files")
                .and_then(Value::as_array)
                .is_none_or(|a| a.is_empty()),
            strings(v, "test_files"),
            field(v, &["mutant", "name"]).unwrap_or("").to_owned(),
        )
    });
    if ordered.is_empty() {
        human.push_str(if accepted_input.is_none() {
            "- Accepted records unavailable.\n"
        } else {
            "- No accepted tests recorded.\n"
        });
    }
    for v in ordered {
        let names_list = v
            .get("test_names")
            .and_then(Value::as_array)
            .map(|a| {
                let names: Vec<_> = a.iter().filter_map(Value::as_str).map(clean).collect();
                let mut shown = names.iter().take(6).cloned().collect::<Vec<_>>().join(", ");
                if names.len() > 6 {
                    shown.push_str(&format!(", +{} more", names.len() - 6));
                }
                shown
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "not recorded".into());
        let summary = field(v, &["summary"])
            .filter(|s| !s.trim().is_empty())
            .map(|s| clean(&short_summary(s)))
            .unwrap_or_else(|| names_list.clone());
        let stat = v
            .get("diff_stat")
            .map(|s| {
                format!(
                    "+{}/-{}",
                    s.get("added").and_then(Value::as_u64).unwrap_or(0),
                    s.get("removed").and_then(Value::as_u64).unwrap_or(0)
                )
            })
            .unwrap_or_else(|| "not recorded".into());
        let mutant = field(v, &["mutant", "name"]).unwrap_or("unknown");
        let id = field(v, &["task"])
            .or_else(|| field(v, &["key"]).and_then(|key| key.strip_prefix("mutant:")))
            .or_else(|| {
                let mut matching = names.iter().filter(|(_, name)| name.as_str() == mutant);
                let first = matching.next()?.0.as_str();
                matching.next().is_none().then_some(first)
            })
            .unwrap_or("unknown");
        human.push_str(&format!("### [{}] {}\n\n- Checks: {}\n- Files: {}; tests: {}\n- Diff: {}\n- Model: {}; attempt: {}\n", short_id(id), clean(&display_name(mutant)), summary, strings(v, "test_files"), names_list, stat, clean(field(v, &["model"]).unwrap_or("not recorded")), v.get("attempt").map(Value::to_string).unwrap_or_else(|| "not recorded".into())));
        for key in ["branch", "commit", "pr"] {
            if let Some(value) = field(v, &[key]) {
                let value = if key == "commit" {
                    value.chars().take(12).collect::<String>()
                } else {
                    value.to_owned()
                };
                human.push_str(&format!("- {key}: {}\n", clean(&value)));
            }
        }
        human.push('\n');
    }
    human.push_str("## Needs a human\n\n");
    if needs == 0 {
        human.push_str("- None identified.\n");
    }
    for item in &human_items {
        human.push_str(&format!("- {item}\n"));
    }
    let review_tasks: BTreeSet<_> = flagged_tasks
        .iter()
        .copied()
        .chain(review_rejections.iter().map(|(_, e)| e.task.as_str()))
        .collect();
    if !review_tasks.is_empty() {
        human.push_str("\n## Review feedback (including fixed attempts)\n\n");
    }
    for task in review_tasks {
        human.push_str(&format!(
            "- {} — {}.\n",
            task_display(task, &names),
            if fixed_tasks.contains(task) {
                "flagged, fixed on the second try"
            } else if review_rejections.iter().any(|(_, e)| e.task == task) {
                "test rejected by review"
            } else {
                "flagged by review; final outcome not recorded"
            }
        ));
        for (_, review) in events.iter().filter(|(_, review)| {
            review.task == task
                && review.event == "verdict"
                && review.detail.contains("review flagged")
        }) {
            let attempt = review
                .extra
                .get("attempt")
                .and_then(Value::as_u64)
                .map(|n| n.to_string())
                .unwrap_or_else(|| "unknown".into());
            let severity = review
                .extra
                .get("severity")
                .and_then(Value::as_str)
                .filter(|s| ["minor", "major"].contains(s))
                .unwrap_or("not recorded");
            let reasons = review
                .extra
                .get("reasons")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .take(3)
                        .filter_map(Value::as_str)
                        .map(review_text)
                        .collect::<Vec<_>>()
                        .join("; ")
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "not recorded".into());
            human.push_str(&format!(
                "  - Attempt {attempt}: severity {severity}; reasons: {reasons}.\n"
            ));
        }
    }
    human.push_str("\n## What went wrong (and what the crew did about it)\n\n");
    let mut groups = BTreeMap::<&str, (usize, &Event)>::new();
    for (_, e) in &events {
        let kind = if e.event == "resume" {
            Some("Resume after interruption")
        } else if e.event == "tirion_attempt"
            && e.extra
                .get("exit_classification")
                .and_then(Value::as_str)
                .is_some_and(|v| v != "success")
        {
            Some("Writer exited unsuccessfully; changes were still eligible for judging")
        } else if e.event == "llm_fallback" {
            Some("LLM fallback; the crew used a fallback brief or continued without review")
        } else if [
            "failed",
            "judge_failed",
            "task_failed",
            "rejected",
            "budget_stop",
            "disk_stop",
            "stop",
        ]
        .contains(&e.event.as_str())
        {
            Some(e.event.as_str())
        } else if e.event == "verdict" && category(&e.detail).is_some() {
            Some("Non-kill or review verdict; the crew retried or rejected as recorded")
        } else if e.event == "omega_usage" && e.detail.contains("failed") {
            Some("Omega call failed")
        } else {
            None
        };
        if let Some(kind) = kind {
            let entry = groups.entry(kind).or_insert((0, e));
            entry.0 += 1;
        }
    }
    if groups.is_empty() && malformed == 0 && bad_accepted == 0 && !probe_error {
        human.push_str("- No issues recorded.\n");
    }
    if malformed > 0 || bad_accepted > 0 || probe_error {
        human.push_str(&format!("- Incomplete input: {malformed} malformed event line(s), {bad_accepted} malformed accepted line(s); probe data {}. See appendix for details.\n", if probe_error { "invalid" } else { "valid or unavailable" }));
    }
    for (kind, (n, e)) in &groups {
        human.push_str(&format!(
            "- {} ({n}): example {} — {}.\n",
            clean(kind),
            if e.task == "shift" {
                clean(&e.task)
            } else {
                task_display(&e.task, &names)
            },
            clean(&e.detail)
        ));
    }
    human.push_str("\n## Appendix\n\n## Numbers\n");
    human.push_str(ledger);

    // The summary opens with when the shift ran and how long it worked without a gap.
    let clock = report_stats::milestones(&events);
    let mut summary = String::new();
    summary.push_str(&format!(
        "# Morning report\n\nRun: {run_id}\n\n{headline}\n\n"
    ));
    // A drill says so in the first lines, before any result.
    if let Some(drill) = drill_line(&events) {
        summary.push_str(&drill);
    }
    summary.push_str(&report_summary::when_lines(&clock));
    summary.push_str("## Verification, permissions and timing\n\n");
    let verify_label = match (verify_window.is_some(), verify_identity) {
        (true, Some(false)) => " (verified after the shift, with the crew's current code; the shift's full configuration differs (writer notes, models or limits are not used by verification))",
        (true, Some(true)) => " (verified after the shift, with the crew's current code; the shift's full configuration matched)",
        (true, None) => " (verified after the shift)",
        _ => "",
    };
    summary.push_str(&format!(
        "- End-of-shift verification{verify_label}: {verification_text}.\n"
    ));
    for reason in report_summary::unverified_reason_lines(&events) {
        summary.push_str(&format!("  {reason}\n"));
    }
    summary.push_str(&format!("- Permissions: {permission_text}.\n"));
    let unexpected_text = report_summary::unexpected_line(&events);
    if !unexpected_text.is_empty() {
        summary.push_str(&format!("  {unexpected_text}\n"));
    }
    summary.push_str(&format!("- {longest_text}.\n\n"));
    summary.push_str("## What was done\n\n");
    summary.push_str(&format!(
        "- Killed / attempted: {} / {}.\n- Accepted: {accepted_display}.\n- Rejected: {}; top reason: {top_reason}.\n",
        killed.len(),
        selected.len(),
        count("rejected")
    ));
    summary.push_str(&format!("- Recorded shift resumes: {restarts}.\n"));
    summary.push_str(&format!(
        "- Steps run again after a resume: {}.\n\n",
        if rerun_count == 0 {
            "none".to_owned()
        } else {
            format!(
                "{rerun_count} ({})",
                rerun_list
                    .iter()
                    .take(8)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }
    ));
    summary.push_str("## What was fixed\n\n");
    summary.push_str(&format!(
        "- Review: {} test(s) flagged; {} fixed on the second try.\n",
        flagged_tasks.len(),
        fixed_tasks.len()
    ));
    let verification = report_summary::verification_lines(&events);
    let reverted: usize = verification.iter().map(|line| line.reverted).sum();
    let isolated: usize = verification.iter().map(|line| line.isolated).sum();
    let replay_skips: usize = verification.iter().map(|line| line.replay_skips).sum();
    if reverted + isolated + replay_skips > 0 {
        summary.push_str(&format!(
            "- End-of-shift rework: {reverted} reverted, {isolated} isolated, {replay_skips} replay skip(s).\n"
        ));
    } else {
        summary.push_str("- End-of-shift rework: none recorded.\n");
    }
    let sonar_events = events
        .iter()
        .filter(|(_, e)| e.event == "sonar_gate")
        .count();
    // A merge is the crew's own decision, so the summary names the pull request and its gate.
    let merged = report_summary::sonar_merge_line(&events);
    let merged_text = if merged.is_empty() {
        String::new()
    } else {
        format!("; {merged}")
    };
    if sonar_events > 0 {
        let ready = events
            .iter()
            .filter(|(_, e)| {
                e.event == "sonar_gate"
                    && matches!(
                        e.extra.get("result").and_then(Value::as_str),
                        Some("ready" | "merged")
                    )
            })
            .count();
        let human_needed = events
            .iter()
            .filter(|(_, e)| {
                e.event == "sonar_gate"
                    && matches!(
                        e.extra.get("result").and_then(Value::as_str),
                        Some("needs_human" | "not_analyzed" | "unavailable" | "drill_missed")
                    )
            })
            .count();
        summary.push_str(&format!(
            "- SonarQube: {ready} ready, {human_needed} need a person ({sonar_events} gate read(s)){merged_text}.\n"
        ));
        if let Some(drill) = drill_missed_line(&events).or_else(|| drill_sonar_line(&events)) {
            summary.push_str(&drill);
        }
    }
    summary.push('\n');
    summary.push_str("## What went wrong\n\n");
    let mut issue_lines = 0;
    for (kind, (n, e)) in &groups {
        if issue_lines >= 5 {
            break;
        }
        summary.push_str(&format!("- {kind} ({n}): example {}.\n", clean(&e.detail)));
        issue_lines += 1;
    }
    if malformed > 0 || bad_accepted > 0 || probe_error {
        summary.push_str(&format!(
            "- Incomplete input: {malformed} malformed event line(s), {bad_accepted} malformed accepted line(s).\n"
        ));
        issue_lines += 1;
    }
    if issue_lines == 0 {
        summary.push_str("- No issues recorded.\n");
    }
    summary.push('\n');
    summary.push_str("## Money\n\n");
    summary.push_str(&format!("- {tirion_summary}; {omega_summary}.\n"));
    if let Some(disk) = disk_line(&events) {
        summary.push_str(&disk);
    }
    summary.push('\n');
    summary.push_str("## Needs you\n\n");
    summary.push_str(&format!(
        "- {needs} item(s), plus {accepted_display} accepted test(s) to review.\n"
    ));
    if !accepted.is_empty() {
        summary.push_str(&format!(
            "- {}\n",
            report_summary::accepted_by_file(&accepted, &fixed_tasks)
        ));
    }
    if needs == 0 {
        summary.push_str("- None identified.\n");
    }
    for item in human_items.iter().take(5) {
        let mut short: String = item.chars().take(180).collect();
        if item.chars().count() > 180 {
            short.push('…');
        }
        summary.push_str(&format!("- {short}\n"));
    }
    if needs > 5 {
        summary.push_str(&format!(
            "- {} more item(s) in the details file.\n",
            needs - 5
        ));
    }

    let users = [std::env::var("USER").ok(), std::env::var("LOGNAME").ok()]
        .into_iter()
        .flatten();
    Ok(Report {
        summary: redact(&summary, users.clone()),
        details: redact(&human, users),
    })
}

fn redact(text: &str, users: impl IntoIterator<Item = String>) -> String {
    static HOMES: OnceLock<Regex> = OnceLock::new();
    let homes = HOMES.get_or_init(|| {
        Regex::new(r#"(?i)/Users/[^/\s"'\\]+|/home/[^/\s"'\\]+|[A-Z]:\\Users\\[^\\\s"']+"#).unwrap()
    });
    let mut result = homes.replace_all(text, "~").into_owned();
    // The macOS per-user temporary root. A stored command shape may be cut at 48 characters,
    // so every component is optional and the last one may be incomplete.
    static TEMP_ROOTS: OnceLock<Regex> = OnceLock::new();
    let temp = TEMP_ROOTS.get_or_init(|| {
        Regex::new(r#"(?:/private)?/var/folders(?:/[^/\s"']*)?(?:/[^\s"'/]*)?"#).unwrap()
    });
    result = temp.replace_all(&result, "<tmp>").into_owned();
    for user in users {
        if !user.is_empty() {
            let pattern = format!(r"\b{}\b", regex::escape(&user));
            if let Ok(re) = Regex::new(&pattern) {
                result = re.replace_all(&result, "<user>").into_owned();
            }
        }
    }
    result
}

/// The report's redaction of home paths, user names and the temporary root, for files already
/// written: `ns redact` applies it again to logs and records copied into the repository.
pub fn redact_text(text: &str) -> String {
    let users = [std::env::var("USER").ok(), std::env::var("LOGNAME").ok()]
        .into_iter()
        .flatten();
    redact(text, users)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_and_task_ids_are_visible_in_each_section() {
        let dir = tempfile::tempdir().unwrap();
        let run = dir.path().join("example-run");
        fs::create_dir(&run).unwrap();
        fs::write(run.join("events.jsonl"), concat!(
            "{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"start\",\"detail\":\"\"}\n",
            "{\"time\":\"2025-01-01T00:00:01Z\",\"agent\":\"s\",\"task\":\"5586e1ecf8abcdef\",\"event\":\"selected\",\"detail\":\"\",\"mutant\":\"src/cli.rs:898 — mutant\"}\n",
            "{\"time\":\"2025-01-01T00:00:02Z\",\"agent\":\"v\",\"task\":\"5586e1ecf8abcdef\",\"event\":\"verdict\",\"detail\":\"review flagged\"}\n",
            "{\"time\":\"2025-01-01T00:00:03Z\",\"agent\":\"i\",\"task\":\"5586e1ecf8abcdef\",\"event\":\"rejected\",\"detail\":\"review flagged\"}\n"
        )).unwrap();
        fs::write(
            run.join("accepted.jsonl"),
            "{\"key\":\"mutant:5586e1ecf8abcdef\",\"mutant\":\"src/cli.rs:898 — mutant\"}\n",
        )
        .unwrap();
        let report = generate(&run, None).unwrap();
        assert!(report.starts_with("# Morning report\n\nRun: example-run\n"));
        for heading in [
            "## Start here",
            "## Needs a human",
            "## Review feedback",
            "## What went wrong (",
            "## Cost and time",
            "## Failure details",
        ] {
            let section = report
                .split_once(heading)
                .unwrap()
                .1
                .split("\n## ")
                .next()
                .unwrap();
            assert!(
                section.contains("[5586e1ecf8] src/cli.rs:898 — mutant"),
                "missing ID in {heading}: {section}"
            );
        }
        assert_eq!(report.matches("## What went wrong").count(), 1);
    }

    #[test]
    fn tirion_permission_approvals_need_a_human() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("events.jsonl"), concat!(
            "{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"start\",\"detail\":\"\",\"permission_mode\":\"allow-and-record\",\"shell_sandbox\":null}\n",
            "{\"time\":\"2025-01-01T00:00:01Z\",\"agent\":\"s\",\"task\":\"abc\",\"mutant\":\"src/a.rs:1:1: change\",\"event\":\"selected\",\"detail\":\"\"}\n",
            "{\"time\":\"2025-01-01T00:00:02Z\",\"agent\":\"w\",\"task\":\"abc\",\"event\":\"tirion_attempt\",\"detail\":\"attempt 1\",\"attempt\":1,\"auto_approved\":1,\"approval_bypass\":true,\"sandbox_degraded\":false,\"permission_denied\":0,\"session_id\":\"session-123\"}\n",
            "{\"time\":\"2025-01-01T00:00:03Z\",\"agent\":\"w\",\"task\":\"abc\",\"event\":\"tirion_attempt\",\"detail\":\"attempt 2\",\"attempt\":2,\"auto_approved\":0,\"approval_bypass\":false,\"sandbox_degraded\":true,\"session_id\":\"session-456\"}\n",
            "{\"time\":\"2025-01-01T00:00:04Z\",\"agent\":\"w\",\"task\":\"def\",\"event\":\"tirion_attempt\",\"detail\":\"attempt 1\",\"attempt\":1,\"auto_approved\":0,\"approval_bypass\":false,\"sandbox_degraded\":false,\"session_id\":\"session-789\"}\n",
            "{\"time\":\"2025-01-01T00:00:05Z\",\"agent\":\"w\",\"task\":\"abc\",\"event\":\"permission_kind\",\"detail\":\"shell cargo test\",\"attempt\":1,\"capability\":\"shell\",\"shape\":\"cargo test\",\"count\":1,\"expected\":true}\n",
            "{\"time\":\"2025-01-01T00:00:06Z\",\"agent\":\"w\",\"task\":\"abc\",\"event\":\"permission_kind\",\"detail\":\"shell mktemp /tmp/fdprobe\",\"attempt\":2,\"capability\":\"shell\",\"shape\":\"mktemp /tmp/fdprobe\",\"count\":2}\n"
        )).unwrap();
        let report = generate_report(dir.path(), None).unwrap();
        assert!(
            report.summary.contains(
                "Permissions: 1 request(s) allowed without a person in 1 of 3 attempt(s)"
            ),
            "{}",
            report.summary
        );
        assert!(
            report
                .summary
                .contains("by kind: shell: mktemp ×2, cargo ×1"),
            "{}",
            report.summary
        );
        assert!(
            report.summary.contains("1 of 2 group(s) were unexpected"),
            "{}",
            report.summary
        );
        assert!(
            report.summary.contains("Unexpected means a capability or path the crew does not expect a test-writing task to need"),
            "{}",
            report.summary
        );
        assert!(
            report
                .summary
                .contains("approval bypass in session session-123"),
            "{}",
            report.summary
        );
        assert!(
            report
                .summary
                .contains("degraded sandbox in session session-456"),
            "{}",
            report.summary
        );
        let details = report.details;
        let permissions = details
            .split_once("## Tirion permissions\n")
            .unwrap()
            .1
            .split("\n## ")
            .next()
            .unwrap();
        for session in ["session-123", "session-456", "session-789"] {
            assert!(permissions.contains(session), "{permissions}");
        }
        let human = details
            .split_once("## Needs a human\n")
            .unwrap()
            .1
            .split("\n## ")
            .next()
            .unwrap();
        assert!(!human.contains("session-123"), "{human}");
    }

    #[test]
    fn summary_counts_refused_requests_by_kind() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("events.jsonl"), concat!(
            "{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"start\",\"detail\":\"\",\"permission_mode\":\"allow-expected\",\"shell_sandbox\":null}\n",
            "{\"time\":\"2025-01-01T00:00:01Z\",\"agent\":\"s\",\"task\":\"abc\",\"event\":\"selected\",\"detail\":\"\"}\n",
            "{\"time\":\"2025-01-01T00:00:02Z\",\"agent\":\"w\",\"task\":\"abc\",\"event\":\"tirion_attempt\",\"detail\":\"attempt 1\",\"attempt\":1,\"auto_approved\":2,\"permission_denied\":1,\"approval_bypass\":false,\"sandbox_degraded\":false,\"session_id\":\"session-a\"}\n",
            "{\"time\":\"2025-01-01T00:00:03Z\",\"agent\":\"w\",\"task\":\"abc\",\"event\":\"permission_kind\",\"detail\":\"destructive cargo test\",\"attempt\":1,\"capability\":\"destructive\",\"shape\":\"cargo test\",\"count\":2}\n",
            "{\"time\":\"2025-01-01T00:00:04Z\",\"agent\":\"w\",\"task\":\"abc\",\"event\":\"permission_refused\",\"detail\":\"refused\",\"attempt\":1,\"capability\":\"destructive\",\"shape\":\"rm -f /tmp/mut.txt\",\"count\":1,\"refused\":true,\"reason\":\"unexpected destructive request names an absolute path outside the attempt's copy\",\"session_id\":\"session-a\"}\n"
        )).unwrap();
        let report = generate_report(dir.path(), None).unwrap();
        assert!(
            report.summary.contains("refused 1 (destructive 1)"),
            "{}",
            report.summary
        );
        // The mode the run's start event names is reported in the details file's timing section;
        // the summary carries the permission counts.
        assert!(
            report
                .details
                .contains("- Tirion permission mode: allow-expected; shell sandbox: not set"),
            "{}",
            report.details
        );
        let permissions = report
            .details
            .split_once("## Tirion permissions\n")
            .unwrap()
            .1
            .split("\n## ")
            .next()
            .unwrap();
        assert!(
            permissions.contains("refused destructive 'rm -f /tmp/mut.txt' x1"),
            "{permissions}"
        );
    }

    #[test]
    fn summary_expected_kinds_stay_inside_the_attempt() {
        let dir = tempfile::tempdir().unwrap();
        let mut events = String::new();
        events.push_str("{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"start\",\"detail\":\"new run\"}\n");
        events.push_str("{\"time\":\"2025-01-01T00:00:01Z\",\"agent\":\"w\",\"task\":\"abc\",\"event\":\"tirion_attempt\",\"detail\":\"attempt 1\",\"attempt\":1,\"model\":\"m\",\"auto_approved\":5,\"permission_denied\":0,\"approval_bypass\":false,\"sandbox_degraded\":false,\"session_id\":\"session-1\",\"wall_seconds\":60,\"exit_classification\":\"success\"}\n");
        let kinds = [
            ("destructive", "rm -rf target/test-tmp-abc", 2),
            ("destructive", "rm -rf $TMPDIR/probe", 1),
            ("shell", "mktemp", 1),
            ("destructive", "mkdir -p /tmp/fdcheck10e", 1),
        ];
        for (capability, shape, count) in kinds {
            events.push_str(&format!(
                "{{\"time\":\"2025-01-01T00:00:02Z\",\"agent\":\"w\",\"task\":\"abc\",\"event\":\"permission_kind\",\"detail\":\"{capability}\",\"attempt\":1,\"capability\":\"{capability}\",\"shape\":\"{shape}\",\"count\":{count}}}\n"
            ));
        }
        fs::write(dir.path().join("events.jsonl"), events).unwrap();
        let report = generate_report(dir.path(), None).unwrap();
        // Deleting inside the task copy or its own TMPDIR is what writing a test needs; a
        // command that reaches into the shared /tmp is what the report flags.
        assert!(
            report.summary.contains("1 of 3 group(s) were unexpected"),
            "{}",
            report.summary
        );
        assert!(
            report
                .details
                .contains("destructive 'rm -rf target/test-tmp-abc' x2"),
            "{}",
            report.details
        );
        assert!(
            report
                .details
                .contains("unexpected destructive 'mkdir -p /tmp/fdcheck10e' x1"),
            "{}",
            report.details
        );
    }

    #[test]
    fn night1218_summary_is_one_page_and_groups_permissions() {
        let dir = tempfile::tempdir().unwrap();
        let mut events = String::new();
        events.push_str("{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"start\",\"detail\":\"\"}\n");
        events.push_str("{\"time\":\"2025-01-01T00:00:01Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"verify_only\",\"detail\":\"started\",\"phase\":\"start\",\"started_at\":\"2025-01-01 00:00:01 UTC\",\"identity_matched\":false}\n");
        for target in ["fd", "xh"] {
            events.push_str(&format!(
                "{{\"time\":\"2025-01-01T00:00:02Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"combined_checked\",\"detail\":\"combined suite passed\",\"target\":\"{target}\",\"verify_only\":true}}\n"
            ));
            events.push_str(&format!(
                "{{\"time\":\"2025-01-01T00:00:03Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"combined_measured\",\"detail\":\"combined measurement completed\",\"target\":\"{target}\",\"verify_only\":true,\"baseline_missed\":440,\"missed\":300,\"baseline_total\":500,\"total\":500}}\n"
            ));
            events.push_str(&format!(
                "{{\"time\":\"2025-01-01T00:00:04Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"flake_check\",\"detail\":\"repeated combined suite\",\"target\":\"{target}\",\"verify_only\":true,\"passes\":20,\"failed_tests\":[]}}\n"
            ));
        }
        events.push_str("{\"time\":\"2025-01-01T00:00:05Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"verify_only\",\"detail\":\"finished\",\"phase\":\"finished\"}\n");
        events.push_str("{\"time\":\"2025-01-01T00:00:06Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"finished\",\"detail\":\"done\",\"ended_by\":\"list\",\"tasks\":\"87\"}\n");
        for i in 0..104u64 {
            let auto = if i < 55 { 7 } else { 6 };
            events.push_str(&format!(
                "{{\"time\":\"2025-01-01T00:00:07Z\",\"agent\":\"w\",\"task\":\"task-{i}\",\"event\":\"tirion_attempt\",\"detail\":\"attempt 1\",\"attempt\":1,\"model\":\"m\",\"auto_approved\":{auto},\"permission_denied\":0,\"approval_bypass\":false,\"sandbox_degraded\":false,\"session_id\":\"session-{i}\",\"wall_seconds\":60,\"exit_classification\":\"success\"}}\n"
            ));
            let cargo = if i < 2 { auto - 1 } else { auto };
            events.push_str(&format!(
                "{{\"time\":\"2025-01-01T00:00:08Z\",\"agent\":\"w\",\"task\":\"task-{i}\",\"event\":\"permission_kind\",\"detail\":\"cargo test\",\"attempt\":1,\"capability\":\"shell\",\"shape\":\"cargo test\",\"count\":{cargo}}}\n"
            ));
            if i < 2 {
                events.push_str(&format!(
                    "{{\"time\":\"2025-01-01T00:00:09Z\",\"agent\":\"w\",\"task\":\"task-{i}\",\"event\":\"permission_kind\",\"detail\":\"chgrp /tmp/crew\",\"attempt\":1,\"capability\":\"shell\",\"shape\":\"chgrp /tmp/crew\",\"count\":1}}\n"
                ));
            }
        }
        fs::write(dir.path().join("events.jsonl"), events).unwrap();
        let report = generate_report(dir.path(), None).unwrap();
        assert!(
            report.summary.lines().count() <= 60,
            "summary has {} lines:\n{}",
            report.summary.lines().count(),
            report.summary
        );
        assert!(report.summary.contains(
            "End-of-shift verification (verified after the shift, with the crew's current code; the shift's full configuration differs (writer notes, models or limits are not used by verification)): fd: check passed, measurement 440 → 300, flake 20 pass(es) [verify-only re-run: check, measurement, flake]; xh: check passed, measurement 440 → 300, flake 20 pass(es) [verify-only re-run: check, measurement, flake]"
        ), "{}", report.summary);
        assert!(
            report
                .summary
                .contains("679 request(s) allowed without a person in 104 of 104 attempt(s)"),
            "{}",
            report.summary
        );
        assert!(
            report
                .summary
                .contains("by kind: shell: cargo ×677, chgrp ×2"),
            "{}",
            report.summary
        );
        assert!(
            report.summary.contains("1 of 2 group(s) were unexpected"),
            "{}",
            report.summary
        );
        assert!(report.summary.contains("## Money"), "{}", report.summary);
        assert!(
            report.summary.contains("## Needs you"),
            "{}",
            report.summary
        );
        assert!(report
            .details
            .contains("## Combined verification (verified after the shift)"));
        assert!(report
            .details
            .contains("Verification window: 2025-01-01 00:00:01 UTC"));
        assert!(report.details.contains(
            "Full configuration: differs (writer notes, models or limits are not used by verification)."
        ));
        assert_eq!(
            report.details.matches("session session-").count(),
            104,
            "the details file has one permission line per attempt"
        );
    }

    #[test]
    fn accepted_tests_are_summarised_by_file_for_review() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("events.jsonl"),
            concat!(
                "{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"start\",\"detail\":\"start\"}\n",
                "{\"time\":\"2025-01-01T00:01:00Z\",\"agent\":\"v\",\"task\":\"aaa\",\"event\":\"verdict\",\"detail\":\"Killed; review flagged\",\"attempt\":1}\n",
                "{\"time\":\"2025-01-01T00:02:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"finished\",\"detail\":\"done\"}\n",
            ),
        )
        .unwrap();
        fs::write(
            dir.path().join("accepted.jsonl"),
            concat!(
                "{\"key\":\"mutant:aaa\",\"mutant\":\"src/a.rs:1 — mutant\",\"attempt\":2,\"review\":\"passed\",\"test_files\":[\"src/a.rs\"]}\n",
                "{\"key\":\"mutant:bbb\",\"mutant\":\"src/a.rs:2 — mutant\",\"attempt\":1,\"review\":\"passed\",\"test_files\":[\"src/a.rs\",\"tests/t.rs\"]}\n",
                "{\"key\":\"mutant:ccc\",\"mutant\":\"tests/t.rs:3 — mutant\",\"attempt\":1,\"review\":\"passed\",\"test_files\":[\"tests/t.rs\"]}\n",
            ),
        )
        .unwrap();
        let report = generate_report(dir.path(), None).unwrap();
        let needs = report.summary.split_once("## Needs you\n").unwrap().1;
        assert!(
            needs.contains(
                "- Accepted by file (a test that touched two files counts in both): src/a.rs ×2, tests/t.rs ×2; flagged once before passing: src/a.rs; the per-test list is in the details file.\n"
            ),
            "{needs}"
        );
        // The per-test list stays in the details file.
        assert!(!report.summary.contains("src/a.rs:1"), "{}", report.summary);
        assert!(
            report.details.contains("[aaa] src/a.rs:1 — mutant"),
            "{}",
            report.details
        );
    }

    #[test]
    fn summary_opens_with_the_run_clock() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("events.jsonl"), concat!(
            "{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"start\",\"detail\":\"new run\"}\n",
            "{\"time\":\"2025-01-01T00:00:10Z\",\"agent\":\"s\",\"task\":\"m1\",\"event\":\"selected\",\"detail\":\"compiled\"}\n",
            "{\"time\":\"2025-01-01T01:00:00Z\",\"agent\":\"v\",\"task\":\"m1\",\"event\":\"verdict\",\"detail\":\"Killed; review passed\"}\n",
            "{\"time\":\"2025-01-01T01:00:05Z\",\"agent\":\"s\",\"task\":\"m2\",\"event\":\"selected\",\"detail\":\"compiled\"}\n",
            "{\"time\":\"2025-01-01T02:00:00Z\",\"agent\":\"v\",\"task\":\"m2\",\"event\":\"verdict\",\"detail\":\"Killed; review passed\"}\n",
            "{\"time\":\"2025-01-01T02:00:01Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"finished\",\"detail\":\"done\",\"ended_by\":\"list\"}\n"
        )).unwrap();
        let report = generate_report(dir.path(), None).unwrap();
        let when = report
            .summary
            .split_once("## When\n\n")
            .expect("the summary opens with when the run happened")
            .1;
        assert!(
            when.contains("- Started: 2025-01-01 00:00:00.000 UTC+00:00; ended: 2025-01-01 02:00:01.000 UTC+00:00.\n"),
            "{}",
            report.summary
        );
        assert!(
            when.contains(
                "- Longest continuous work: 1 h 59 min 50 s (2025-01-01 00:00:10.000 UTC+00:00 to 2025-01-01 02:00:00.000 UTC+00:00)."
            ),
            "{}",
            report.summary
        );
        assert!(
            report.summary.find("## When").unwrap()
                < report
                    .summary
                    .find("## Verification, permissions and timing")
                    .unwrap(),
            "the clock comes before the fix list:\n{}",
            report.summary
        );
    }

    #[test]
    fn summary_names_the_unexpected_permission_groups() {
        let dir = tempfile::tempdir().unwrap();
        let mut events = String::new();
        events.push_str("{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"start\",\"detail\":\"new run\"}\n");
        events.push_str("{\"time\":\"2025-01-01T00:00:01Z\",\"agent\":\"w\",\"task\":\"abc\",\"event\":\"tirion_attempt\",\"detail\":\"attempt 1\",\"attempt\":1,\"model\":\"m\",\"auto_approved\":7,\"permission_denied\":0,\"approval_bypass\":false,\"sandbox_degraded\":false,\"session_id\":\"session-1\",\"wall_seconds\":60,\"exit_classification\":\"success\"}\n");
        let kinds = [
            ("destructive", "rm -rf target/test-tmp-abc", 3),
            (
                "destructive",
                "rm -rf /tmp/fdprobe; mkdir -p target/probe",
                2,
            ),
            ("destructive", "mkdir -p /tmp/fdcheck10e/root", 1),
            ("shell", "mktemp", 1),
        ];
        for (capability, shape, count) in kinds {
            events.push_str(&format!(
                "{{\"time\":\"2025-01-01T00:00:02Z\",\"agent\":\"w\",\"task\":\"abc\",\"event\":\"permission_kind\",\"detail\":\"{capability}\",\"attempt\":1,\"capability\":\"{capability}\",\"shape\":\"{shape}\",\"count\":{count}}}\n"
            ));
        }
        fs::write(dir.path().join("events.jsonl"), events).unwrap();
        let report = generate_report(dir.path(), None).unwrap();
        // Three groups this time: rm mixes an expected and an unexpected command, so the
        // summary names the unexpected requests rather than the whole group.
        assert!(
            report.summary.contains("2 of 3 group(s) were unexpected"),
            "{}",
            report.summary
        );
        assert!(
            report.summary.contains("destructive rm 2 of 5 request(s)"),
            "{}",
            report.summary
        );
        assert!(
            report
                .summary
                .contains("destructive mkdir 1 of 1 request(s)"),
            "{}",
            report.summary
        );
        assert!(
            !report.summary.contains("shell mktemp 1 of 1 request(s)"),
            "an expected kind is not named as unexpected:\n{}",
            report.summary
        );
    }

    #[test]
    fn summary_says_why_a_target_had_no_combined_branch() {
        let dir = tempfile::tempdir().unwrap();
        let mut events = String::new();
        events.push_str("{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"start\",\"detail\":\"new run\"}\n");
        events.push_str("{\"time\":\"2025-01-01T00:00:01Z\",\"agent\":\"s\",\"task\":\"discovery\",\"event\":\"target_discovery\",\"detail\":\"xh: 195 surviving, 144 compiled, 50 not compiled\",\"target\":\"xh\",\"surviving\":195,\"compiled\":144,\"not_compiled\":50}\n");
        events.push_str("{\"time\":\"2025-01-01T00:00:02Z\",\"agent\":\"s\",\"task\":\"abc\",\"event\":\"selected\",\"detail\":\"compiled survivor considered\",\"target\":\"fd\"}\n");
        events.push_str("{\"time\":\"2025-01-01T00:00:03Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"combined_measured\",\"detail\":\"combined measurement completed\",\"target\":\"fd\",\"baseline_missed\":99,\"missed\":77}\n");
        events.push_str("{\"time\":\"2025-01-01T00:00:04Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"combined_not_run\",\"detail\":\"no combined branch\",\"target\":\"xh\",\"step\":\"check\",\"reason\":\"no combined branch\"}\n");
        events.push_str("{\"time\":\"2025-01-01T00:00:05Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"finished\",\"detail\":\"processed 14 compiled tasks\",\"ended_by\":\"max_tasks\",\"tasks\":14}\n");
        fs::write(dir.path().join("events.jsonl"), events).unwrap();
        let report = generate_report(dir.path(), None).unwrap();
        assert!(
            report.summary.contains(
                "- xh: no combined branch existed: no xh task was attempted before the run ended (max_tasks, after 14 task(s)); discovery found 144 compiled xh survivor(s) and none was selected, so the check, measurement and flake check had nothing to run."
            ),
            "{}",
            report.summary
        );
        // A target that did run tasks keeps the report's own wording and gains no reason line.
        assert!(
            !report.summary.contains("- fd: no combined branch existed"),
            "{}",
            report.summary
        );
    }

    #[test]
    fn summary_permission_line_names_capabilities_and_programs() {
        let dir = tempfile::tempdir().unwrap();
        let mut events = String::new();
        events.push_str("{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"start\",\"detail\":\"new run\"}\n");
        events.push_str("{\"time\":\"2025-01-01T00:00:01Z\",\"agent\":\"w\",\"task\":\"abc\",\"event\":\"tirion_attempt\",\"detail\":\"attempt 1\",\"attempt\":1,\"model\":\"m\",\"auto_approved\":13,\"permission_denied\":0,\"approval_bypass\":false,\"sandbox_degraded\":false,\"session_id\":\"session-1\",\"wall_seconds\":60,\"exit_classification\":\"success\"}\n");
        let kinds = [
            (
                "destructive",
                "rm -rf /private/var/folders/zz/abcdefghijklmnopqrstuvwxyz0000gn/T; mkdir -p target/b",
                1,
            ),
            ("destructive", "rm -f /private/tmp/c 2>&1", 1),
            (
                "destructive",
                "T=$(mktemp -d /private/var/folders/zz/abcdefghij",
                1,
            ),
            ("destructive", "root=$TMPDIR/x; export TMPDIR=$", 1),
            ("shell", "cargo test", 5),
            ("shell", "mktemp", 2),
            ("shell", "stat", 1),
        ];
        for (capability, shape, count) in kinds {
            events.push_str(&format!(
                "{{\"time\":\"2025-01-01T00:00:02Z\",\"agent\":\"w\",\"task\":\"abc\",\"event\":\"permission_kind\",\"detail\":\"{capability}\",\"attempt\":1,\"capability\":\"{capability}\",\"shape\":\"{shape}\",\"count\":{count}}}\n"
            ));
        }
        fs::write(dir.path().join("events.jsonl"), events).unwrap();
        let report = generate_report(dir.path(), None).unwrap();
        assert!(
            report.summary.contains(
                "by kind: shell: cargo ×5, mktemp ×2, stat ×1; destructive: rm ×2, mktemp ×1, unknown ×1"
            ),
            "{}",
            report.summary
        );
        assert!(
            !report.summary.contains("more group(s)"),
            "{} groups fit on the summary:\n{}",
            6,
            report.summary
        );
        // Only the shared /private/tmp row is unexpected: a path under the temporary root or
        // inside the task copy is part of writing a test.
        assert!(
            report.summary.contains("1 of 6 group(s) were unexpected"),
            "{}",
            report.summary
        );
        // Raw command prefixes stay in the details file, one line per attempt.
        assert!(
            report
                .details
                .contains("destructive 'rm -rf <tmp>/T; mkdir -p target/b' x1"),
            "{}",
            report.details
        );
    }

    #[test]
    fn night1218_permission_runs_without_kind_rows_say_not_recorded() {
        let dir = tempfile::tempdir().unwrap();
        // night1218 recorded the per-attempt count but no per-kind rows, so the summary must
        // say the groups were not recorded instead of printing an empty list.
        let mut events = String::new();
        events.push_str("{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"start\",\"detail\":\"\"}\n");
        for (index, auto) in [9, 3, 0].into_iter().enumerate() {
            events.push_str(&format!(
                "{{\"time\":\"2025-01-01T00:00:0{}Z\",\"agent\":\"w\",\"task\":\"task-{index}\",\"event\":\"tirion_attempt\",\"detail\":\"attempt 1\",\"attempt\":1,\"model\":\"m\",\"auto_approved\":{auto},\"permission_denied\":0,\"approval_bypass\":false,\"sandbox_degraded\":false,\"session_id\":\"session-{index}\",\"wall_seconds\":60,\"exit_classification\":\"success\"}}\n",
                index + 1
            ));
        }
        events.push_str("{\"time\":\"2025-01-01T00:00:09Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"finished\",\"detail\":\"\",\"ended_by\":\"list\",\"tasks\":0}\n");
        fs::write(dir.path().join("events.jsonl"), events).unwrap();
        let report = generate_report(dir.path(), None).unwrap();
        assert!(
            report.summary.contains(
                "12 request(s) allowed without a person in 2 of 3 attempt(s); groups not recorded for this run;"
            ),
            "{}",
            report.summary
        );
        assert!(!report.summary.contains("groups: ;"), "{}", report.summary);
    }

    #[test]
    fn disk_freed_names_the_volume_change_when_the_crew_did_not_measure_its_own_removals() {
        let fresh = tempfile::tempdir().unwrap();
        fs::write(fresh.path().join("events.jsonl"), concat!(
            "{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"start\",\"detail\":\"\"}\n",
            "{\"time\":\"2025-01-01T00:00:01Z\",\"agent\":\"supervisor\",\"task\":\"a\",\"event\":\"cleanup\",\"detail\":\"removed terminal task copies\",\"removed_bytes\":2000000000,\"freed_bytes\":40000000000,\"volume_delta_bytes\":40000000000}\n",
            "{\"time\":\"2025-01-01T00:00:02Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"finished\",\"detail\":\"\",\"ended_by\":\"list\",\"tasks\":0}\n"
        )).unwrap();
        let report = generate_report(fresh.path(), None).unwrap();
        assert!(
            report
                .summary
                .contains("Disk freed: 2.0 GB (removed by the crew)."),
            "{}",
            report.summary
        );
        assert!(!report.summary.contains("40.0 GB"), "{}", report.summary);

        let legacy = tempfile::tempdir().unwrap();
        fs::write(legacy.path().join("events.jsonl"), concat!(
            "{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"start\",\"detail\":\"\"}\n",
            "{\"time\":\"2025-01-01T00:00:01Z\",\"agent\":\"supervisor\",\"task\":\"a\",\"event\":\"cleanup\",\"detail\":\"removed terminal task copies\",\"freed_bytes\":73800000000}\n",
            "{\"time\":\"2025-01-01T00:00:02Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"finished\",\"detail\":\"\",\"ended_by\":\"list\",\"tasks\":0}\n"
        )).unwrap();
        let report = generate_report(legacy.path(), None).unwrap();
        assert!(
            report.summary.contains("Disk freed: 73.8 GB (not recorded for the crew's own deletions; this is the whole volume's free-space change, which other programs on this machine also cause)."),
            "{}",
            report.summary
        );
        assert!(
            report
                .details
                .contains("Disk freed: 73.8 GB (not recorded for the crew's own deletions"),
            "{}",
            report.details
        );
    }

    #[test]
    fn combined_measurements_are_reported_only_when_observed() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("events.jsonl"), concat!(
            "{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"supervisor\",\"task\":\"shift\",\"event\":\"combined_not_run\",\"detail\":\"STOP\",\"target\":\"one\",\"step\":\"measure\"}\n",
            "{\"time\":\"2025-01-01T00:00:01Z\",\"agent\":\"supervisor\",\"task\":\"shift\",\"event\":\"combined_measured\",\"detail\":\"measured\",\"target\":\"two\",\"baseline_missed\":4,\"missed\":2,\"baseline_total\":9,\"total\":10}\n",
            "{\"time\":\"2025-01-01T00:00:02Z\",\"agent\":\"supervisor\",\"task\":\"shift\",\"event\":\"flake_check\",\"detail\":\"done\",\"target\":\"two\",\"passes\":3,\"failed_tests\":[\"unstable\"]}\n"
        )).unwrap();
        let report = generate(dir.path(), None).unwrap();
        assert!(report.contains("one: measure not run: STOP"));
        assert!(report.contains("two: measured surviving 4 → 2"));
        assert!(report.contains("Mutant total changed from 9 to 10"));
        assert!(report.contains("3 flake-check passes; failed: unstable"));
    }

    #[test]
    fn sonar_gate_verdicts_and_fix_rounds_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("events.jsonl"),
            concat!(
                "{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"start\",\"detail\":\"\"}\n",
                "{\"time\":\"2025-01-01T00:00:01Z\",\"agent\":\"sonar\",\"task\":\"sonar-fd\",\"event\":\"sonar_gate\",\"detail\":\"round 1\",\"target\":\"fd\",\"pr\":12,\"sha\":\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\",\"gate_key\":\"a:fixing\",\"result\":\"fixing\",\"rounds\":1,\"gate_status\":\"ERROR\",\"conditions\":[\"new_coverage: 40 < 80 (ERROR)\"],\"crew_issues\":[\"K1\"],\"other_issues\":[\"K2\"],\"crew_count\":1,\"other_count\":1}\n",
                "{\"time\":\"2025-01-01T00:00:02Z\",\"agent\":\"sonar\",\"task\":\"sonar-fd\",\"event\":\"sonar_fix\",\"detail\":\"fixed\",\"target\":\"fd\",\"pr\":12,\"round\":1,\"parent\":\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\",\"commit\":\"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\",\"crew_issues\":[\"K1\"],\"result\":\"committed\",\"fix_key\":\"a:1\"}\n",
                "{\"time\":\"2025-01-01T00:00:03Z\",\"agent\":\"sonar\",\"task\":\"sonar-fd\",\"event\":\"sonar_gate\",\"detail\":\"ready\",\"target\":\"fd\",\"pr\":12,\"sha\":\"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\",\"gate_key\":\"b:ready\",\"result\":\"ready\",\"rounds\":1,\"gate_status\":\"OK\",\"conditions\":[],\"crew_issues\":[],\"other_issues\":[],\"crew_count\":0,\"other_count\":0}\n",
                "{\"time\":\"2025-01-01T00:00:04Z\",\"agent\":\"sonar\",\"task\":\"sonar-xh\",\"event\":\"sonar_gate\",\"detail\":\"waited\",\"target\":\"xh\",\"pr\":13,\"sha\":\"cccccccccccccccccccccccccccccccccccccccc\",\"gate_key\":\"c:not_analyzed\",\"result\":\"not_analyzed\",\"rounds\":0,\"gate_status\":\"\",\"conditions\":[],\"crew_issues\":[],\"other_issues\":[],\"crew_count\":0,\"other_count\":0}\n",
                "{\"time\":\"2025-01-01T00:00:05Z\",\"agent\":\"sonar\",\"task\":\"sonar-yz\",\"event\":\"sonar_gate\",\"detail\":\"left\",\"target\":\"yz\",\"pr\":14,\"sha\":\"dddddddddddddddddddddddddddddddddddddddd\",\"gate_key\":\"d:needs_human\",\"result\":\"needs_human\",\"rounds\":0,\"gate_status\":\"ERROR\",\"conditions\":[\"bugs: 2 > 0 (ERROR)\"],\"crew_issues\":[\"K9\"],\"other_issues\":[],\"crew_count\":1,\"other_count\":0}\n",
                "{\"time\":\"2025-01-01T00:00:06Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"finished\",\"detail\":\"\",\"ended_by\":\"list\",\"tasks\":0}\n"
            ),
        )
        .unwrap();
        let report = generate(dir.path(), None).unwrap();
        let section = report
            .split_once("## SonarQube on tonight's pull requests\n")
            .unwrap()
            .1
            .split("\n## ")
            .next()
            .unwrap();
        assert!(section.contains("- PR #12 (fd): sha bbbbbbbbbbbb, gate OK; 1 issue(s) in machine-written files, 1 fixed by Tirion, 0 left for a person, 0 elsewhere; 1 fix round(s)."), "{section}");
        assert!(section.contains("- PR #13 (xh): sha cccccccccccc, gate not analyzed; 0 issue(s) in machine-written files, 0 fixed by Tirion, 0 left for a person, 0 elsewhere; 0 fix round(s)."), "{section}");
        assert!(
            section.contains("Failed conditions: bugs: 2 > 0 (ERROR)."),
            "{section}"
        );
        let human = report
            .split_once("## Needs a human\n")
            .unwrap()
            .1
            .split("\n## ")
            .next()
            .unwrap();
        assert!(
            human.contains(
                "PR #12 (fd) passed the SonarQube quality gate on bbbbbbbbbbbb: approve to merge."
            ),
            "{human}"
        );
        assert!(human.contains("PR #13 (xh) on cccccccccccc: SonarQube did not analyze the pushed commit; the quality gate is unknown."), "{human}");
        assert!(human.contains("PR #14 (yz) on dddddddddddd: gate ERROR; failed conditions: bugs: 2 > 0 (ERROR); issue(s) left for a person: K9."), "{human}");
        assert!(!human.contains("K1"), "{human}");
    }

    #[test]
    fn a_drill_names_its_planted_issue_and_the_fix_round() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("events.jsonl"),
            concat!(
                "{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"start\",\"detail\":\"\",\"drill\":\"sonar_issue\"}\n",
                "{\"time\":\"2025-01-01T00:00:01Z\",\"agent\":\"integrator\",\"task\":\"drill\",\"event\":\"drill_planted\",\"detail\":\"planted rust:S1764 in workload/fd/tests/aaaaaaaa.rs\",\"target\":\"fd\",\"file\":\"workload/fd/tests/aaaaaaaa.rs\",\"line\":42,\"rule\":\"rust:S1764\",\"commit\":\"1111111111111111111111111111111111111111\"}\n",
                "{\"time\":\"2025-01-01T00:00:02Z\",\"agent\":\"sonar\",\"task\":\"sonar-fd\",\"event\":\"sonar_gate\",\"detail\":\"round 1\",\"target\":\"fd\",\"pr\":12,\"sha\":\"1111111111111111111111111111111111111111\",\"gate_key\":\"a:fixing\",\"result\":\"fixing\",\"rounds\":1,\"gate_status\":\"ERROR\",\"conditions\":[],\"crew_issues\":[\"K1\"],\"other_issues\":[],\"crew_count\":1,\"other_count\":0}\n",
                "{\"time\":\"2025-01-01T00:00:03Z\",\"agent\":\"sonar\",\"task\":\"sonar-fd\",\"event\":\"sonar_fix\",\"detail\":\"fixed\",\"target\":\"fd\",\"pr\":12,\"round\":1,\"parent\":\"1111111111111111111111111111111111111111\",\"commit\":\"2222222222222222222222222222222222222222\",\"crew_issues\":[\"K1\"],\"result\":\"committed\",\"fix_key\":\"a:1\"}\n",
                "{\"time\":\"2025-01-01T00:00:04Z\",\"agent\":\"sonar\",\"task\":\"sonar-fd\",\"event\":\"sonar_gate\",\"detail\":\"ready\",\"target\":\"fd\",\"pr\":12,\"sha\":\"2222222222222222222222222222222222222222\",\"gate_key\":\"b:ready\",\"result\":\"ready\",\"rounds\":1,\"gate_status\":\"OK\",\"conditions\":[],\"crew_issues\":[],\"other_issues\":[],\"crew_count\":0,\"other_count\":0}\n",
                "{\"time\":\"2025-01-01T00:00:05Z\",\"agent\":\"sonar\",\"task\":\"sonar-fd\",\"event\":\"sonar_merged\",\"detail\":\"merged PR #12 after the quality gate passed\",\"target\":\"fd\",\"pr\":12,\"sha\":\"2222222222222222222222222222222222222222\",\"result\":\"merged\"}\n",
                "{\"time\":\"2025-01-01T00:00:06Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"finished\",\"detail\":\"\",\"ended_by\":\"list\",\"tasks\":1}\n"
            ),
        )
        .unwrap();
        let report = generate_report(dir.path(), None).unwrap();
        let drill = "**Drill:** this run was a drill with one deliberately planted SonarQube issue — rust:S1764 in workload/fd/tests/aaaaaaaa.rs, commit 111111111111; see runs/README.md.";
        assert!(report.summary.contains(drill), "{}", report.summary);
        assert!(report.details.contains(drill), "{}", report.details);
        // The label is in the first lines, ahead of every section.
        assert!(
            report.summary.find(drill) < report.summary.find("## "),
            "{}",
            report.summary
        );
        assert!(
            report.details.find(drill) < report.details.find("## Numbers"),
            "{}",
            report.details
        );
        // The SonarQube line names the rounds the drill made the crew use.
        let line = "- Drill: pull request #12: gate ERROR on the first read (1 issue in machine-written files), fixed by Tirion in round 1, gate OK, merged by the crew.";
        assert!(report.summary.contains(line), "{}", report.summary);
        let section = report
            .details
            .split_once("## SonarQube on tonight's pull requests\n")
            .unwrap()
            .1
            .split("\n## ")
            .next()
            .unwrap();
        assert!(section.contains(line), "{section}");

        // An ordinary run says nothing about a drill.
        let plain = tempfile::tempdir().unwrap();
        fs::write(
            plain.path().join("events.jsonl"),
            concat!(
                "{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"start\",\"detail\":\"\"}\n",
                "{\"time\":\"2025-01-01T00:00:01Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"finished\",\"detail\":\"\",\"ended_by\":\"list\",\"tasks\":0}\n"
            ),
        )
        .unwrap();
        let report = generate_report(plain.path(), None).unwrap();
        assert!(!report.summary.contains("Drill"), "{}", report.summary);
        assert!(!report.details.contains("Drill"), "{}", report.details);
    }

    #[test]
    fn a_drill_the_gate_never_reported_is_named_and_left_open() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("events.jsonl"),
            concat!(
                "{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"start\",\"detail\":\"\",\"drill\":\"sonar_issue\"}\n",
                "{\"time\":\"2025-01-01T00:00:01Z\",\"agent\":\"integrator\",\"task\":\"drill\",\"event\":\"drill_planted\",\"detail\":\"planted rust:S1764 in workload/fd/tests/aaaaaaaa.rs\",\"target\":\"fd\",\"file\":\"workload/fd/tests/aaaaaaaa.rs\",\"line\":6,\"rule\":\"rust:S1764\",\"commit\":\"1111111111111111111111111111111111111111\"}\n",
                "{\"time\":\"2025-01-01T00:00:02Z\",\"agent\":\"sonar\",\"task\":\"sonar-fd\",\"event\":\"sonar_gate\",\"detail\":\"planted rust:S1764 in workload/fd/tests/aaaaaaaa.rs; SonarCloud did not report it; PR #32 left open\",\"target\":\"fd\",\"pr\":32,\"sha\":\"1111111111111111111111111111111111111111\",\"gate_key\":\"1111111111111111111111111111111111111111:drill_missed\",\"result\":\"drill_missed\",\"rounds\":0,\"gate_status\":\"OK\",\"conditions\":[],\"crew_issues\":[],\"other_issues\":[],\"crew_count\":0,\"other_count\":0}\n",
                "{\"time\":\"2025-01-01T00:00:03Z\",\"agent\":\"sonar\",\"task\":\"sonar-fd\",\"event\":\"drill_missed\",\"detail\":\"planted rust:S1764 in workload/fd/tests/aaaaaaaa.rs; SonarCloud did not report it; PR #32 left open\",\"target\":\"fd\",\"file\":\"workload/fd/tests/aaaaaaaa.rs\",\"line\":6,\"rule\":\"rust:S1764\",\"gate_status\":\"OK\",\"pr\":32,\"sha\":\"1111111111111111111111111111111111111111\"}\n",
                "{\"time\":\"2025-01-01T00:00:04Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"finished\",\"detail\":\"\",\"ended_by\":\"list\",\"tasks\":1}\n"
            ),
        )
        .unwrap();
        let report = generate_report(dir.path(), None).unwrap();
        let line = "- Drill: planted rust:S1764 in workload/fd/tests/aaaaaaaa.rs; SonarCloud did not report it; pull request #32 left open for a person.";
        assert!(report.summary.contains(line), "{}", report.summary);
        assert!(report.details.contains(line), "{}", report.details);
        // The pull request needs a person, and nothing claims a fix round or a merge.
        assert!(
            report
                .summary
                .contains("SonarQube: 0 ready, 1 need a person (1 gate read(s))."),
            "{}",
            report.summary
        );
        assert!(
            !report.summary.contains("no fix round committed"),
            "{}",
            report.summary
        );
        assert!(!report.summary.contains("merged"), "{}", report.summary);
    }

    #[test]
    fn summary_names_the_pull_request_the_crew_merged() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("events.jsonl"),
            concat!(
                "{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"start\",\"detail\":\"\"}\n",
                "{\"time\":\"2025-01-01T00:00:01Z\",\"agent\":\"sonar\",\"task\":\"sonar-xh\",\"event\":\"sonar_gate\",\"detail\":\"quality gate OK\",\"target\":\"xh\",\"pr\":26,\"sha\":\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\",\"gate_key\":\"a:ready\",\"result\":\"ready\",\"rounds\":0,\"gate_status\":\"OK\",\"conditions\":[],\"crew_issues\":[],\"other_issues\":[],\"crew_count\":0,\"other_count\":0}\n",
                "{\"time\":\"2025-01-01T00:00:02Z\",\"agent\":\"sonar\",\"task\":\"sonar-xh\",\"event\":\"sonar_merged\",\"detail\":\"merged PR #26 after the quality gate passed\",\"target\":\"xh\",\"pr\":26,\"sha\":\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\",\"result\":\"merged\"}\n",
                "{\"time\":\"2025-01-01T00:00:03Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"finished\",\"detail\":\"\",\"ended_by\":\"list\",\"tasks\":1}\n"
            ),
        )
        .unwrap();
        let report = generate_report(dir.path(), None).unwrap();
        assert!(
            report.summary.contains(
                "- SonarQube: 1 ready, 0 need a person (1 gate read(s)); pull request #26: gate OK on the first read, merged by the crew."
            ),
            "{}",
            report.summary
        );

        // A gate that failed first cost a fix round, and the summary says so.
        let fixed = tempfile::tempdir().unwrap();
        fs::write(
            fixed.path().join("events.jsonl"),
            concat!(
                "{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"start\",\"detail\":\"\"}\n",
                "{\"time\":\"2025-01-01T00:00:01Z\",\"agent\":\"sonar\",\"task\":\"sonar-fd\",\"event\":\"sonar_gate\",\"detail\":\"round 1\",\"target\":\"fd\",\"pr\":12,\"sha\":\"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\",\"gate_key\":\"b:fixing\",\"result\":\"fixing\",\"rounds\":1,\"gate_status\":\"ERROR\",\"conditions\":[],\"crew_issues\":[\"K1\"],\"other_issues\":[],\"crew_count\":1,\"other_count\":0}\n",
                "{\"time\":\"2025-01-01T00:00:02Z\",\"agent\":\"sonar\",\"task\":\"sonar-fd\",\"event\":\"sonar_fix\",\"detail\":\"fixed\",\"target\":\"fd\",\"pr\":12,\"round\":1,\"commit\":\"cccccccccccccccccccccccccccccccccccccccc\",\"crew_issues\":[\"K1\"],\"result\":\"committed\",\"fix_key\":\"b:1\"}\n",
                "{\"time\":\"2025-01-01T00:00:03Z\",\"agent\":\"sonar\",\"task\":\"sonar-fd\",\"event\":\"sonar_gate\",\"detail\":\"ready\",\"target\":\"fd\",\"pr\":12,\"sha\":\"cccccccccccccccccccccccccccccccccccccccc\",\"gate_key\":\"c:ready\",\"result\":\"ready\",\"rounds\":1,\"gate_status\":\"OK\",\"conditions\":[],\"crew_issues\":[],\"other_issues\":[],\"crew_count\":0,\"other_count\":0}\n",
                "{\"time\":\"2025-01-01T00:00:04Z\",\"agent\":\"sonar\",\"task\":\"sonar-fd\",\"event\":\"sonar_merged\",\"detail\":\"merged PR #12 after the quality gate passed\",\"target\":\"fd\",\"pr\":12,\"sha\":\"cccccccccccccccccccccccccccccccccccccccc\",\"result\":\"merged\"}\n",
                "{\"time\":\"2025-01-01T00:00:05Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"finished\",\"detail\":\"\",\"ended_by\":\"list\",\"tasks\":1}\n"
            ),
        )
        .unwrap();
        let report = generate_report(fixed.path(), None).unwrap();
        assert!(
            report
                .summary
                .contains("pull request #12: gate OK after 1 fix round(s), merged by the crew."),
            "{}",
            report.summary
        );

        // Nothing merged means the line keeps its earlier shape and names no pull request.
        let read_only = tempfile::tempdir().unwrap();
        fs::write(
            read_only.path().join("events.jsonl"),
            concat!(
                "{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"start\",\"detail\":\"\"}\n",
                "{\"time\":\"2025-01-01T00:00:01Z\",\"agent\":\"sonar\",\"task\":\"sonar-fd\",\"event\":\"sonar_gate\",\"detail\":\"gate OK\",\"target\":\"fd\",\"pr\":20,\"sha\":\"dddddddddddddddddddddddddddddddddddddddd\",\"gate_key\":\"d:ready\",\"result\":\"ready\",\"rounds\":0,\"gate_status\":\"OK\",\"conditions\":[],\"crew_issues\":[],\"other_issues\":[],\"crew_count\":0,\"other_count\":0}\n",
                "{\"time\":\"2025-01-01T00:00:02Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"finished\",\"detail\":\"\",\"ended_by\":\"list\",\"tasks\":1}\n"
            ),
        )
        .unwrap();
        let report = generate_report(read_only.path(), None).unwrap();
        assert!(
            report
                .summary
                .contains("- SonarQube: 1 ready, 0 need a person (1 gate read(s))."),
            "{}",
            report.summary
        );
        assert!(
            !report.summary.contains("pull request #"),
            "{}",
            report.summary
        );
    }

    #[test]
    fn summary_says_which_steps_a_verify_only_rerun_replaced() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("events.jsonl"),
            concat!(
                "{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"start\",\"detail\":\"\"}\n",
                "{\"time\":\"2025-01-01T00:00:01Z\",\"agent\":\"supervisor\",\"task\":\"shift\",\"event\":\"combined_checked\",\"detail\":\"combined suite passed\",\"target\":\"xh\",\"rounds\":1}\n",
                "{\"time\":\"2025-01-01T00:00:02Z\",\"agent\":\"supervisor\",\"task\":\"shift\",\"event\":\"combined_measure_failed\",\"detail\":\"command stopped by SIGTERM\",\"target\":\"xh\"}\n",
                "{\"time\":\"2025-01-01T00:00:03Z\",\"agent\":\"supervisor\",\"task\":\"shift\",\"event\":\"flake_check\",\"detail\":\"repeated combined suite\",\"target\":\"xh\",\"passes\":20,\"failed_tests\":[]}\n",
                "{\"time\":\"2025-01-01T00:00:04Z\",\"agent\":\"supervisor\",\"task\":\"shift\",\"event\":\"verify_only\",\"detail\":\"end-of-shift verification started\",\"phase\":\"start\",\"started_at\":\"2025-01-01T00:00:04Z\",\"identity_matched\":true}\n",
                "{\"time\":\"2025-01-01T00:00:05Z\",\"agent\":\"supervisor\",\"task\":\"shift\",\"event\":\"combined_checked\",\"detail\":\"combined suite passed\",\"target\":\"xh\",\"verify_only\":true,\"verify_key\":\"xh:combined_checked:verify\",\"rounds\":1}\n",
                "{\"time\":\"2025-01-01T00:00:06Z\",\"agent\":\"supervisor\",\"task\":\"shift\",\"event\":\"combined_measure_failed\",\"detail\":\"command stopped by SIGTERM\",\"target\":\"xh\",\"verify_only\":true,\"verify_key\":\"xh:combined_measure_failed:verify\"}\n",
                "{\"time\":\"2025-01-01T00:00:07Z\",\"agent\":\"supervisor\",\"task\":\"shift\",\"event\":\"combined_not_run\",\"detail\":\"STOP\",\"target\":\"xh\",\"step\":\"flake\",\"verify_only\":true,\"verify_key\":\"xh:flake:verify\",\"reason\":\"STOP\"}\n",
                "{\"time\":\"2025-01-01T00:00:08Z\",\"agent\":\"supervisor\",\"task\":\"shift\",\"event\":\"combined_not_run\",\"detail\":\"no combined branch\",\"target\":\"fd\",\"step\":\"check\",\"reason\":\"no combined branch\"}\n",
                "{\"time\":\"2025-01-01T00:00:09Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"finished\",\"detail\":\"\",\"ended_by\":\"list\",\"tasks\":1}\n"
            ),
        )
        .unwrap();
        let report = generate_report(dir.path(), None).unwrap();
        assert!(
            report.summary.contains(
                "fd: check not run: no combined branch, measurement not recorded, flake not recorded; xh: check passed, measurement not run: command stopped by SIGTERM, flake 20 pass(es) [verify-only re-run: check, measurement]"
            ),
            "{}",
            report.summary
        );
        assert!(
            !report
                .summary
                .contains("no combined branch [verify-only re-run"),
            "a target the re-run did not touch carries no marker:\n{}",
            report.summary
        );
    }

    #[test]
    fn redacts_the_macos_temporary_root_and_cut_forms() {
        let input = "T=$(mktemp -d /private/var/folders/zz/abcdefghijklmnopqrstuvwxyz0000gn/T) /var/folders/zz/abcd1234/T/x D=/private/var/folders/zz/abcdefghij rmdir /private/var/folders/zz/abcdefghijklmnopqr";
        assert_eq!(
            redact(input, Vec::<String>::new()),
            "T=$(mktemp -d <tmp>/T) <tmp>/T/x D=<tmp> rmdir <tmp>"
        );
    }

    #[test]
    fn redacts_home_paths_and_whole_user_names() {
        let input = r"/Users/alice/project /home/bob/a C:\Users\carol\file alice alice2 xalice bob";
        assert_eq!(
            redact(input, ["alice".into(), "bob".into()]),
            r"~/project ~/a ~\file <user> alice2 xalice <user>"
        );
    }

    #[test]
    fn review_rejections_show_each_attempt_and_fixed_count() {
        let dir = tempfile::tempdir().unwrap();
        let events = concat!(
            "{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"verifier\",\"task\":\"m1\",\"event\":\"verdict\",\"detail\":\"Killed; review flagged\",\"mutant\":\"mutant one\",\"attempt\":1,\"severity\":\"major\",\"reasons\":[\"first <tag>\"]}\n",
            "{\"time\":\"2025-01-01T00:00:01Z\",\"agent\":\"verifier\",\"task\":\"m1\",\"event\":\"verdict\",\"detail\":\"Killed; review flagged\",\"attempt\":2,\"severity\":\"minor\",\"reasons\":[\"second reason\"]}\n",
            "{\"time\":\"2025-01-01T00:00:02Z\",\"agent\":\"integrator\",\"task\":\"m1\",\"event\":\"rejected\",\"detail\":\"no verified, unflagged kill\"}\n",
            "{\"time\":\"2025-01-01T00:00:03Z\",\"agent\":\"verifier\",\"task\":\"m2\",\"event\":\"verdict\",\"detail\":\"Killed; review flagged\",\"attempt\":1,\"severity\":\"minor\",\"reasons\":[\"fix\"]}\n",
            "{\"time\":\"2025-01-01T00:00:04Z\",\"agent\":\"verifier\",\"task\":\"m2\",\"event\":\"verdict\",\"detail\":\"Killed; review passed\",\"attempt\":2}\n",
            "{\"time\":\"2025-01-01T00:00:05Z\",\"agent\":\"verifier\",\"task\":\"m3\",\"event\":\"verdict\",\"detail\":\"Killed; review flagged\",\"attempt\":1}\n"
        );
        fs::write(dir.path().join("events.jsonl"), events).unwrap();
        fs::write(
            dir.path().join("accepted.jsonl"),
            "{\"key\":\"mutant:m2\",\"mutant\":\"mutant two\",\"attempt\":2,\"review\":\"passed\"}\n",
        )
        .unwrap();
        let report = generate(dir.path(), None).unwrap();
        assert!(report.contains("3 test(s) flagged; 1 fixed on the second try"));
        assert!(report.contains("m3 — flagged by review; final outcome not recorded"));
        assert!(report.contains("mutant one — test rejected by review"));
        assert!(report.contains("mutant two — flagged, fixed on the second try"));
        assert!(report.contains("Attempt 1: severity major; reasons: first &lt;tag&gt;"));
        assert!(report.contains("Attempt 2: severity minor; reasons: second reason"));
    }

    #[test]
    fn shift_resume_failures_and_optional_inputs() {
        let dir = tempfile::tempdir().unwrap();
        let events = r#"{"time":"2025-01-01T00:00:00Z","agent":"supervisor","task":"shift","event":"start","detail":"new run"}
{"time":"2025-01-01T00:00:01Z","agent":"supervisor","task":"m1","event":"probe","detail":"Compiled"}
{"time":"2025-01-01T00:00:02Z","agent":"supervisor","task":"m2","event":"probe","detail":"NotCompiled: cannot be verified"}
{"time":"2025-01-01T00:00:03Z","agent":"supervisor","task":"m1","event":"selected","detail":"compiled"}
{"time":"2025-01-01T00:00:04Z","agent":"verifier","task":"m1","event":"verdict","detail":"Survived; review not run"}
{"time":"2025-01-01T00:00:05Z","agent":"writer","task":"m1","event":"failed","detail":"crashed"}
{"time":"2025-01-01T00:00:06Z","agent":"supervisor","task":"m1","event":"resume","detail":"resumed at step 2, 0 re-run"}
{"time":"2025-01-01T00:00:07Z","agent":"verifier","task":"m1","event":"verdict","detail":"Killed; review passed"}
{"time":"2025-01-01T00:00:08Z","agent":"integrator","task":"m1","event":"accepted","detail":"recorded"}
{"time":"2025-01-01T00:00:09Z","agent":"integrator","task":"m3","event":"rejected","detail":"TestsFail"}
{"time":"2025-01-01T00:00:10Z","agent":"integrator","task":"m4","event":"rejected","detail":"ScopeBad: srcread"}
{"time":"2025-01-01T00:00:11Z","agent":"integrator","task":"m5","event":"rejected","detail":"review flagged"}
{"time":"2025-01-01T00:00:12Z","agent":"integrator","task":"m6","event":"rejected","detail":"Timeout"}
{"time":"2025-01-01T00:00:13Z","agent":"integrator","task":"m7","event":"rejected","detail":"Error"}
{"time":"2025-01-01T00:00:14Z","agent":"integrator","task":"m8","event":"rejected","detail":"Survived"}
{"time":"2025-01-01T00:00:15Z","agent":"supervisor","task":"shift","event":"new_event","detail":"hello"}
malformed
{"time":"2025-01-01T00:00:20Z","agent":"supervisor","task":"shift","event":"finished","detail":"done"}
"#;
        fs::write(dir.path().join("events.jsonl"), events).unwrap();
        let missing = generate(dir.path(), None).unwrap();
        assert_eq!(missing, generate(dir.path(), None).unwrap());
        for expected in [
            "1 killed, 1 attempted, 1 observed testable on this machine",
            "| Survivors at start | 2",
            "| Not verifiable on this platform (NotCompiled / SuspectCfg; observed) | 1",
            "| Second-try kills (regardless of review) | 1",
            "resumed at step 2, 0 re-run",
            "accepted.jsonl missing",
            "| Malformed event lines | 1",
            "| Unknown events | 1",
            "| Duration (first start to last finish) | 20 s",
        ] {
            assert!(missing.contains(expected), "missing {expected}");
        }
        for reason in [
            "survived",
            "tests failed",
            "scope violation (including source-read)",
            "review flag",
            "timeout",
            "error",
        ] {
            assert!(
                missing.contains(&format!("| Rejected: {reason} | 1 |")),
                "{reason}"
            );
        }
        assert!(missing.contains("crashed"));
        fs::write(
            dir.path().join("accepted.jsonl"),
            "{\"mutant\":\"m1\",\"model\":\"writer\",\"pr\":\"42\"}\nnot json\n",
        )
        .unwrap();
        fs::write(dir.path().join("probe.json"), "{\"m9\":\"SuspectCfg\"}").unwrap();
        let report = generate(dir.path(), Some(76)).unwrap();
        for expected in [
            "| Survivors at start | 76",
            "m1; model: writer; pr: 42",
            "SuspectCfg: 1",
            "| Malformed accepted lines | 1",
        ] {
            assert!(report.contains(expected), "{expected}");
        }
    }

    #[test]
    fn accepted_key_correlates_task_and_does_not_double_count_probes() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("events.jsonl"), concat!(
            "{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"a\",\"task\":\"abc\",\"event\":\"probe\",\"detail\":\"Compiled\"}\n",
            "{\"time\":\"2025-01-01T00:00:01Z\",\"agent\":\"a\",\"task\":\"abc\",\"event\":\"selected\",\"detail\":\"\"}\n"
        )).unwrap();
        fs::write(
            dir.path().join("probe.json"),
            "{\"mutant-name\":\"Compiled\"}",
        )
        .unwrap();
        fs::write(
            dir.path().join("accepted.jsonl"),
            "{\"key\":\"mutant:abc\",\"mutant\":\"mutant-name\"}\n",
        )
        .unwrap();
        let report = generate(dir.path(), None).unwrap();
        assert!(report.contains("0 killed, 1 attempted, 1 observed testable on this machine"));
        assert!(report.contains("| Survivors at start | 1 (unique probe events)"));
        assert!(!report.contains("abc — selected but no terminal"));
        assert!(!report.contains("- abc — Compiled"));
    }

    #[test]
    fn named_evidence_costs_and_compact_inventory() {
        let dir = tempfile::tempdir().unwrap();
        let events = r#"{"time":"2025-01-01T00:00:00Z","agent":"s","task":"shift","event":"start","detail":"start"}
{"time":"2025-01-01T00:00:01Z","agent":"s","task":"abc","mutant":"src/a.rs:12:2: replace something with a long change that makes the mutant name exceed eighty characters","event":"probe","detail":"Compiled"}
{"time":"2025-01-01T00:00:02Z","agent":"s","task":"abc","mutant":"src/a.rs:12:2: replace something with a long change that makes the mutant name exceed eighty characters","event":"selected","detail":"selected"}
{"time":"2025-01-01T00:00:03Z","agent":"s","task":"abc","event":"omega_usage","detail":"review","model":"review-model","usage":{"totalTokens":42},"cost_usd":0.25}
{"time":"2025-01-01T00:00:04Z","agent":"w","task":"abc","event":"tirion_attempt","detail":"attempt 1","estimated_usd_micros":2000000,"subscription_covered_usd_micros":1500000,"exit_classification":"success"}
{"time":"2025-01-01T00:00:05Z","agent":"v","task":"abc","event":"verdict","detail":"Killed; review passed"}
{"time":"2025-01-01T00:00:06Z","agent":"i","task":"abc","event":"integrated","detail":"git integration complete","branch":"crew/one","commit":"1234567890abcdef","pr":"https://example.test/pr/1"}
{"time":"2025-01-01T00:00:07Z","agent":"i","task":"abc","event":"accepted","detail":"done"}
{"time":"2025-01-01T00:00:08Z","agent":"s","task":"def","mutant":"src/b.rs:2:1: change","event":"selected","detail":"selected"}
{"time":"2025-01-01T00:00:09Z","agent":"w","task":"def","event":"tirion_attempt","detail":"attempt 1","estimated_usd_micros":null,"subscription_covered_usd_micros":null,"exit_classification":"nonzero"}
{"time":"2025-01-01T00:00:10Z","agent":"v","task":"def","event":"verdict","detail":"NoChange; review not run"}
{"time":"2025-01-01T00:00:11Z","agent":"i","task":"def","event":"rejected","detail":"no kill"}
{"time":"2025-01-01T00:00:12Z","agent":"s","task":"shift","event":"finished","detail":"done"}
"#;
        fs::write(dir.path().join("events.jsonl"), events).unwrap();
        fs::write(dir.path().join("accepted.jsonl"), r#"{"key":"mutant:abc","mutant":"src/a.rs:12:2: replace something with a long change that makes the mutant name exceed eighty characters","model":"writer-model","profile":"primary","attempt":1,"session_id":"session","branch":"crew/one","commit":"1234567890abcdef","pr":"https://example.test/pr/1"}
"#).unwrap();
        let mut probes = serde_json::Map::new();
        for n in 0..20 {
            probes.insert(
                format!("src/left.rs:{n}:1: change"),
                Value::String("Compiled".into()),
            );
        }
        probes.insert(
            "src/other.rs:1:1: change".into(),
            Value::String("SuspectCfg".into()),
        );
        fs::write(
            dir.path().join("probe.json"),
            Value::Object(probes).to_string(),
        )
        .unwrap();
        let report = generate(dir.path(), None).unwrap();
        for expected in [
            "model: writer-model",
            "src/a.rs:12 — replace",
            "branch: crew/one; commit: 1234567890ab; pr: https://example.test/pr/1",
            "Compiled-but-not-attempted: 20",
            "src/left.rs: 20",
            "SuspectCfg: 1",
            "src/b.rs:2:1: change — 1 NoChange",
            "5 s",
            "$2.000000 total, $1.500000 subscription-covered, $0.500000",
            "1 attempt(s) missing",
            "42 tokens, $0.250000",
            "| Unknown events | 0 |",
            "nonzero",
        ] {
            assert!(report.contains(expected), "missing {expected}\n{report}");
        }
        let examples = report
            .split("Compiled examples (up to 15):")
            .nth(1)
            .unwrap()
            .split("## Likely")
            .next()
            .unwrap();
        assert_eq!(examples.lines().filter(|l| l.starts_with("- ")).count(), 15);
        assert!(!report.contains("model: review-model"));
        assert_eq!(report, generate(dir.path(), None).unwrap());
    }

    #[test]
    fn attempted_survivors_and_partial_attempts_are_not_hidden() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("events.jsonl"), concat!(
            "{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"s\",\"task\":\"x\",\"mutant\":\"src/x.rs:1:1: change\",\"event\":\"probe\",\"detail\":\"Compiled\"}\n",
            "{\"time\":\"2025-01-01T00:00:01Z\",\"agent\":\"s\",\"task\":\"x\",\"event\":\"selected\",\"detail\":\"selected\"}\n",
            "{\"time\":\"2025-01-01T00:00:02Z\",\"agent\":\"w\",\"task\":\"x\",\"event\":\"tirion_attempt\",\"detail\":\"attempt 1\",\"estimated_usd_micros\":1000000,\"subscription_covered_usd_micros\":null}\n",
            "{\"time\":\"2025-01-01T00:00:03Z\",\"agent\":\"v\",\"task\":\"x\",\"event\":\"verdict\",\"detail\":\"NoChange\"}\n",
            "{\"time\":\"2025-01-01T00:00:04Z\",\"agent\":\"w\",\"task\":\"x\",\"event\":\"tirion_attempt\",\"detail\":\"attempt 2\"}\n"
        )).unwrap();
        let report = generate(dir.path(), None).unwrap();
        assert!(report.contains("Compiled-but-not-attempted: 0"));
        assert!(report.contains("Compiled-attempted-not-accepted: 1"));
        assert!(report.contains("src/x.rs: 1"));
        assert!(report.contains("$1.000000 total"));
        assert!(report.contains("2 attempt(s) missing a cost component"));
        let equivalents = report
            .split("## Likely equivalent")
            .nth(1)
            .unwrap()
            .split("## What needs")
            .next()
            .unwrap();
        assert!(equivalents.contains("None identifiable"));
    }

    #[test]
    fn human_first_local_and_grouped_with_old_and_new_records() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("events.jsonl"), concat!(
            "{\"time\":\"2025-01-01T23:56:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"start\",\"detail\":\"start\"}\n",
            "{\"time\":\"2025-01-01T23:57:00Z\",\"agent\":\"w\",\"task\":\"a\",\"event\":\"llm_fallback\",\"detail\":\"empty\"}\n",
            "{\"time\":\"2025-01-01T23:58:00Z\",\"agent\":\"w\",\"task\":\"b\",\"event\":\"llm_fallback\",\"detail\":\"failed\"}\n",
            "{\"time\":\"2025-01-02T00:22:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"finished\",\"detail\":\"done\"}\n"
        )).unwrap();
        fs::write(dir.path().join("accepted.jsonl"), concat!(
            "{\"mutant\":\"old\",\"model\":\"m\"}\n",
            "{\"mutant\":\"new\",\"summary\":\"Checks a boundary.\",\"test_files\":[\"tests/a.rs\"],\"test_names\":[\"boundary\"],\"diff_stat\":{\"added\":4,\"removed\":1},\"attempt\":2}\n"
        )).unwrap();
        let report = generate_with_offset(dir.path(), None, 300).unwrap();
        let headings = [
            "## At a glance",
            "## Start here",
            "## Needs a human",
            "## What went wrong (and",
            "## Appendix",
            "## Numbers",
        ];
        let positions: Vec<_> = headings.iter().map(|s| report.find(s).unwrap()).collect();
        assert!(positions.windows(2).all(|p| p[0] < p[1]));
        for text in [
            "2025-01-02 04:56:00.000 UTC+05:00",
            "2025-01-02 05:22:00.000 UTC+05:00",
            "LLM fallback; the crew used a fallback brief or continued without review (2)",
            "Checks a boundary.",
            "tests/a.rs",
            "+4/-1",
            "### [unknown] old",
        ] {
            assert!(report.contains(text), "missing {text}");
        }
        assert!(report.find("### [unknown] new") < report.find("### [unknown] old"));
        assert_eq!(report, generate_with_offset(dir.path(), None, 300).unwrap());
        assert_eq!(
            local_time(timestamp("2025-01-01T00:00:00Z").unwrap(), -60),
            "2024-12-31 23:00:00.000 UTC-01:00"
        );
    }

    #[test]
    fn concise_restarts_money_and_test_names() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("events.jsonl"), concat!(
            "{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"resume\",\"detail\":\"resuming existing run\"}\n",
            "{\"time\":\"2025-01-01T00:00:01Z\",\"agent\":\"s\",\"task\":\"a\",\"event\":\"finished\",\"detail\":\"brief\"}\n",
            "{\"time\":\"2025-01-01T00:00:02Z\",\"agent\":\"s\",\"task\":\"a\",\"event\":\"resume\",\"detail\":\"checkpoint retained; remaining steps may be re-run\"}\n",
            "{\"time\":\"2025-01-01T00:00:03Z\",\"agent\":\"s\",\"task\":\"a\",\"event\":\"started\",\"detail\":\"brief\"}\n",
            "{\"time\":\"2025-01-01T00:00:03Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"resume\",\"detail\":\"resuming existing run\"}\n",
            "{\"time\":\"2025-01-01T00:00:04Z\",\"agent\":\"w\",\"task\":\"a\",\"event\":\"tirion_attempt\",\"detail\":\"attempt\",\"estimated_usd_micros\":126000,\"subscription_covered_usd_micros\":126000}\n",
            "{\"time\":\"2025-01-01T00:00:05Z\",\"agent\":\"s\",\"task\":\"a\",\"event\":\"omega_usage\",\"detail\":\"review\",\"usage\":{\"totalTokens\":5257},\"cost_usd\":0.001}\n"
        )).unwrap();
        fs::write(
            dir.path().join("accepted.jsonl"),
            "{\"mutant\":\"m\",\"test_names\":[\"a\",\"b\",\"c\",\"d\",\"e\",\"f\",\"g\",\"h\"]}\n",
        )
        .unwrap();
        let report = generate_report(dir.path(), None).unwrap();
        assert!(report
            .summary
            .contains("Steps run again after a resume: 1 ([a] a: brief)"));
        assert!(report
            .details
            .contains("checkpoint retained; remaining steps may be re-run"));
        assert!(report.details.contains(
            "Money: Tirion ~$0.13 (all covered by the subscription), Omega 5,257 tokens (~$0.00)"
        ));
        assert!(report.details.contains("tests: a, b, c, d, e, f, +2 more"));
    }

    #[test]
    fn omega_unreported_cost_is_not_zero() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("events.jsonl"), "{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"s\",\"task\":\"a\",\"event\":\"omega_usage\",\"detail\":\"review\",\"usage\":{\"totalTokens\":42}}\n").unwrap();
        let report = generate(dir.path(), None).unwrap();
        assert!(report.contains("Omega: 42 tokens, cost not reported by the provider"));
        assert!(!report.contains("$0.000000 recorded cost"));
        assert!(report.contains("Recorded shift resumes: 0 (no re-run steps recorded)"));
        fs::write(dir.path().join("events.jsonl"), concat!(
            "{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"resume\",\"detail\":\"resuming\"}\n",
            "{\"time\":\"2025-01-01T00:00:01Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"resume\",\"detail\":\"resuming\"}\n",
            "{\"time\":\"2025-01-01T00:00:02Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"resume\",\"detail\":\"resuming\"}\n",
            "{\"time\":\"2025-01-01T00:00:03Z\",\"agent\":\"s\",\"task\":\"a\",\"event\":\"resume\",\"detail\":\"checkpoint retained; remaining steps may be re-run\"}\n"
        )).unwrap();
        assert!(generate(dir.path(), None)
            .unwrap()
            .contains("Recorded shift resumes: 3 (no re-run steps recorded)"));
    }

    #[test]
    fn morning_report_decisions_and_integrations_are_consistent() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("events.jsonl"), concat!(
            "{\"time\":\"2025-01-01T02:08:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"start\",\"detail\":\"start\"}\n",
            "{\"time\":\"2025-01-01T02:09:00Z\",\"agent\":\"s\",\"task\":\"a\",\"event\":\"probe\",\"detail\":\"Compiled\"}\n",
            "{\"time\":\"2025-01-01T02:10:00Z\",\"agent\":\"s\",\"task\":\"a\",\"event\":\"selected\",\"detail\":\"selected\"}\n",
            "{\"time\":\"2025-01-01T02:11:00Z\",\"agent\":\"v\",\"task\":\"a\",\"event\":\"verdict\",\"detail\":\"Killed; review flagged\",\"attempt\":1}\n",
            "{\"time\":\"2025-01-01T02:12:00Z\",\"agent\":\"i\",\"task\":\"a\",\"event\":\"rejected\",\"detail\":\"review flagged\"}\n",
            "{\"time\":\"2025-01-01T02:13:00Z\",\"agent\":\"s\",\"task\":\"b\",\"event\":\"selected\",\"detail\":\"selected\"}\n",
            "{\"time\":\"2025-01-01T02:14:00Z\",\"agent\":\"v\",\"task\":\"c\",\"event\":\"verdict\",\"detail\":\"NoChange\"}\n",
            "{\"time\":\"2025-01-01T02:15:00Z\",\"agent\":\"i\",\"task\":\"d\",\"event\":\"integrated\",\"detail\":\"done\",\"branch\":\"branch\"}\n",
            "{\"time\":\"2025-01-01T02:16:00Z\",\"agent\":\"i\",\"task\":\"d\",\"event\":\"integrated\",\"detail\":\"done\"}\n",
            "{\"time\":\"2025-01-01T02:17:00Z\",\"agent\":\"s\",\"task\":\"d\",\"event\":\"cleanup\",\"detail\":\"removed\",\"freed_bytes\":2544386048}\n",
            "{\"time\":\"2025-01-01T03:05:00Z\",\"agent\":\"s\",\"task\":\"shift\",\"event\":\"finished\",\"detail\":\"done\"}\n"
        )).unwrap();
        fs::write(
            dir.path().join("accepted.jsonl"),
            "{\"key\":\"mutant:d\",\"mutant\":\"accepted mutant\",\"branch\":\"branch\"}\n",
        )
        .unwrap();
        let report = generate_with_offset(dir.path(), Some(99), 540).unwrap();
        assert!(report.contains("1 killed, 2 attempted, 1 observed testable on this machine, 99 surviving at the start, and 1 accepted tests"));
        let (front, appendix) = report.split_once("## Appendix").unwrap();
        assert!(!front.contains("- Shift:"));
        assert!(front.contains("First start: 2025-01-01 11:08:00.000"));
        assert!(!appendix.contains("| Shift start |"));
        assert!(front.contains("Disk freed: 2.5 GB"));
        assert!(appendix.contains("| Unknown events | 0 |"));
        let needs_line = front
            .lines()
            .find(|s| s.starts_with("- Needs you:"))
            .unwrap();
        let count: usize = needs_line
            .split_whitespace()
            .nth(3)
            .unwrap()
            .parse()
            .unwrap();
        let section = front
            .split_once("## Needs a human\n")
            .unwrap()
            .1
            .split("\n## ")
            .next()
            .unwrap();
        let items: Vec<_> = section.lines().filter(|s| s.starts_with("- ")).collect();
        assert_eq!(count, 3);
        assert_eq!(count, items.len());
        assert!(items
            .iter()
            .any(|s| s.contains("rejected by review") && s.contains("revise")));
        assert!(items
            .iter()
            .any(|s| s.contains("terminal") && s.contains("resume")));
        assert!(items
            .iter()
            .any(|s| s.contains("NoChange") && s.contains("decide")));
        let integrations = appendix
            .split_once("PRs/integrations to review:")
            .unwrap()
            .1
            .split("## Mutants left")
            .next()
            .unwrap();
        assert_eq!(integrations.matches("accepted mutant").count(), 1);
    }

    #[test]
    fn review_text_is_safe_and_summaries_end_at_boundaries() {
        let escaped =
            review_text("`code` [link](https://example.test) <script> & *bold*\n# heading | x");
        assert!(escaped.contains("\\`code\\`"));
        assert!(escaped.contains("\\[link\\](https://example.test)"));
        assert!(escaped.contains("&lt;script&gt; &amp; \\*bold\\*"));
        assert!(!escaped.contains('\n'));
        assert!(!escaped.contains("&#96;"));
        let long = format!("A complete sentence. {}", "words ".repeat(50));
        assert_eq!(short_summary(&long), "A complete sentence.…");
        let words = "word ".repeat(60);
        let shortened = short_summary(&words);
        assert!(shortened.ends_with("word…"));
        assert_eq!(short_summary("A short summary."), "A short summary.");
        assert_eq!(
            short_summary(&"x".repeat(201)),
            format!("{}…", "x".repeat(201))
        );
    }

    #[test]
    fn zero_and_estimated_provider_costs_are_distinguished() {
        let dir = tempfile::tempdir().unwrap();
        let zero = "{\"time\":\"2025-01-01T00:00:00Z\",\"agent\":\"s\",\"task\":\"a\",\"event\":\"omega_usage\",\"detail\":\"review\",\"usage\":{\"totalTokens\":42},\"cost_usd\":0}\n";
        fs::write(dir.path().join("events.jsonl"), zero).unwrap();
        let report = generate(dir.path(), None).unwrap();
        assert!(report.contains("42 tokens, cost not reported by the provider"));
        assert!(!report.contains("$0.000000 recorded cost"));
        let estimated = "{\"time\":\"2025-01-01T00:00:01Z\",\"agent\":\"s\",\"task\":\"b\",\"event\":\"omega_usage\",\"detail\":\"review\",\"usage\":{\"totalTokens\":10},\"cost_usd\":0.25,\"cost_source\":\"estimate\"}\n";
        fs::write(
            dir.path().join("events.jsonl"),
            format!("{zero}{estimated}"),
        )
        .unwrap();
        let report = generate(dir.path(), None).unwrap();
        assert!(report.contains("~$0.25 (estimated; partial)"));
        assert!(report.contains("~$0.250000 (estimated; may include recorded costs)"));
        assert!(report.contains("1 missing cost"));
    }

    #[test]
    fn timestamp_offsets_and_bad_dates() {
        assert_eq!(
            timestamp("2025-01-01T01:00:00+01:00"),
            timestamp("2025-01-01T00:00:00Z")
        );
        assert!(timestamp("2025-02-29T00:00:00Z").is_none());
        assert!(timestamp("bad").is_none());
    }
}
