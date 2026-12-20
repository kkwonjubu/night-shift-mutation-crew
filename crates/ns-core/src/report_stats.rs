//! Event-derived timing and per-target report summaries.
use super::{clean, field, short_id, task_display, Event};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

type Events = [(i64, Event)];
type Interval = (i64, i64);

fn union(mut spans: Vec<Interval>) -> Vec<Interval> {
    spans.sort_unstable();
    let mut merged: Vec<Interval> = Vec::new();
    for (a, b) in spans {
        if b < a {
            continue;
        }
        if let Some(last) = merged.last_mut() {
            if a <= last.1 {
                last.1 = last.1.max(b);
                continue;
            }
        }
        merged.push((a, b));
    }
    merged
}
fn duration(spans: &[Interval]) -> i64 {
    spans.iter().map(|(a, b)| b - a).sum()
}
pub(super) fn seconds(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    if s >= 3600 {
        format!("{} h {} min", s / 3600, (s % 3600) / 60)
    } else if s >= 60 {
        format!("{} min {} s", s / 60, s % 60)
    } else {
        format!("{s} s")
    }
}

// Hour-scale durations keep the seconds tail, so 6 h 41 min 39 s does not read as 6 h 41 min.
pub(super) fn length(ms: i64) -> String {
    let whole = ms.max(0);
    if whole >= 3_600_000 && whole / 1000 % 60 != 0 {
        format!("{} {} s", seconds(whole), whole / 1000 % 60)
    } else {
        seconds(whole)
    }
}

pub(super) fn stop_event(e: &Event) -> bool {
    ["budget_stop", "stop", "disk_stop", "judge_stop"].contains(&e.event.as_str())
}
fn value(e: &Event, key: &str) -> Option<String> {
    e.extra.get(key).and_then(Value::as_str).map(str::to_owned)
}

// Each restart bounds evidence of process activity. Never bridge the gap.
fn sessions(events: &Events) -> (Vec<Interval>, i64) {
    let Some((first, _)) = events.first() else {
        return (Vec::new(), 0);
    };
    let mut begin = *first;
    let mut spans = Vec::new();
    let mut downtime = 0;
    for (i, (t, e)) in events.iter().enumerate() {
        if i > 0
            && e.task == "shift"
            && e.event == "start"
            && e.detail.contains("continuing existing run")
        {
            let previous = events[i - 1].0;
            spans.push((begin, previous));
            downtime += (t - previous).max(0);
            begin = *t;
        }
    }
    spans.push((begin, events.last().expect("nonempty").0));
    (spans, downtime)
}
fn task_spans(events: &Events, sessions: &[Interval]) -> BTreeMap<String, Vec<Interval>> {
    let mut bounds = BTreeMap::<String, (i64, i64)>::new();
    for (t, e) in events {
        if e.event == "selected" {
            bounds.entry(e.task.clone()).or_insert((*t, *t));
        }
        if let Some(span) = bounds.get_mut(&e.task) {
            span.1 = *t;
        }
    }
    bounds
        .into_iter()
        .map(|(task, (a, b))| {
            let spans = sessions
                .iter()
                .filter_map(|&(s, e)| {
                    let (start, end) = (a.max(s), b.min(e));
                    (start <= end).then_some((start, end))
                })
                .collect();
            (task, spans)
        })
        .collect()
}
fn longest_stretch(events: &Events, sessions: &[Interval], spans: &[Interval]) -> Option<Interval> {
    let mut stretches = Vec::new();
    for &(start, end) in sessions {
        let mut pieces: Vec<_> = spans
            .iter()
            .filter_map(|&(a, b)| {
                let (a, b) = (a.max(start), b.min(end));
                (a <= b).then_some((a, b))
            })
            .collect();
        pieces.sort_unstable();
        let mut current: Option<Interval> = None;
        for (a, b) in pieces {
            if let Some((_, last_end)) = current {
                let interrupted = events.iter().any(|(t, e)| {
                    *t >= last_end
                        && *t <= a
                        && (e.event == "idle_start"
                            || (e.task == "shift"
                                && (e.event == "resume"
                                    || e.event == "finished"
                                    || stop_event(e)
                                    || (e.event == "start"
                                        && e.detail.contains("continuing existing run")))))
                });
                if a - last_end <= 60_000 && !interrupted {
                    current.as_mut().expect("current stretch").1 = last_end.max(b);
                    continue;
                }
                stretches.push(current.expect("current stretch"));
            }
            current = Some((a, b));
        }
        stretches.extend(current);
    }
    stretches.into_iter().max_by_key(|&(a, b)| b - a)
}

/// The shift's first start, its end and its longest continuous stretch. The one-page
/// summary and the details file read the same clock through this.
pub(super) struct Milestones {
    pub started: Option<String>,
    pub ended: Option<String>,
    pub ended_index: Option<usize>,
    pub longest: Option<(String, String, i64)>,
}

pub(super) fn milestones(events: &Events) -> Milestones {
    let (sessions, _) = sessions(events);
    let tasks = task_spans(events, &sessions);
    let started = events
        .iter()
        .find(|(_, e)| e.task == "shift" && e.event == "start")
        .map(|(_, e)| clean(&e.time));
    let latest_start = events
        .iter()
        .rev()
        .find(|(_, e)| e.task == "shift" && e.event == "start")
        .map(|(t, _)| *t);
    let ended_index = events
        .iter()
        .enumerate()
        .rev()
        .find(|(_, (t, e))| {
            e.task == "shift"
                && (e.event == "finished" || e.event == "start" || stop_event(e))
                && e.event != "start"
                && latest_start.is_none_or(|start| *t >= start)
        })
        .map(|(index, _)| index);
    let ended = ended_index.map(|index| clean(&events[index].1.time));
    let longest = if tasks.is_empty() {
        None
    } else {
        let spans: Vec<Interval> = tasks.values().flatten().copied().collect();
        longest_stretch(events, &sessions, &spans).map(|(a, b)| {
            let at = |t: i64| {
                events
                    .iter()
                    .find(|(at, _)| *at == t)
                    .map(|(_, e)| clean(&e.time))
                    .unwrap_or_else(|| "not recorded".to_owned())
            };
            (at(a), at(b), b - a)
        })
    };
    Milestones {
        started,
        ended,
        ended_index,
        longest,
    }
}

fn idle(events: &Events, sessions: &[Interval]) -> BTreeMap<String, i64> {
    let mut result = BTreeMap::new();
    let mut start = None;
    for (t, e) in events {
        if e.event == "idle_start" {
            start = Some(*t);
        }
        if e.event == "idle_end" {
            let begin = start.take().or_else(|| {
                e.extra
                    .get("seconds")
                    .and_then(Value::as_f64)
                    .filter(|s| s.is_finite() && *s >= 0.0 && *s < i64::MAX as f64 / 1000.0)
                    .map(|s| *t - (s * 1000.0).round() as i64)
            });
            if let Some(begin) = begin {
                let spans: Vec<_> = sessions
                    .iter()
                    .filter_map(|&(a, b)| {
                        let (a, b) = (a.max(begin), b.min(*t));
                        (a <= b).then_some((a, b))
                    })
                    .collect();
                *result
                    .entry(value(e, "reason").unwrap_or_else(|| "not recorded".into()))
                    .or_default() += duration(&spans);
            }
        }
    }
    result
}

pub struct Summary {
    pub top: String,
    pub targets: String,
}
pub fn end_decision(end: Option<&Event>) -> Option<&'static str> {
    match end
        .and_then(|e| e.extra.get("ended_by"))
        .and_then(Value::as_str)
    {
        Some("list") => Some("The work list is complete; decide whether to add more tasks."),
        Some("max_tasks") => {
            Some("The task limit was reached; decide whether to raise it and continue.")
        }
        Some("work_time") => {
            Some("The work clock expired; decide whether to schedule more work time.")
        }
        Some("budget") => {
            Some("Omega budget stopped the run; decide whether to increase the budget and resume.")
        }
        Some("disk") => {
            Some("Disk space stopped the run; free space and decide whether to resume.")
        }
        Some("judge_errors") => {
            Some("Judge errors stopped the run; investigate and decide whether to resume.")
        }
        Some("error") => {
            Some("An error stopped the run; investigate and decide whether to resume.")
        }
        Some("stop") => Some("The run was stopped; decide whether to resume."),
        _ => None,
    }
}
fn ending(end: Option<&Event>) -> &'static str {
    if let Some(e) = end {
        match e.event.as_str() {
            "budget_stop" => return "ended early: Omega budget",
            "stop" => return "ended early: stop requested",
            "disk_stop" => return "ended early: disk space",
            "judge_stop" => return "ended early: judge errors",
            _ => {}
        }
    }
    match end
        .and_then(|e| e.extra.get("ended_by"))
        .and_then(Value::as_str)
    {
        Some("list") => "ended: work list completed",
        Some("max_tasks") => "ended: task limit",
        Some("work_time") => "ended: work clock",
        Some("stop") => "ended early: stop requested",
        Some("budget") => "ended early: Omega budget",
        Some("disk") => "ended early: disk space",
        Some("judge_errors") => "ended early: judge errors",
        Some("error") => "ended early: error",
        _ => "not recorded",
    }
}

pub fn summarize(
    run: &Path,
    events: &Events,
    accepted: &[Value],
    names: &BTreeMap<String, String>,
    baseline: Option<usize>,
) -> Summary {
    let (sessions, downtime) = sessions(events);
    let tasks = task_spans(events, &sessions);
    let all = union(tasks.values().flatten().copied().collect());
    let clock = milestones(events);
    let idle = idle(events, &sessions);
    let first = clock.started.as_deref();
    let end = clock.ended_index.map(|index| &events[index]);
    let mut top = format!(
        "## Time and ending\n\n- First start: {}\n- End: {}\n",
        first.unwrap_or("not recorded"),
        end.map(|(_, e)| clean(&e.time))
            .unwrap_or_else(|| "not recorded".into())
    );
    // Track outcomes separately from incidental events, preserving the first event's order.
    let mut outcomes = BTreeMap::<&str, (usize, bool, bool)>::new();
    for (index, (_, e)) in events.iter().enumerate() {
        if e.task == "shift" || e.task.is_empty() {
            continue;
        }
        let state = outcomes.entry(&e.task).or_insert((index, false, false));
        match e.event.as_str() {
            "selected" => state.1 = true,
            "failed" | "task_failed" | "judge_failed" | "rejected" => state.2 = true,
            "skipped" if state.1 => state.2 = true,
            "accepted" | "integrated" => state.2 = false,
            _ => {}
        }
    }
    let mut failed: Vec<_> = outcomes.into_iter().filter(|(_, state)| state.2).collect();
    failed.sort_by_key(|(_, state)| state.0);
    if failed.is_empty() {
        top.push_str("- Failed or rejected tasks: none\n");
    } else {
        top.push_str(&format!(
            "- Failed or rejected tasks: {} — {}\n",
            failed.len(),
            failed
                .iter()
                .map(|(id, _)| short_id(id))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    // Permission evidence is per attempt; a field the result did not report stays not recorded.
    let attempts: Vec<&Event> = events
        .iter()
        .filter(|(_, e)| e.event == "tirion_attempt")
        .map(|(_, e)| e)
        .collect();
    let auto: Vec<&Event> = attempts
        .iter()
        .copied()
        .filter(|e| {
            e.extra
                .get("auto_approved")
                .and_then(Value::as_u64)
                .is_some_and(|n| n > 0)
        })
        .collect();
    let reported = attempts
        .iter()
        .filter(|e| {
            e.extra
                .get("auto_approved")
                .and_then(Value::as_u64)
                .is_some()
        })
        .count();
    let approved = if auto.is_empty() && (attempts.is_empty() || reported > 0) {
        "none".to_owned()
    } else if auto.is_empty() {
        "not recorded".to_owned()
    } else {
        format!(
            "{} in {} attempts — {}",
            auto.len(),
            attempts.len(),
            auto.iter()
                .map(|e| task_display(&e.task, names))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    let refused = attempts
        .iter()
        .filter(|e| {
            e.extra.get("exit_classification").and_then(Value::as_str) == Some("permission_fail")
        })
        .count();
    // `allow-expected` refuses one request without ending the attempt, so the count adds the
    // requests the crew recorded and names their kinds.
    let mut refused_requests = BTreeMap::<String, u64>::new();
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
        let entry = refused_requests.entry(capability).or_insert(0);
        *entry = entry.saturating_add(count);
    }
    let refused_total = refused as u64
        + refused_requests
            .values()
            .copied()
            .fold(0u64, u64::saturating_add);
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
    let start = events
        .iter()
        .rev()
        .find(|(_, e)| e.task == "shift" && e.event == "start")
        .map(|(_, e)| e);
    let permission_mode = start
        .and_then(|e| e.extra.get("permission_mode").and_then(Value::as_str))
        .map(clean)
        .unwrap_or_else(|| "not recorded".into());
    let shell_sandbox = match start {
        Some(e) => match e.extra.get("shell_sandbox") {
            Some(Value::String(s)) => clean(s),
            // The crew writes null when no --shell-sandbox flag was passed.
            Some(Value::Null) if e.extra.contains_key("permission_mode") => "not set".to_owned(),
            _ => "not recorded".to_owned(),
        },
        None => "not recorded".to_owned(),
    };
    top.push_str(&format!(
        "- Tirion permission mode: {permission_mode}; shell sandbox: {shell_sandbox}\n- Tirion permission requests approved without a person: {approved}\n- Refused by permission mode: {refused_text}\n"
    ));
    if tasks.is_empty() {
        top.push_str("- Time worked on tasks: not recorded\n- Longest unbroken stretch of work: not recorded\n");
    } else {
        let work = duration(&all);
        top.push_str(&format!("- Time worked on tasks: {}\n", seconds(work)));
        if let Some((start, finish, span)) = &clock.longest {
            let display = length(*span);
            top.push_str(&format!(
                "- Longest unbroken stretch of work: {display} ({start} to {finish})\n"
            ));
            if *span < 6 * 60 * 60 * 1000 {
                top.push_str(&format!(
                    "- No unbroken 6 hours of work: the longest stretch was {display}.\n"
                ));
            } else {
                top.push_str(&format!(
                    "- Unbroken work of at least 6 hours: yes ({display}).\n"
                ));
            }
            top.push_str("  Gaps of up to 60 seconds between tasks count as unbroken.\n");
        } else {
            top.push_str("- Longest unbroken stretch of work: not recorded\n");
        }
    }
    if idle.is_empty() {
        top.push_str("- Idle time: not recorded\n");
    } else {
        top.push_str(&format!(
            "- Idle time: {}; reasons: {}\n",
            seconds(idle.values().sum()),
            idle.iter()
                .map(|(reason, ms)| format!("{}: {}", clean(reason), seconds(*ms)))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if first.is_some() {
        top.push_str(&format!("- Time not running: {}\n", seconds(downtime)));
    } else {
        top.push_str("- Time not running: not recorded\n");
    }
    let startup: Vec<_> = sessions
        .iter()
        .filter_map(|&(a, b)| {
            let start = events
                .iter()
                .find(|(t, e)| *t >= a && *t <= b && e.task == "shift" && e.event == "start")
                .map(|(t, _)| *t)?;
            let selected = events
                .iter()
                .find(|(t, e)| *t >= start && *t <= b && e.event == "selected")
                .map(|(t, _)| *t)
                .or_else(|| {
                    events
                        .iter()
                        .rev()
                        .find(|(t, e)| {
                            *t >= start
                                && *t <= b
                                && ["target_check", "target_discovery"].contains(&e.event.as_str())
                        })
                        .map(|(t, _)| *t)
                })?;
            events
                .iter()
                .any(|(t, e)| {
                    *t >= start
                        && *t <= selected
                        && ["target_check", "target_discovery"].contains(&e.event.as_str())
                })
                .then_some((start, selected))
        })
        .collect();
    top.push_str(&format!(
        "- Start-up time (checks and discovery, elapsed): {}\n- How it ended: {}\n\n",
        if startup.is_empty() {
            "not recorded".into()
        } else {
            seconds(duration(&startup))
        },
        ending(end.map(|(_, e)| e))
    ));
    Summary {
        top,
        targets: target_table(run, events, accepted, names, baseline, &tasks),
    }
}

#[derive(Default)]
struct Target {
    surviving: Option<u64>,
    compiled: Option<u64>,
    skipped: Option<String>,
    tried: BTreeSet<String>,
    accepted: BTreeSet<String>,
    review: BTreeSet<String>,
    no_kill: BTreeSet<String>,
    other_rejected: BTreeSet<String>,
    failed: BTreeSet<String>,
    minutes: Vec<i64>,
    reached: bool,
}

// Read task records and target inventories when present. Missing older files are normal.
fn inventory(
    v: &Value,
    inherited: Option<&str>,
    links: &mut BTreeMap<String, String>,
    targets: &mut BTreeMap<String, Target>,
) {
    match v {
        Value::Object(obj) => {
            let target = obj
                .get("target")
                .and_then(Value::as_str)
                .or_else(|| {
                    ["mutants", "survivors", "tasks"]
                        .iter()
                        .any(|key| obj.contains_key(*key))
                        .then(|| obj.get("name").and_then(Value::as_str))
                        .flatten()
                })
                .or(inherited);
            if let Some(t) = target {
                targets.entry(t.to_owned()).or_default();
                for key in ["task", "id", "mutant", "name"] {
                    if let Some(s) = obj.get(key).and_then(Value::as_str) {
                        links.insert(s.to_owned(), t.to_owned());
                    }
                }
            }
            for (key, child) in obj {
                if child.is_array() && ["mutants", "survivors", "tasks"].contains(&key.as_str()) {
                    if let (Some(t), Some(items)) = (target, child.as_array()) {
                        for s in items.iter().filter_map(Value::as_str) {
                            links.insert(s.to_owned(), t.to_owned());
                        }
                    }
                }
                if child.is_object() || child.is_array() {
                    inventory(child, target, links, targets);
                }
            }
        }
        Value::Array(items) => {
            for child in items {
                if let (Some(target), Some(name)) = (inherited, child.as_str()) {
                    links.insert(name.to_owned(), target.to_owned());
                    targets.entry(target.to_owned()).or_default();
                } else {
                    inventory(child, inherited, links, targets);
                }
            }
        }
        _ => {}
    }
}
fn read_inventory(
    path: &Path,
    links: &mut BTreeMap<String, String>,
    targets: &mut BTreeMap<String, Target>,
) {
    if let Ok(entries) = fs::read_dir(path) {
        let mut paths: Vec<_> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            if path.is_dir() {
                read_inventory(&path, links, targets);
            } else if path.extension().is_some_and(|ext| ext == "json") {
                if let Ok(text) = fs::read_to_string(path) {
                    if let Ok(v) = serde_json::from_str::<Value>(&text) {
                        inventory(&v, None, links, targets);
                    }
                }
            }
        }
    }
}
fn target_table(
    run: &Path,
    events: &Events,
    accepted: &[Value],
    names: &BTreeMap<String, String>,
    baseline: Option<usize>,
    spans: &BTreeMap<String, Vec<Interval>>,
) -> String {
    let mut targets = BTreeMap::<String, Target>::new();
    let mut links = BTreeMap::<String, String>::new();
    read_inventory(&run.join("tasks"), &mut links, &mut targets);
    if let Ok(text) = fs::read_to_string(run.join("targets.json")) {
        if let Ok(v) = serde_json::from_str::<Value>(&text) {
            inventory(&v, None, &mut links, &mut targets);
            if let Some(map) = v.get("targets").and_then(Value::as_object) {
                for (target, list) in map {
                    targets.entry(target.clone()).or_default();
                    inventory(list, Some(target), &mut links, &mut targets);
                }
            }
        }
    }
    let mut survivors = BTreeMap::<String, BTreeSet<String>>::new();
    if let Ok(text) = fs::read_to_string(run.join("survivors.json")) {
        if let Ok(v) = serde_json::from_str::<Value>(&text) {
            if let Some(items) = v.get("compiled").and_then(Value::as_array) {
                for item in items {
                    if let (Some(name), Some(target)) =
                        (field(item, &["name"]), field(item, &["target"]))
                    {
                        survivors
                            .entry(name.to_owned())
                            .or_default()
                            .insert(target.to_owned());
                        targets.entry(target.to_owned()).or_default();
                    }
                }
            }
        }
    }
    let mut task_names = names.clone();
    for (_, e) in events {
        if e.task != "shift" && !e.task.contains(['/', '\\']) && e.task != ".." {
            if let Ok(text) =
                fs::read_to_string(run.join("tasks").join(&e.task).join("mutant.json"))
            {
                if let Ok(name) = serde_json::from_str::<String>(&text) {
                    task_names.entry(e.task.clone()).or_insert(name);
                }
            }
        }
    }
    for (_, e) in events {
        if let Some(target) = value(e, "target") {
            targets.entry(target.clone()).or_default();
            if e.task != "shift" {
                links.insert(e.task.clone(), target);
            }
        }
    }
    for v in accepted {
        if let Some(target) = field(v, &["target"]) {
            targets.entry(target.to_owned()).or_default();
            for key in ["task", "mutant", "name"] {
                if let Some(s) = field(v, &[key]) {
                    links
                        .entry(s.to_owned())
                        .or_insert_with(|| target.to_owned());
                }
            }
        }
    }
    if targets.is_empty() {
        targets.insert("fd".into(), Target::default());
    }
    let only = (targets.len() == 1).then(|| targets.keys().next().expect("one target").clone());
    let target_for = |id: &str| -> Option<String> {
        if let Some(target) = links.get(id) {
            return Some(target.clone());
        }
        if let Some(name) = task_names.get(id) {
            if let Some(found) = survivors.get(name) {
                return Some(if found.len() == 1 {
                    found.iter().next().unwrap().clone()
                } else {
                    "not recorded".into()
                });
            }
            if let Some(target) = links.get(name) {
                return Some(target.clone());
            }
        }
        Some(only.clone().unwrap_or_else(|| "not recorded".to_owned()))
    };
    if only.is_none()
        && (events.iter().any(|(_, e)| {
            e.task != "shift"
                && ["selected", "accepted", "rejected", "task_failed"].contains(&e.event.as_str())
                && target_for(&e.task).as_deref() == Some("not recorded")
        }) || accepted.iter().any(|v| {
            field(v, &["target"]).is_none()
                && field(v, &["mutant", "name"]).is_some_and(|n| {
                    !links.contains_key(n) && !names.values().any(|name| name == n)
                })
        }))
    {
        targets.entry("not recorded".into()).or_default();
    }
    for (_, e) in events {
        let target = value(e, "target").or_else(|| target_for(&e.task));
        let Some(t) = target.and_then(|t| targets.get_mut(&t)) else {
            continue;
        };
        if value(e, "target").is_some() || (e.task != "shift" && e.event == "selected") {
            t.reached = true;
        }
        match e.event.as_str() {
            "target_discovery" => {
                t.surviving = e.extra.get("surviving").and_then(Value::as_u64);
                t.compiled = e.extra.get("compiled").and_then(Value::as_u64);
            }
            "target_skipped" => {
                t.skipped = Some(value(e, "reason").unwrap_or_else(|| "not recorded".into()))
            }
            "selected" => {
                t.tried.insert(e.task.clone());
            }
            "accepted" => {
                t.accepted.insert(e.task.clone());
            }
            "task_failed" => {
                t.failed.insert(e.task.clone());
            }
            "rejected" => {
                let review = e.detail.to_lowercase().contains("review")
                    || events.iter().any(|(_, v)| {
                        v.task == e.task
                            && v.event == "verdict"
                            && v.detail.to_lowercase().contains("review flagged")
                    });
                let no_kill = events.iter().any(|(_, v)| {
                    v.task == e.task
                        && v.event == "verdict"
                        && !v
                            .detail
                            .split(';')
                            .next()
                            .unwrap_or("")
                            .trim()
                            .eq_ignore_ascii_case("killed")
                });
                if review {
                    t.review.insert(e.task.clone());
                } else if no_kill {
                    t.no_kill.insert(e.task.clone());
                } else {
                    t.other_rejected.insert(e.task.clone());
                }
            }
            _ => {}
        }
    }
    for v in accepted {
        let name = field(v, &["mutant", "name"]).unwrap_or("");
        let id = field(v, &["task"])
            .or_else(|| field(v, &["key"]).and_then(|k| k.strip_prefix("mutant:")))
            .or_else(|| {
                names
                    .iter()
                    .find(|(_, n)| n.as_str() == name)
                    .map(|(id, _)| id.as_str())
            })
            .unwrap_or(name);
        if let Some(t) = field(v, &["target"])
            .map(str::to_owned)
            .or_else(|| target_for(id))
            .and_then(|t| targets.get_mut(&t))
        {
            t.accepted.insert(id.to_owned());
        }
    }
    for (id, intervals) in spans {
        if let Some(t) = target_for(id).and_then(|t| targets.get_mut(&t)) {
            t.minutes.push(duration(intervals));
        }
    }
    let mut out = String::from("## Per target\n\nCounts reflect recorded events and accepted records. Unattributed tasks appear under not recorded.\n\n| Target | Surviving at start | Compiled | Tried tonight | Accepted | Rejected (review / no kill / other) | Failed | Skipped (reason) | Median minutes per task |\n| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- | ---: |\n");
    for (name, mut t) in targets {
        if !t.reached && t.accepted.is_empty() && t.tried.is_empty() {
            out.push_str(&format!("| {} | not started | not started | not started | not started | not started | not started | not started | not started |\n", clean(&name)));
            continue;
        }
        t.minutes.sort_unstable();
        let median = if t.minutes.is_empty() {
            "not recorded".into()
        } else {
            let n = t.minutes.len();
            let ms = if n % 2 == 1 {
                t.minutes[n / 2] as f64
            } else {
                (t.minutes[n / 2 - 1] as f64 + t.minutes[n / 2] as f64) / 2.0
            };
            format!("{:.1}", ms / 60_000.0)
        };
        let surviving = t
            .surviving
            .map(|n| n.to_string())
            .or_else(|| only.as_ref().and_then(|_| baseline.map(|n| n.to_string())))
            .unwrap_or_else(|| "not recorded".into());
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} / {} / {} | {} | {} | {} |\n",
            clean(&name),
            surviving,
            t.compiled
                .map(|n| n.to_string())
                .unwrap_or_else(|| "not recorded".into()),
            t.tried.len(),
            t.accepted.len(),
            t.review.len(),
            t.no_kill.len(),
            t.other_rejected.len(),
            t.failed.len(),
            t.skipped.map(|s| clean(&s)).unwrap_or_else(|| {
                if t.surviving.is_some() || !t.tried.is_empty() {
                    "no".into()
                } else {
                    "not recorded".into()
                }
            }),
            median
        ));
    }
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn event(time: &str, task: &str, kind: &str, extra: Value) -> String {
        let mut v =
            json!({"time":time, "task":task, "event":kind, "agent":"supervisor", "detail":""});
        v.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        format!("{v}\n")
    }
    fn report(input: &str, baseline: Option<usize>) -> String {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("events.jsonl"), input).unwrap();
        super::super::generate(dir.path(), baseline).unwrap()
    }
    #[test]
    fn failed_task_outcomes_follow_first_event_order() {
        let text = event("2025-01-01T00:00:00Z", "shift", "start", json!({}))
            + &event(
                "2025-01-01T00:00:01Z",
                "aaaaaaaaaa-first",
                "probe",
                json!({}),
            )
            + &event(
                "2025-01-01T00:00:02Z",
                "bbbbbbbbbb-second",
                "selected",
                json!({}),
            )
            + &event(
                "2025-01-01T00:00:03Z",
                "cccccccccc-third",
                "selected",
                json!({}),
            )
            + &event(
                "2025-01-01T00:00:04Z",
                "aaaaaaaaaa-first",
                "selected",
                json!({}),
            )
            + &event(
                "2025-01-01T00:00:05Z",
                "cccccccccc-third",
                "rejected",
                json!({}),
            )
            + &event(
                "2025-01-01T00:00:06Z",
                "bbbbbbbbbb-second",
                "task_failed",
                json!({}),
            )
            + &event(
                "2025-01-01T00:00:07Z",
                "aaaaaaaaaa-first",
                "failed",
                json!({}),
            )
            + &event(
                "2025-01-01T00:00:08Z",
                "dddddddddd-recovered",
                "failed",
                json!({}),
            )
            + &event(
                "2025-01-01T00:00:09Z",
                "dddddddddd-recovered",
                "accepted",
                json!({}),
            )
            + &event(
                "2025-01-01T00:00:10Z",
                "eeeeeeeeee-unselected",
                "skipped",
                json!({}),
            );
        assert!(report(&text, None)
            .contains("Failed or rejected tasks: 3 — aaaaaaaaaa, bbbbbbbbbb, cccccccccc"));
        let text =
            text + &event(
                "2025-01-01T00:00:11Z",
                "fffffffffff-skipped",
                "selected",
                json!({}),
            ) + &event(
                "2025-01-01T00:00:12Z",
                "fffffffffff-skipped",
                "skipped",
                json!({}),
            );
        assert!(report(&text, None).contains(
            "Failed or rejected tasks: 4 — aaaaaaaaaa, bbbbbbbbbb, cccccccccc, ffffffffff"
        ));
    }

    #[test]
    fn no_failed_tasks_is_explicit() {
        let text = event("2025-01-01T00:00:00Z", "shift", "start", json!({}))
            + &event("2025-01-01T00:00:01Z", "task", "selected", json!({}))
            + &event("2025-01-01T00:00:02Z", "task", "rejected", json!({}))
            + &event("2025-01-01T00:00:03Z", "task", "selected", json!({}))
            + &event("2025-01-01T00:00:04Z", "task", "accepted", json!({}));
        assert!(report(&text, None).contains("Failed or rejected tasks: none"));
    }

    #[test]
    fn tirion_permission_approvals_and_refusals_are_explicit() {
        let text = event(
            "2025-01-01T00:00:00Z",
            "shift",
            "start",
            json!({"permission_mode": "allow-and-record", "shell_sandbox": null}),
        ) + &event(
            "2025-01-01T00:00:01Z",
            "aaaaaaaaaa-approved",
            "tirion_attempt",
            json!({"auto_approved": 2, "permission_denied": 0, "approval_bypass": false, "sandbox_degraded": false, "session_id": "s-1"}),
        ) + &event(
            "2025-01-01T00:00:02Z",
            "bbbbbbbbbb-refused",
            "tirion_attempt",
            json!({"auto_approved": 0, "exit_classification": "permission_fail", "session_id": "s-2"}),
        );
        let report = report(&text, None);
        assert!(
            report.contains("- Tirion permission mode: allow-and-record; shell sandbox: not set\n")
        );
        assert!(report.contains(
            "- Tirion permission requests approved without a person: 1 in 2 attempts — [aaaaaaaaaa] aaaaaaaaaa-approved\n"
        ));
        assert!(report.contains("- Refused by permission mode: 1\n"));
    }

    #[test]
    fn tirion_permission_absence_is_never_reported_as_zero() {
        let none = event(
            "2025-01-01T00:00:00Z",
            "shift",
            "start",
            json!({"permission_mode": "fail-on-ask", "shell_sandbox": "required"}),
        ) + &event(
            "2025-01-01T00:00:01Z",
            "a",
            "tirion_attempt",
            json!({"auto_approved": 0, "approval_bypass": false, "sandbox_degraded": false}),
        );
        let shown = report(&none, None);
        assert!(shown.contains("- Tirion permission mode: fail-on-ask; shell sandbox: required\n"));
        assert!(shown.contains("- Tirion permission requests approved without a person: none\n"));
        assert!(shown.contains("- Refused by permission mode: 0\n"));
        let missing = event("2025-01-01T00:00:00Z", "shift", "start", json!({}))
            + &event(
                "2025-01-01T00:00:01Z",
                "a",
                "tirion_attempt",
                json!({"auto_approved": null}),
            );
        let shown = report(&missing, None);
        assert!(shown
            .contains("- Tirion permission requests approved without a person: not recorded\n"));
        assert!(
            shown.contains("- Tirion permission mode: not recorded; shell sandbox: not recorded\n")
        );
    }

    #[test]
    fn resume_idle_overlap_and_targets() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = String::new();
        for (time, task, kind, extra) in [
            ("00:00:00", "shift", "start", json!({})),
            (
                "00:01:00",
                "shift",
                "target_check",
                json!({"target":"alpha","passed":true,"tests_passed":true,"seconds":60}),
            ),
            (
                "00:02:00",
                "shift",
                "target_discovery",
                json!({"target":"alpha","surviving":8,"compiled":6,"not_compiled":2}),
            ),
            (
                "00:02:00",
                "shift",
                "target_skipped",
                json!({"target":"beta","reason":"check failed"}),
            ),
            (
                "00:03:00",
                "a",
                "selected",
                json!({"mutant":"src/a","target":"alpha"}),
            ),
            (
                "00:04:00",
                "b",
                "selected",
                json!({"mutant":"src/b","target":"alpha"}),
            ),
            ("00:05:00", "a", "verdict", json!({"detail":"Killed"})),
            ("00:06:00", "a", "accepted", json!({})),
            ("00:07:00", "b", "verdict", json!({"detail":"Survived"})),
            ("00:08:00", "b", "rejected", json!({})),
            ("00:09:00", "shift", "idle_start", json!({})),
            (
                "00:11:00",
                "shift",
                "idle_end",
                json!({"reason":"waiting","seconds":120}),
            ),
            ("00:12:00", "c", "selected", json!({"target":"alpha"})),
            ("00:13:00", "c", "tirion_attempt", json!({})),
            (
                "00:30:00",
                "shift",
                "start",
                json!({"detail":"continuing existing run"}),
            ),
            ("00:31:00", "c", "resume", json!({})),
            ("00:33:00", "c", "task_failed", json!({})),
            (
                "00:34:00",
                "shift",
                "finished",
                json!({"ended_by":"budget","tasks":3}),
            ),
        ] {
            s.push_str(&event(&format!("2025-01-01T{time}Z"), task, kind, extra));
        }
        fs::write(dir.path().join("events.jsonl"), s).unwrap();
        let result = super::super::generate(dir.path(), None).unwrap();
        for expected in ["Time worked on tasks: 9 min 0 s", "Longest unbroken stretch of work: 5 min 0 s", "Idle time: 2 min 0 s; reasons: waiting: 2 min 0 s", "Time not running: 17 min 0 s", "Start-up time (checks and discovery, elapsed): 3 min 0 s", "ended early: Omega budget", "decide whether to increase the budget", "| alpha | 8 | 6 | 3 | 1 | 0 / 1 / 0 | 1 | no | 4.0 |", "| beta | not recorded | not recorded | 0 | 0 | 0 / 0 / 0 | 0 | check failed | not recorded |", "| Unknown events | 0 |"] {
            assert!(result.contains(expected), "missing {expected}\n{result}");
        }
        assert!(!result.contains("no matching finish"));
        assert_eq!(result, super::super::generate(dir.path(), None).unwrap());
    }
    #[test]
    fn all_end_reasons_and_old_runs() {
        for (reason, label) in [
            ("list", "work list completed"),
            ("max_tasks", "task limit"),
            ("work_time", "work clock"),
            ("stop", "stop requested"),
            ("budget", "Omega budget"),
            ("disk", "disk space"),
            ("judge_errors", "judge errors"),
            ("error", "error"),
        ] {
            let text = event("2025-01-01T00:00:00Z", "shift", "start", json!({}))
                + &event(
                    "2025-01-01T00:01:00Z",
                    "shift",
                    "finished",
                    json!({"ended_by":reason}),
                );
            let result = report(&text, None);
            assert!(result.contains(label), "{reason}");
            assert!(!result.contains("no matching finish"), "{reason}");
        }
        let text = event("2025-01-01T00:00:00Z", "shift", "start", json!({}))
            + &event("2025-01-01T00:01:00Z", "shift", "finished", json!({}));
        let result = report(&text, Some(42));
        assert!(result.contains("How it ended: not recorded"));
        assert!(result.contains("Idle time: not recorded"));
        assert!(result.contains("| fd | not started |"));
    }
    #[test]
    fn task_files_map_mutants_and_unattributed_tasks_remain_visible() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("tasks")).unwrap();
        fs::write(
            dir.path().join("tasks/inventory.json"),
            json!([
                {"target":"alpha", "mutants":["src/a", "src/b"]},
                {"target":"beta", "mutants":["src/c"]}
            ])
            .to_string(),
        )
        .unwrap();
        let text = event("2025-01-01T00:00:00Z", "shift", "start", json!({}))
            + &event(
                "2025-01-01T00:01:00Z",
                "a",
                "selected",
                json!({"mutant":"src/a"}),
            )
            + &event(
                "2025-01-01T00:02:00Z",
                "a",
                "verdict",
                json!({"detail":"Killed; review flagged"}),
            )
            + &event(
                "2025-01-01T00:03:00Z",
                "a",
                "rejected",
                json!({"detail":"review flagged"}),
            )
            + &event(
                "2025-01-01T00:04:00Z",
                "b",
                "selected",
                json!({"mutant":"unmapped"}),
            )
            + &event("2025-01-01T00:05:00Z", "b", "task_failed", json!({}));
        fs::write(dir.path().join("events.jsonl"), text).unwrap();
        let result = super::super::generate(dir.path(), None).unwrap();
        assert!(result.contains(
            "| alpha | not recorded | not recorded | 1 | 0 | 1 / 0 / 0 | 0 | no | 2.0 |"
        ));
        assert!(result.contains("| beta | not started |"));
        assert!(result.contains(
            "| not recorded | not recorded | not recorded | 1 | 0 | 0 / 0 / 0 | 1 | no | 1.0 |"
        ));
    }
    #[test]
    fn named_target_lists_resolve_mutants() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("targets.json"),
            json!({"targets":{"alpha":["src/a"],"beta":["src/b"]}}).to_string(),
        )
        .unwrap();
        let text = event(
            "2025-01-01T00:00:00Z",
            "x",
            "selected",
            json!({"mutant":"src/b"}),
        ) + &event("2025-01-01T00:01:00Z", "x", "accepted", json!({}));
        fs::write(dir.path().join("events.jsonl"), text).unwrap();
        let result = super::super::generate(dir.path(), None).unwrap();
        assert!(result.contains("| beta | not recorded | not recorded | 1 | 1 |"));
        assert!(!result.contains("| not recorded | not recorded | not recorded | 1 |"));
    }
    #[test]
    fn startup_without_selected_task() {
        let text = event("2025-01-01T00:00:00Z", "shift", "start", json!({}))
            + &event(
                "2025-01-01T00:02:00Z",
                "shift",
                "target_check",
                json!({"target":"alpha"}),
            )
            + &event(
                "2025-01-01T00:02:01Z",
                "shift",
                "finished",
                json!({"ended_by":"error"}),
            );
        assert!(report(&text, None)
            .contains("Start-up time (checks and discovery, elapsed): 2 min 0 s"));
    }
    #[test]
    fn duration_boundaries() {
        for (ms, expected) in [
            (59_999, "59 s"),
            (60_000, "1 min 0 s"),
            (21_599_000, "5 h 59 min"),
            (21_600_000, "6 h 0 min"),
        ] {
            assert_eq!(seconds(ms), expected);
        }
    }

    #[test]
    fn old_stop_events_close_the_shift() {
        for (kind, label) in [
            ("budget_stop", "Omega budget"),
            ("stop", "stop requested"),
            ("disk_stop", "disk space"),
            ("judge_stop", "judge errors"),
        ] {
            let text = event("2025-01-01T00:00:00Z", "shift", "start", json!({}))
                + &event("2025-01-01T00:01:00Z", "shift", kind, json!({}));
            let result = report(&text, None);
            assert!(
                result.contains(&format!("ended early: {label}")),
                "{result}"
            );
            assert!(!result.contains("no matching finish"));
            assert!(result.contains("- End: 2025-01-01 00:01:00.000"));
        }
    }

    #[test]
    fn survivor_inventory_maps_old_tasks_and_respects_ambiguity() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("survivors.json"),
            json!({"compiled":[
                {"name":"a", "target":"alpha"}, {"name":"b", "target":"beta"},
                {"name":"shared", "target":"alpha"}, {"name":"shared", "target":"beta"},
                {"name":"c", "target":"gamma"}
            ]})
            .to_string(),
        )
        .unwrap();
        let mut text = event("2025-01-01T00:00:00Z", "shift", "start", json!({}));
        for (id, name, extra) in [
            ("one", "a", json!({})),
            ("two", "b", json!({})),
            ("three", "shared", json!({})),
            ("four", "shared", json!({"target":"beta"})),
        ] {
            fs::create_dir_all(dir.path().join("tasks").join(id)).unwrap();
            fs::write(
                dir.path().join("tasks").join(id).join("mutant.json"),
                json!(name).to_string(),
            )
            .unwrap();
            text += &event("2025-01-01T00:01:00Z", id, "selected", extra);
        }
        for (target, surviving, compiled) in [("alpha", 2, 1), ("beta", 4, 3)] {
            text += &event(
                "2025-01-01T00:00:30Z",
                "shift",
                "target_discovery",
                json!({"target":target,"surviving":surviving,"compiled":compiled}),
            );
        }
        fs::write(dir.path().join("events.jsonl"), text).unwrap();
        let result = super::super::generate(dir.path(), Some(99)).unwrap();
        for expected in [
            "4 observed testable on this machine, 6 surviving at the start",
            "| Survivors at start | 6 |",
            "| alpha | 2 | 1 | 1 |",
            "| beta | 4 | 3 | 2 |",
            "| not recorded | not recorded | not recorded | 1 |",
            "| gamma | not started |",
        ] {
            assert!(result.contains(expected), "missing {expected}\n{result}");
        }
        assert!(!result.contains("99 surviving"));
    }

    #[test]
    fn short_task_gaps_form_one_stretch() {
        let mut text = event("2025-01-01T00:00:00Z", "shift", "start", json!({}));
        for n in 0..6 {
            let task = format!("task{n}");
            text += &event(
                &format!("2025-01-01T00:0{n}:0{n}Z"),
                &task,
                "selected",
                json!({}),
            );
            text += &event(
                &format!("2025-01-01T00:0{}:0{n}Z", n + 1),
                &task,
                "accepted",
                json!({}),
            );
        }
        let result = report(&text, None);
        assert!(
            result.contains("Time worked on tasks: 6 min 0 s"),
            "{result}"
        );
        assert!(result.contains("Longest unbroken stretch of work: 6 min 5 s (2025-01-01 00:00:00.000 UTC+00:00 to 2025-01-01 00:06:05.000 UTC+00:00)"), "{result}");
        assert!(result.contains("Gaps of up to 60 seconds between tasks count as unbroken"));
    }

    #[test]
    fn stretch_boundaries_and_interruptions() {
        for (next, middle, expected) in [
            ("00:02:00", "", "3 min 0 s"),
            ("00:02:01", "", "1 min 0 s"),
            ("00:01:20", "restart", "1 min 0 s"),
            ("00:01:20", "resume", "1 min 0 s"),
            ("00:01:20", "idle", "1 min 0 s"),
            ("00:01:20", "finished", "1 min 0 s"),
            ("00:01:20", "stop", "1 min 0 s"),
        ] {
            let mut text = event("2025-01-01T00:00:00Z", "shift", "start", json!({}))
                + &event("2025-01-01T00:00:00Z", "a", "selected", json!({}))
                + &event("2025-01-01T00:01:00Z", "a", "accepted", json!({}));
            match middle {
                "restart" => {
                    text += &event(
                        "2025-01-01T00:01:10Z",
                        "shift",
                        "start",
                        json!({"detail":"continuing existing run"}),
                    );
                    text += &event("2025-01-01T00:01:15Z", "shift", "resume", json!({}));
                }
                "resume" => text += &event("2025-01-01T00:01:10Z", "shift", "resume", json!({})),
                "idle" => {
                    text += &event("2025-01-01T00:01:05Z", "shift", "idle_start", json!({}));
                    text += &event("2025-01-01T00:01:15Z", "shift", "idle_end", json!({}));
                }
                "finished" => {
                    text += &event("2025-01-01T00:01:10Z", "shift", "finished", json!({}))
                }
                "stop" => text += &event("2025-01-01T00:01:10Z", "shift", "stop", json!({})),
                _ => {}
            }
            text += &event(&format!("2025-01-01T{next}Z"), "b", "selected", json!({}));
            let end = match next {
                "00:02:00" => "00:03:00",
                "00:02:01" => "00:03:01",
                _ => "00:02:20",
            };
            text += &event(&format!("2025-01-01T{end}Z"), "b", "accepted", json!({}));
            let result = report(&text, None);
            assert!(
                result.contains(&format!("Longest unbroken stretch of work: {expected}")),
                "{middle} {result}"
            );
        }
    }

    #[test]
    fn total_work_does_not_determine_six_hour_line() {
        let text = event("2025-01-01T00:00:00Z", "a", "selected", json!({}))
            + &event("2025-01-01T04:00:00Z", "a", "accepted", json!({}))
            + &event("2025-01-01T04:02:00Z", "b", "selected", json!({}))
            + &event("2025-01-01T07:02:00Z", "b", "accepted", json!({}));
        let result = report(&text, None);
        assert!(
            result.contains("Time worked on tasks: 7 h 0 min"),
            "{result}"
        );
        assert!(
            result.contains("No unbroken 6 hours of work: the longest stretch was 4 h 0 min"),
            "{result}"
        );
        assert!(!result.contains("Unbroken work of at least 6 hours: yes"));
    }

    #[test]
    fn six_hour_threshold() {
        for (time, below) in [("05:59:59", true), ("06:00:00", false)] {
            let text = event("2025-01-01T00:00:00Z", "shift", "start", json!({}))
                + &event("2025-01-01T00:00:00Z", "a", "selected", json!({}))
                + &event(&format!("2025-01-01T{time}Z"), "a", "accepted", json!({}));
            let result = report(&text, None);
            let expected = if below {
                "No unbroken 6 hours of work: the longest stretch was 5 h 59 min 59 s"
            } else {
                "Unbroken work of at least 6 hours: yes (6 h 0 min)"
            };
            assert!(result.contains(expected), "{result}");
        }
    }
}
