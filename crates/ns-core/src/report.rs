//! Deterministic, best-effort reporting of the crew's persisted records.
use anyhow::{Context, Result};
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
fn line(e: &Event) -> String {
    format!(
        "- {} — {} / {} — **{}**: {}\n",
        clean(&e.time),
        clean(&e.agent),
        clean(&e.task),
        clean(&e.event),
        clean(&e.detail)
    )
}
fn row(out: &mut String, name: &str, value: impl std::fmt::Display) {
    out.push_str(&format!("| {name} | {value} |\n"));
}

/// Generate a Markdown report. `events.jsonl` is required; other inputs are optional.
pub fn generate(run: &Path, baseline_missed: Option<usize>) -> Result<String> {
    let path = run.join("events.jsonl");
    let input = fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let mut malformed = 0;
    let mut events = Vec::new();
    for l in input.lines() {
        match serde_json::from_str::<Event>(l) {
            Ok(e) => match timestamp(&e.time) {
                Some(t) => events.push((t, e)),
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
    accepted.sort_by_key(|v| field(v, &["mutant", "name"]).unwrap_or("").to_owned());
    accepted.dedup_by(|a, b| field(a, &["mutant", "name"]) == field(b, &["mutant", "name"]));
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
            probes.entry(e.task.clone()).or_insert(status);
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
        if ["accepted", "rejected", "integrated"].contains(&e.event.as_str()) {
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
    let compiled = count_probes
        .values()
        .filter(|p| p.as_str() == "Compiled")
        .count();
    let event_probe_count = events
        .iter()
        .filter(|(_, e)| e.event == "probe")
        .map(|(_, e)| &e.task)
        .collect::<BTreeSet<_>>()
        .len();
    let baseline = baseline_missed.map(|n| n.to_string()).unwrap_or_else(|| {
        if event_probe_count == 0 {
            format!(
                "at least {} (selected tasks; no probe events)",
                selected.len()
            )
        } else {
            format!("{} (unique probe events)", event_probe_count)
        }
    });
    let testable = if count_probes.is_empty() {
        "an unknown number of".to_owned()
    } else {
        format!("{compiled} observed testable")
    };
    let mut out = format!("# Morning report\n\nOvernight the crew killed {} of {testable} surviving mutants.\n\n{}\n\n", killed.len(), if killed.is_empty() { "The coffee has some work to do." } else { "Coffee tastes better with fewer survivors." });
    out.push_str("## Numbers\n\n| Measure | Value |\n| --- | --- |\n");
    row(
        &mut out,
        "Shift start",
        start
            .map(|(_, e)| clean(&e.time))
            .unwrap_or_else(|| "unknown".into()),
    );
    row(
        &mut out,
        "Shift end",
        end.map(|(_, e)| clean(&e.time))
            .unwrap_or_else(|| "not recorded".into()),
    );
    let duration = match (start, end) {
        (Some((a, _)), Some((b, _))) if b >= a => {
            format!("{}.{:03} seconds", (b - a) / 1000, (b - a) % 1000)
        }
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
    row(&mut out, "Resumes", count("resume"));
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
            out.push_str(&line(e));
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
        let task_id = field(v, &["key"])
            .and_then(|key| key.strip_prefix("mutant:"))
            .unwrap_or(name);
        let event_model = events
            .iter()
            .filter(|(_, e)| e.task == task_id)
            .find_map(|(_, e)| e.extra.get("model").and_then(Value::as_str));
        out.push_str(&format!(
            "- Mutant: {}; model: {}",
            clean(name),
            clean(
                field(v, &["model"])
                    .or(event_model)
                    .unwrap_or("not recorded")
            )
        ));
        for key in ["branch", "commit", "pr"] {
            if let Some(value) = field(v, &[key]) {
                out.push_str(&format!("; {key}: {}", clean(value)));
            }
        }
        out.push('\n');
    }
    out.push_str("\nIntegration events (task IDs are shown as recorded):\n");
    if count("integrated") == 0 {
        out.push_str("- None recorded.\n");
    }
    for (_, e) in &events {
        if e.event == "integrated" {
            out.push_str(&line(e));
        }
    }
    out.push_str("\n## What needs a human\n\nPRs/integrations to review:\n");
    if count("integrated") == 0 && !accepted.iter().any(|v| field(v, &["pr"]).is_some()) {
        out.push_str("- None recorded; integration status may be unknown.\n");
    }
    for v in &accepted {
        if let Some(pr) = field(v, &["pr"]) {
            out.push_str(&format!(
                "- {} — PR {}\n",
                clean(field(v, &["mutant", "name"]).unwrap_or("unknown")),
                clean(pr)
            ));
        }
    }
    for (_, e) in &events {
        if e.event == "integrated" {
            out.push_str(&line(e));
        }
    }
    out.push_str("\nProbe inventory (entries not known to be accepted; hashed task IDs cannot always be matched to mutant names):\n");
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
    let remaining: Vec<_> = probes
        .iter()
        .filter(|(name, _)| {
            !accepted_names.contains(name.as_str()) && !accepted_tasks.contains(name.as_str())
        })
        .collect();
    if remaining.is_empty() {
        out.push_str("- None identifiable from probe records.\n");
    }
    for (name, status) in remaining {
        out.push_str(&format!("- {} — {}\n", clean(name), clean(status)));
    }
    out.push_str("\nStuck or unfinished:\n");
    let shift_unfinished = events
        .iter()
        .rev()
        .find(|(_, e)| e.task == "shift" && (e.event == "start" || e.event == "finished"))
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
            clean(task)
        ));
    }
    for (_, e) in &events {
        if e.event == "pause" {
            out.push_str(&line(e));
        }
    }
    out.push_str("\n## What went wrong\n\n");
    let failures: Vec<_> = events
        .iter()
        .filter(|(_, e)| {
            ["failed", "judge_failed", "rejected"].contains(&e.event.as_str())
                || (e.event == "verdict" && category(&e.detail).is_some())
        })
        .collect();
    if failures.is_empty() && malformed == 0 && bad_accepted == 0 && !probe_error {
        out.push_str("- No failures or rejections recorded.\n");
    }
    for (_, e) in failures {
        out.push_str(&line(e));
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
    out.push_str("\n## Timeline\n\n");
    for (_, e) in &events {
        if !["started", "finished"].contains(&e.event.as_str()) || e.task == "shift" {
            out.push_str(&line(e));
        }
    }
    if events.is_empty() {
        out.push_str("- No valid events recorded.\n");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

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
            "1 of 1 observed testable",
            "| Survivors at start | 2",
            "| Not verifiable on this platform (NotCompiled / SuspectCfg; observed) | 1",
            "| Second-try kills (regardless of review) | 1",
            "resumed at step 2, 0 re-run",
            "accepted.jsonl missing",
            "| Malformed event lines | 1",
            "| Unknown events | 1",
            "| Duration (first start to last finish) | 20.000 seconds",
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
            "m9 — SuspectCfg",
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
        assert!(report.contains("0 of 1 observed testable"));
        assert!(report.contains("| Survivors at start | 1 (unique probe events)"));
        assert!(!report.contains("abc — selected but no terminal"));
        assert!(!report.contains("- abc — Compiled"));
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
