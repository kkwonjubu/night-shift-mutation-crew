//! Summary-only projections over the run's events for the one-page morning report.

use super::{clean, report_stats, task_display, Event};
use regex::Regex;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

/// The first lines of the one-page report: when the shift ran, and the longest stretch it
/// worked without a gap. Both come from the same clock the details file uses.
pub(super) fn when_lines(clock: &report_stats::Milestones) -> String {
    let mut out = String::from("## When\n\n");
    out.push_str(&format!(
        "- Started: {}; ended: {}.\n",
        clock.started.as_deref().unwrap_or("not recorded"),
        clock.ended.as_deref().unwrap_or("not recorded")
    ));
    match &clock.longest {
        Some((start, finish, length)) => out.push_str(&format!(
            "- Longest continuous work: {} ({start} to {finish}).\n\n",
            report_stats::length(*length)
        )),
        None => out.push_str("- Longest continuous work: not recorded.\n\n"),
    }
    out
}

#[derive(Default, Clone)]
pub(super) struct VerificationLine {
    pub target: String,
    check: Option<(bool, String)>,
    measured: Option<(u64, u64)>,
    measure_missing: Option<String>,
    flake: Option<u64>,
    flake_missing: Option<String>,
    pub reverted: usize,
    pub isolated: usize,
    pub replay_skips: usize,
    // Which step's last recorded result came from a verify-only re-run, so the summary can say so
    // per target: a re-run may replace the check while the flake check still comes from the shift.
    check_verify: bool,
    measure_verify: bool,
    flake_verify: bool,
}

pub(super) fn verification_lines(events: &[(i64, Event)]) -> Vec<VerificationLine> {
    let mut map = BTreeMap::<String, VerificationLine>::new();
    for (_, e) in events {
        let target = e
            .extra
            .get("target")
            .and_then(Value::as_str)
            .unwrap_or("fd")
            .to_owned();
        let line = map.entry(target.clone()).or_default();
        line.target = target;
        let rerun = e.extra.get("verify_only").and_then(Value::as_bool) == Some(true);
        match e.event.as_str() {
            "combined_checked" => {
                line.check = Some((true, clean(&e.detail)));
                line.check_verify = rerun;
            }
            "combined_failed" => {
                line.check = Some((false, clean(&e.detail)));
                line.check_verify = rerun;
            }
            // A re-run that did not check, measure or repeat the flake check does not erase a
            // result the shift itself recorded.
            "combined_not_run" => match e.extra.get("step").and_then(Value::as_str) {
                Some("check") if line.check.is_none() => {
                    line.check = Some((false, format!("not run: {}", clean(&e.detail))));
                    line.check_verify = rerun;
                }
                Some("measure") if line.measured.is_none() => {
                    line.measure_missing = Some(clean(&e.detail));
                    line.measure_verify = rerun;
                }
                Some("flake") if line.flake.is_none() => {
                    line.flake_missing = Some(clean(&e.detail));
                    line.flake_verify = rerun;
                }
                _ => {}
            },
            "combined_measured" => {
                let before = e.extra.get("baseline_missed").and_then(Value::as_u64);
                let after = e.extra.get("missed").and_then(Value::as_u64);
                if let (Some(before), Some(after)) = (before, after) {
                    line.measured = Some((before, after));
                    line.measure_missing = None;
                    line.measure_verify = rerun;
                }
            }
            "combined_measure_failed" => {
                if line.measured.is_none() {
                    line.measure_missing = Some(clean(&e.detail));
                    line.measure_verify = rerun;
                }
            }
            "flake_check" => {
                line.flake = Some(e.extra.get("passes").and_then(Value::as_u64).unwrap_or(0));
                line.flake_missing = None;
                line.flake_verify = rerun;
            }
            "combined_reverted" => line.reverted += 1,
            "combined_isolated" => line.isolated += 1,
            "combined_replay_skip" => line.replay_skips += 1,
            _ => {}
        }
    }
    map.into_values().collect()
}

pub(super) fn verification_line(events: &[(i64, Event)]) -> String {
    let lines = verification_lines(events);
    if lines.is_empty() {
        return "not recorded (no combined verification events)".to_owned();
    }
    lines
        .iter()
        .map(|line| {
            let mut parts = Vec::new();
            match &line.check {
                Some((true, _)) => parts.push("check passed".to_owned()),
                Some((false, why)) => parts.push(format!("check {why}")),
                None => parts.push("check not recorded".to_owned()),
            }
            if let Some((before, after)) = line.measured {
                parts.push(format!("measurement {before} → {after}"));
            } else if let Some(why) = &line.measure_missing {
                parts.push(format!("measurement not run: {why}"));
            } else {
                parts.push("measurement not recorded".to_owned());
            }
            if let Some(passes) = line.flake {
                parts.push(format!("flake {passes} pass(es)"));
            } else if let Some(why) = &line.flake_missing {
                parts.push(format!("flake not run: {why}"));
            } else {
                parts.push("flake not recorded".to_owned());
            }
            if line.reverted > 0 {
                parts.push(format!("{} reverted", line.reverted));
            }
            if line.isolated > 0 {
                parts.push(format!("{} isolated", line.isolated));
            }
            if line.replay_skips > 0 {
                parts.push(format!("{} replay skip(s)", line.replay_skips));
            }
            let mut rerun = Vec::new();
            if line.check_verify {
                rerun.push("check");
            }
            if line.measure_verify {
                rerun.push("measurement");
            }
            if line.flake_verify {
                rerun.push("flake");
            }
            let from_rerun = if rerun.is_empty() {
                String::new()
            } else {
                format!(" [verify-only re-run: {}]", rerun.join(", "))
            };
            format!("{}: {}{from_rerun}", clean(&line.target), parts.join(", "))
        })
        .collect::<Vec<_>>()
        .join("; ")
}

pub(super) fn verify_only_identity_matched(events: &[(i64, Event)]) -> Option<bool> {
    for (_, event) in events {
        if event.event == "verify_only"
            && event.extra.get("phase").and_then(Value::as_str) == Some("start")
        {
            return event.extra.get("identity_matched").and_then(Value::as_bool);
        }
    }
    None
}

pub(super) fn verify_only_window(events: &[(i64, Event)]) -> Option<(String, String)> {
    let mut start = None;
    let mut finish = None;
    for (_, e) in events {
        if e.event != "verify_only" {
            continue;
        }
        let at = e
            .extra
            .get("started_at")
            .and_then(Value::as_str)
            .map(clean)
            .unwrap_or_else(|| clean(&e.time));
        match e.extra.get("phase").and_then(Value::as_str) {
            Some("start") => start = Some(at),
            Some("finished") => finish = Some(clean(&e.time)),
            _ => {}
        }
    }
    start.map(|start| (start, finish.unwrap_or_else(|| "not finished".to_owned())))
}

/// One clause per pull request the crew merged after reading the quality gate, taken from the
/// `sonar_gate` and `sonar_merged` events: "pull request #26: gate OK on the first read, merged by
/// the crew". Empty when the crew merged nothing.
pub(super) fn sonar_merge_line(events: &[(i64, Event)]) -> String {
    let mut clauses: Vec<(u64, String)> = Vec::new();
    for (index, (_, merged)) in events.iter().enumerate() {
        if merged.event != "sonar_merged"
            || merged.extra.get("result").and_then(Value::as_str) != Some("merged")
        {
            continue;
        }
        let target = merged.extra.get("target").and_then(Value::as_str);
        let same_target = |e: &Event| match target {
            Some(target) => e.extra.get("target").and_then(Value::as_str) == Some(target),
            None => true,
        };
        let gate = events[..index]
            .iter()
            .rev()
            .map(|(_, e)| e)
            .find(|e| e.event == "sonar_gate" && same_target(e));
        let fixes = events[..index]
            .iter()
            .filter(|(_, e)| {
                e.event == "sonar_fix"
                    && e.extra.get("result").and_then(Value::as_str) == Some("committed")
                    && same_target(e)
            })
            .count();
        let gate_text = match gate {
            None => "gate result not recorded".to_owned(),
            Some(gate) => {
                let status = gate
                    .extra
                    .get("gate_status")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let rounds = gate
                    .extra
                    .get("rounds")
                    .and_then(Value::as_u64)
                    .map(|n| n as usize)
                    .unwrap_or(fixes);
                match status {
                    "" => "gate result not recorded".to_owned(),
                    "OK" | "PASSED" if rounds == 0 => "gate OK on the first read".to_owned(),
                    "OK" | "PASSED" => format!("gate OK after {rounds} fix round(s)"),
                    other => format!("gate {other}"),
                }
            }
        };
        let pr = merged.extra.get("pr").and_then(Value::as_u64).unwrap_or(0);
        let named = if pr == 0 {
            "a pull request".to_owned()
        } else {
            format!("pull request #{pr}")
        };
        let clause = format!("{named}: {gate_text}, merged by the crew");
        match clauses.iter_mut().find(|(seen, _)| *seen == pr) {
            Some((_, text)) => *text = clause,
            None => clauses.push((pr, clause)),
        }
    }
    clauses
        .into_iter()
        .map(|(_, clause)| clause)
        .collect::<Vec<_>>()
        .join("; ")
}

#[derive(Default)]
pub(super) struct AttemptPermission {
    pub task: String,
    pub attempt: String,
    pub model: String,
    pub session: String,
    pub auto: String,
    pub denied: String,
    pub bypass: bool,
    pub degraded: bool,
    pub kinds: String,
}

pub(super) fn value_text(e: &Event, key: &str) -> String {
    match e.extra.get(key) {
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::String(s)) => clean(s),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Null) | None => "not recorded".to_owned(),
        Some(other) => clean(&other.to_string()),
    }
}

type KindKey = (String, String, String, String);
type KindCount = (u64, bool);

fn kind_rows(events: &[(i64, Event)]) -> Vec<(KindKey, KindCount)> {
    let mut map = BTreeMap::<KindKey, KindCount>::new();
    for (_, e) in events {
        if e.event != "permission_kind" {
            continue;
        }
        let task = clean(&e.task);
        let attempt = value_text(e, "attempt");
        let capability = e
            .extra
            .get("capability")
            .and_then(Value::as_str)
            .map(clean)
            .unwrap_or_else(|| "unknown".to_owned());
        let shape = e
            .extra
            .get("shape")
            .and_then(Value::as_str)
            .map(clean)
            .unwrap_or_else(|| "not recorded".to_owned());
        let count = e.extra.get("count").and_then(Value::as_u64).unwrap_or(0);
        // A request the mode refused is one the report must call unexpected, whatever the
        // shape says: the decision already used the shared classifier on that request.
        let expected = e.extra.get("refused").and_then(Value::as_bool) != Some(true)
            && crate::permission::expected(&capability, &shape);
        let entry = map
            .entry((task, attempt, capability, shape))
            .or_insert((0, true));
        entry.0 = entry.0.saturating_add(count);
        entry.1 = entry.1 && expected;
    }
    map.into_iter().collect()
}

/// The crew records the capability and a short command shape, not the working directory, so the
/// report judges each kind with `permission::expected`: reading, searching, compiling and a
/// command whose paths stay inside the attempt's own copy or its own temporary folder are
/// expected, and an absolute path anywhere else (`/tmp`, `/private/tmp`, `/Users`, …) is not. A
/// refused request is listed with its reason.
pub(super) fn permission_attempts(events: &[(i64, Event)]) -> Vec<AttemptPermission> {
    let kinds = kind_rows(events);
    events
        .iter()
        .filter(|(_, e)| e.event == "tirion_attempt")
        .map(|(_, e)| {
            let attempt = value_text(e, "attempt");
            let mut own: Vec<String> = kinds
                .iter()
                .filter(|((task, kind_attempt, _, _), _)| {
                    *task == clean(&e.task) && *kind_attempt == attempt
                })
                .map(|((_, _, capability, shape), (count, expected))| {
                    format!(
                        "{}{capability} '{shape}' x{count}",
                        if *expected { "" } else { "unexpected " }
                    )
                })
                .collect();
            own.extend(
                events
                    .iter()
                    .filter(|(_, r)| {
                        r.event == "permission_refused"
                            && clean(&r.task) == clean(&e.task)
                            && value_text(r, "attempt") == attempt
                    })
                    .map(|(_, r)| {
                        format!(
                            "refused {} '{}' x{}: {}",
                            value_text(r, "capability"),
                            value_text(r, "shape"),
                            value_text(r, "count"),
                            value_text(r, "reason")
                        )
                    }),
            );
            AttemptPermission {
                task: clean(&e.task),
                attempt,
                model: value_text(e, "model"),
                session: value_text(e, "session_id"),
                auto: value_text(e, "auto_approved"),
                denied: value_text(e, "permission_denied"),
                bypass: e.extra.get("approval_bypass").and_then(Value::as_bool) == Some(true),
                degraded: e.extra.get("sandbox_degraded").and_then(Value::as_bool) == Some(true),
                kinds: if own.is_empty() {
                    "kind not recorded".to_owned()
                } else {
                    own.join(", ")
                },
            }
        })
        .collect()
}

pub(super) fn permission_line(events: &[(i64, Event)]) -> String {
    let attempts: Vec<&Event> = events
        .iter()
        .filter(|(_, e)| e.event == "tirion_attempt")
        .map(|(_, e)| e)
        .collect();
    if attempts.is_empty() {
        return "no writer attempts recorded".to_owned();
    }
    let mut auto_total = 0u64;
    let mut with_auto = 0usize;
    let mut reported = 0usize;
    let mut refused = 0usize;
    let mut bypass = Vec::new();
    let mut degraded = Vec::new();
    for e in &attempts {
        let auto = e.extra.get("auto_approved").and_then(Value::as_u64);
        if auto.is_some() {
            reported += 1;
        }
        if let Some(n) = auto {
            auto_total = auto_total.saturating_add(n);
            if n > 0 {
                with_auto += 1;
            }
        }
        if e.extra.get("exit_classification").and_then(Value::as_str) == Some("permission_fail") {
            refused += 1;
        }
        let session = value_text(e, "session_id");
        if e.extra.get("approval_bypass").and_then(Value::as_bool) == Some(true) {
            bypass.push(session.clone());
        }
        if e.extra.get("sandbox_degraded").and_then(Value::as_bool) == Some(true) {
            degraded.push(session);
        }
    }
    let capabilities = allowed_groups(events);
    let groups: usize = capabilities
        .iter()
        .map(|(_, totals)| totals.counts.len())
        .sum();
    // A request the mode refused is recorded with its kind and reason, so the line counts those
    // requests as well as the attempts the older fail-on-ask mode ended.
    let refused_requests = refused_kinds(events);
    let refused_total = refused as u64 + refused_requests.iter().map(|(_, n)| *n).sum::<u64>();
    let refused_text = if refused_requests.is_empty() {
        refused_total.to_string()
    } else {
        format!(
            "{} ({})",
            refused_total,
            refused_requests
                .iter()
                .map(|(capability, count)| format!("{capability} {count}"))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    let mut exceptions = Vec::new();
    if !bypass.is_empty() {
        exceptions.push(format!("approval bypass in session {}", bypass.join(", ")));
    }
    if !degraded.is_empty() {
        exceptions.push(format!(
            "degraded sandbox in session {}",
            degraded.join(", ")
        ));
    }
    let exception_text = if exceptions.is_empty() {
        "none".to_owned()
    } else {
        exceptions.join("; ")
    };
    if auto_total == 0 {
        if reported == 0 {
            return format!(
                "permission approvals not recorded in {} attempt(s); refused {refused_text}; exceptions: {exception_text}",
                attempts.len()
            );
        }
        return format!(
            "none allowed without a person in {} attempt(s); refused {refused_text}; exceptions: {exception_text}",
            attempts.len()
        );
    }
    // A run recorded before the per-kind rows existed carries only the count: say so instead
    // of printing an empty group list.
    if groups == 0 {
        return format!(
            "{} request(s) allowed without a person in {} of {} attempt(s); groups not recorded for this run; refused {refused_text}; exceptions: {exception_text}",
            auto_total,
            with_auto,
            attempts.len()
        );
    }
    let (shown, planned) = shown_groups(&capabilities);
    let text = shown
        .iter()
        .map(|(capability, parts)| format!("{capability}: {}", parts.join(", ")))
        .collect::<Vec<_>>()
        .join("; ");
    let more = if groups > planned {
        format!(" ({} more group(s) in the details file)", groups - planned)
    } else {
        String::new()
    };
    format!(
        "{} request(s) allowed without a person in {} of {} attempt(s); by kind: {text}{more}; refused {refused_text}; exceptions: {exception_text}",
        auto_total,
        with_auto,
        attempts.len()
    )
}

/// How many requests the mode refused, by capability, from the events the crew records.
fn refused_kinds(events: &[(i64, Event)]) -> Vec<(String, u64)> {
    let mut map = BTreeMap::<String, u64>::new();
    for (_, e) in events {
        if e.event != "permission_refused" {
            continue;
        }
        let capability = e
            .extra
            .get("capability")
            .and_then(Value::as_str)
            .map(clean)
            .unwrap_or_else(|| "unknown".to_owned());
        let count = e.extra.get("count").and_then(Value::as_u64).unwrap_or(0);
        let entry = map.entry(capability).or_insert(0);
        *entry = entry.saturating_add(count);
    }
    map.into_iter().collect()
}

/// A short run's groups fit on one page: a program-level group is a few words, so twenty still
/// read as two lines and the summary can name every one of them. A long night records about
/// forty command prefixes, which collapse to more groups than that; then the largest six are
/// named here and the rest stay one line per attempt in the details file.
const SHOWN_GROUPS: usize = 20;

#[derive(Default)]
struct GroupTotals {
    // Program, requests, whether every row for it was an expected kind, and how many of
    // those requests named a path outside the attempt.
    counts: Vec<(String, u64, bool, u64)>,
    total: u64,
}

fn allowed_groups(events: &[(i64, Event)]) -> Vec<(String, GroupTotals)> {
    let mut map = BTreeMap::<String, GroupTotals>::new();
    for ((_, _, capability, shape), (count, expected)) in kind_rows(events) {
        let program = program_name(&shape);
        let entry = map.entry(capability).or_default();
        entry.total = entry.total.saturating_add(count);
        match entry
            .counts
            .iter_mut()
            .find(|(name, _, _, _)| *name == program)
        {
            Some((_, seen, settled, unexpected)) => {
                *seen = seen.saturating_add(count);
                *settled = *settled && expected;
                *unexpected = unexpected.saturating_add(if expected { 0 } else { count });
            }
            None => entry
                .counts
                .push((program, count, expected, if expected { 0 } else { count })),
        }
    }
    let mut capabilities: Vec<(String, GroupTotals)> = map.into_iter().collect();
    for (_, totals) in capabilities.iter_mut() {
        totals
            .counts
            .sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    }
    capabilities.sort_by(|a, b| b.1.total.cmp(&a.1.total).then_with(|| a.0.cmp(&b.0)));
    capabilities
}

fn shown_groups(capabilities: &[(String, GroupTotals)]) -> (Vec<(String, Vec<String>)>, usize) {
    let weight: BTreeMap<&str, u64> = capabilities
        .iter()
        .map(|(capability, totals)| (capability.as_str(), totals.total))
        .collect();
    let mut picked = Vec::<(String, String, u64)>::new();
    let mut round = 0;
    while picked.len() < SHOWN_GROUPS {
        let before = picked.len();
        for (capability, totals) in capabilities {
            if picked.len() == SHOWN_GROUPS {
                break;
            }
            if let Some((program, count, _, _)) = totals.counts.get(round) {
                picked.push((capability.clone(), program.clone(), *count));
            }
        }
        if picked.len() == before {
            break;
        }
        round += 1;
    }
    let planned = picked.len();
    picked.sort_by(|a, b| {
        weight[b.0.as_str()]
            .cmp(&weight[a.0.as_str()])
            .then_with(|| b.2.cmp(&a.2))
            .then_with(|| a.1.cmp(&b.1))
    });
    let mut rendered: Vec<(String, Vec<String>)> = Vec::new();
    for (capability, program, count) in &picked {
        let part = format!("{program} ×{count}");
        match rendered.last_mut() {
            Some((last, parts)) if last == capability => parts.push(part),
            _ => rendered.push((capability.clone(), vec![part])),
        }
    }
    (rendered, planned)
}

/// What "unexpected" means, and how much of the night was unexpected.
pub(super) fn unexpected_line(events: &[(i64, Event)]) -> String {
    if !events.iter().any(|(_, e)| e.event == "tirion_attempt") {
        return String::new();
    }
    let what = "Unexpected means a capability or path the crew does not expect a test-writing task to need: read, search, compiler and build work is expected, and so is a command that stays inside the attempt's own copy or its own temporary folder, while a command that names another absolute path such as /tmp or /Users is not";
    let capabilities = allowed_groups(events);
    let groups: usize = capabilities
        .iter()
        .map(|(_, totals)| totals.counts.len())
        .sum();
    let mut named: Vec<(String, String, u64, u64)> = Vec::new();
    for (capability, totals) in &capabilities {
        for (program, seen, _, unexpected) in &totals.counts {
            if *unexpected > 0 {
                named.push((capability.clone(), program.clone(), *unexpected, *seen));
            }
        }
    }
    named.sort_by(|a, b| {
        b.2.cmp(&a.2)
            .then_with(|| a.0.cmp(&b.0))
            .then_with(|| a.1.cmp(&b.1))
    });
    if groups == 0 {
        return format!(
            "{what}. Groups were not recorded for this run, so none can be told apart."
        );
    }
    // Name the groups a team would restrict, so the summary answers which requests were
    // unexpected instead of only how many groups there were.
    let list = named
        .iter()
        .map(|(capability, program, unexpected, seen)| {
            format!("{capability} {program} {unexpected} of {seen} request(s)")
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "{what}. {} of {groups} group(s) were unexpected: {list}; the details file lists each per attempt.",
        named.len()
    )
}

/// Why a target's check, measurement and flake check had nothing to run. The crew records
/// "no combined branch" without saying why; the events do: no task of that target was ever
/// selected, so the crew never made a branch to check.
pub(super) fn unverified_reason_lines(events: &[(i64, Event)]) -> Vec<String> {
    let mut targets = BTreeSet::new();
    for (_, e) in events {
        if e.event == "combined_not_run"
            && e.extra.get("reason").and_then(Value::as_str) == Some("no combined branch")
        {
            if let Some(target) = e.extra.get("target").and_then(Value::as_str) {
                targets.insert(clean(target));
            }
        }
    }
    let mut selected = BTreeMap::<String, usize>::new();
    let mut compiled = BTreeMap::<String, u64>::new();
    let mut end: Option<(String, u64)> = None;
    for (_, e) in events {
        let target = e.extra.get("target").and_then(Value::as_str).map(clean);
        match e.event.as_str() {
            "selected" => {
                if let Some(target) = target {
                    *selected.entry(target).or_default() += 1;
                }
            }
            "target_discovery" => {
                if let (Some(target), Some(n)) =
                    (target, e.extra.get("compiled").and_then(Value::as_u64))
                {
                    compiled.insert(target, n);
                }
            }
            "finished" if e.task == "shift" => {
                if let Some(why) = e.extra.get("ended_by").and_then(Value::as_str) {
                    end = Some((
                        clean(why),
                        e.extra.get("tasks").and_then(Value::as_u64).unwrap_or(0),
                    ));
                }
            }
            _ => {}
        }
    }
    targets
        .into_iter()
        .filter(|target| selected.get(target).copied().unwrap_or(0) == 0)
        .map(|target| {
            let ended = match &end {
                Some((why, 0)) => format!("before the run ended ({why})"),
                Some((why, tasks)) => {
                    format!("before the run ended ({why}, after {tasks} task(s))")
                }
                None => "before the run ended".to_owned(),
            };
            let found = match compiled.get(&target) {
                Some(n) => format!("discovery found {n} compiled {target} survivor(s) and none was selected"),
                None => format!("no {target} task was selected"),
            };
            format!(
                "- {target}: no combined branch existed: no {target} task was attempted {ended}; {found}, so the check, measurement and flake check had nothing to run."
            )
        })
        .collect()
}

/// The stored shape is a command prefix, not a program name. The summary names the program
/// only, so a night of forty prefixes reads as a handful of groups.
fn program_name(shape: &str) -> String {
    static PROGRAMS: OnceLock<Regex> = OnceLock::new();
    let known = PROGRAMS.get_or_init(|| {
        Regex::new(
            r"\b(rmdir|mkdir|mktemp|rustup|rustc|cargo|chgrp|chmod|touch|grep|find|head|tail|stat|node|npm|bash|sed|cat|git|rm|mv|cp|ls|sh)\b",
        )
        .expect("valid program pattern")
    });
    if let Some(found) = known.find(shape) {
        return found.as_str().to_owned();
    }
    // No known program in the text: fall back to the first word that is neither a leading
    // assignment nor shell scaffolding, so "cd X && touch Y" answers "touch".
    for raw in shape.split(|c: char| c.is_whitespace() || ";|&(){}".contains(c)) {
        let token = raw.trim_matches(|c: char| {
            ['"', '\'', '$', '`', '\\', '(', ')', '{', '}', ';'].contains(&c)
        });
        if token.is_empty() || assignment(token) || scaffolding(token) {
            continue;
        }
        if let Some(name) = token.rsplit('/').next().filter(|name| !name.is_empty()) {
            return name.chars().take(32).collect();
        }
    }
    "unknown".to_owned()
}

// A leading NAME=value token says nothing about the program that runs.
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
        "cd" | "export"
            | "set"
            | "sudo"
            | "env"
            | "then"
            | "do"
            | "if"
            | "while"
            | "for"
            | "done"
            | "fi"
            | "echo"
            | "printf"
            | "true"
            | "false"
    )
}

pub(super) fn longest_attempt(events: &[(i64, Event)], names: &BTreeMap<String, String>) -> String {
    let attempts: Vec<&Event> = events
        .iter()
        .filter(|(_, e)| e.event == "tirion_attempt")
        .map(|(_, e)| e)
        .collect();
    let Some(longest) = attempts.iter().max_by(|a, b| {
        a.extra
            .get("wall_seconds")
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
            .partial_cmp(
                &b.extra
                    .get("wall_seconds")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0),
            )
            .unwrap_or(std::cmp::Ordering::Equal)
    }) else {
        return "longest writer attempt: none recorded".to_owned();
    };
    let attempt = longest.extra.get("attempt").and_then(Value::as_u64);
    let session = value_text(longest, "session_id");
    let classification = longest
        .extra
        .get("exit_classification")
        .and_then(Value::as_str)
        .unwrap_or("success");
    let settled = events.iter().any(|(_, e)| {
        e.event == "writer_settled"
            && e.task == longest.task
            && attempt.is_none_or(|n| e.extra.get("attempt").and_then(Value::as_u64) == Some(n))
            && (session == "not recorded" || value_text(e, "session_id") == session)
    });
    let ending = if settled {
        "settled after leftover background work".to_owned()
    } else if classification == "timeout" {
        "timed out".to_owned()
    } else if classification == "success" {
        "finished".to_owned()
    } else {
        format!("ended: {classification}")
    };
    let seconds = longest
        .extra
        .get("wall_seconds")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    format!(
        "longest writer attempt: {} — {} ({}, attempt {}; session {})",
        report_stats::seconds((seconds * 1000.0).round() as i64),
        ending,
        task_display(&longest.task, names),
        attempt
            .map(|n| n.to_string())
            .unwrap_or_else(|| "not recorded".to_owned()),
        session
    )
}

/// A night can accept dozens of tests — too many to read one by one. The details file keeps the
/// per-test list; the summary counts the accepted tests by the file each test was written in and
/// names the files whose test the reviewer flagged once before it passed.
pub(super) fn accepted_by_file(accepted: &[Value], flagged_once: &BTreeSet<&str>) -> String {
    const SHOWN_FILES: usize = 6;
    let mut counts = BTreeMap::<String, u64>::new();
    let mut flagged = BTreeSet::<String>::new();
    for record in accepted {
        let mut files: Vec<String> = record
            .get("test_files")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(clean)
                    .filter(|file| !file.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        if files.is_empty() {
            files.push("file not recorded".to_owned());
        }
        let flagged_this = record
            .get("key")
            .and_then(Value::as_str)
            .and_then(|key| key.strip_prefix("mutant:"))
            .is_some_and(|id| flagged_once.contains(id));
        for file in files {
            *counts.entry(file.clone()).or_insert(0) += 1;
            if flagged_this {
                flagged.insert(file);
            }
        }
    }
    let mut rows: Vec<(String, u64)> = counts.into_iter().collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut shown: Vec<String> = rows
        .iter()
        .take(SHOWN_FILES)
        .map(|(file, count)| format!("{file} ×{count}"))
        .collect();
    if rows.len() > SHOWN_FILES {
        shown.push(format!(
            "{} more file(s) in the details file",
            rows.len() - SHOWN_FILES
        ));
    }
    let flagged_text = if flagged.is_empty() {
        "no accepted test was flagged before passing".to_owned()
    } else {
        format!(
            "flagged once before passing: {}",
            flagged.into_iter().collect::<Vec<_>>().join(", ")
        )
    };
    format!(
        "Accepted by file (a test that touched two files counts in both): {}; {flagged_text}; the per-test list is in the details file.",
        shown.join(", ")
    )
}

pub(super) fn resume_reruns(
    events: &[(i64, Event)],
    names: &BTreeMap<String, String>,
) -> Vec<String> {
    let mut finished_at = BTreeMap::<String, BTreeMap<String, usize>>::new();
    let mut resumes = BTreeMap::<String, Vec<usize>>::new();
    let mut reruns = BTreeSet::new();
    for (index, (_, e)) in events.iter().enumerate() {
        match e.event.as_str() {
            "finished" => {
                finished_at
                    .entry(e.task.clone())
                    .or_default()
                    .insert(clean(&e.detail), index);
            }
            "resume" => resumes.entry(e.task.clone()).or_default().push(index),
            "started" => {
                let stage = clean(&e.detail);
                let finished = finished_at
                    .get(&e.task)
                    .and_then(|stages| stages.get(&stage))
                    .copied();
                let resumed = resumes.get(&e.task).is_some_and(|items| {
                    items
                        .iter()
                        .any(|r| finished.is_some_and(|f| *r > f && *r < index))
                });
                if finished.is_some() && resumed {
                    reruns.insert(format!("{}: {}", task_display(&e.task, names), stage));
                }
            }
            _ => {}
        }
    }
    reruns.into_iter().collect()
}
