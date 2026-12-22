//! `ns tool-guard` runs as a Tirion hook: one payload on stdin, exit 0 to leave the call alone,
//! exit 2 to refuse it with one line on stderr.

use serde_json::{json, Value};
use std::{
    cell::Cell,
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// A work folder, its own temporary folder, a home folder and the two files the guard writes.
struct Fixture {
    base: PathBuf,
    work: PathBuf,
    tmp: PathBuf,
    home: PathBuf,
    out: PathBuf,
    calls: PathBuf,
    /// The size of each log before the last call, so a test can say it added nothing.
    out_before: Cell<u64>,
    calls_before: Cell<u64>,
}

impl Fixture {
    fn new(tag: &str) -> Self {
        let base = env::temp_dir().join(format!(
            "ns-tool-guard-{}-{tag}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        let fixture = Self {
            work: base.join("work"),
            tmp: base.join("tmp"),
            home: base.join("home"),
            out: base.join("refusals.jsonl"),
            calls: base.join("calls"),
            base,
            out_before: Cell::new(0),
            calls_before: Cell::new(0),
        };
        for folder in [&fixture.work, &fixture.tmp, &fixture.home] {
            fs::create_dir_all(folder).unwrap();
        }
        fixture
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_ns"));
        command
            .env("HOME", &self.home)
            .env("TMPDIR", &self.tmp)
            .env_remove("TIRION_HOME")
            .args([
                "tool-guard",
                "--workdir",
                path(&self.work),
                "--tmp",
                path(&self.tmp),
                "--out",
                path(&self.out),
                "--calls",
                path(&self.calls),
                "--task",
                "t63",
                "--attempt",
                "1",
            ]);
        command
    }

    fn run_text(&self, text: &str) -> Output {
        self.out_before.set(self.log_size(&self.out));
        self.calls_before.set(self.log_size(&self.calls));
        let mut child = self
            .command()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    fn run(&self, payload: &Value) -> Output {
        self.run_text(&payload.to_string())
    }

    /// One `PreToolUse` payload for a tool call in the attempt's copy.
    fn pre_tool(&self, tool: &str, input: Value) -> Output {
        self.run(&json!({
            "hook_event_name": "PreToolUse",
            "tool_name": tool,
            "cwd": path(&self.work),
            "transcript_path": path(&self.base.join("events.jsonl")),
            "call_id": "call_1",
            "tool_input": input,
        }))
    }

    fn bash(&self, command: &str) -> Output {
        self.pre_tool("Bash", json!({"command": command, "description": "probe"}))
    }

    fn refusals(&self) -> Vec<Value> {
        match fs::read_to_string(&self.out) {
            Ok(text) => text
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    fn last_refusal(&self) -> Value {
        self.refusals().pop().expect("a refusal record")
    }

    fn calls(&self) -> String {
        fs::read_to_string(&self.calls).unwrap_or_default()
    }

    /// The size of a log now, and the size it had before the last call.
    fn log_size(&self, log: &Path) -> u64 {
        fs::metadata(log).map(|meta| meta.len()).unwrap_or(0)
    }

    fn out_marked(&self) -> u64 {
        self.out_before.get()
    }

    fn calls_marked(&self) -> u64 {
        self.calls_before.get()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn path(path: &Path) -> &str {
    path.to_str().unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// The refusal the crew reads: exit 2, one line on stderr, one record with that rule.
fn refused(fixture: &Fixture, output: &Output, rule: &str) {
    let stderr = stderr(output);
    assert_eq!(output.status.code(), Some(2), "stderr: {stderr}");
    assert_eq!(stderr.lines().count(), 1, "one line: {stderr}");
    let record = fixture.last_refusal();
    assert_eq!(record["rule"], rule, "{stderr}");
    assert_eq!(record["capability"], rule);
    assert_eq!(record["refused"], true);
    assert_eq!(record["task"], "t63");
    assert_eq!(record["attempt"], 1);
    assert_eq!(record["reason"], stderr.trim());
    assert!(record["shape"].as_str().unwrap().chars().count() <= 48);
}

fn allowed(fixture: &Fixture, output: &Output, what: &str) {
    assert_eq!(output.status.code(), Some(0), "{what}: {}", stderr(output));
    assert!(output.stderr.is_empty(), "{what}: {}", stderr(output));
    assert_eq!(
        fixture.log_size(&fixture.out),
        fixture.out_marked(),
        "{what} was recorded"
    );
}

fn refused_shell(fixture: &Fixture, command: &str, rule: &str) {
    let output = fixture.bash(command);
    let stderr = stderr(&output);
    assert_eq!(
        output.status.code(),
        Some(2),
        "{command} was not refused: {stderr}"
    );
    refused(fixture, &output, rule);
}

fn allowed_shell(fixture: &Fixture, command: &str) {
    let output = fixture.bash(command);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{command} was refused: {}",
        stderr(&output)
    );
    assert_eq!(
        fixture.log_size(&fixture.out),
        fixture.out_marked(),
        "{command} was recorded"
    );
}

// ---- rule 1: python -------------------------------------------------------------------------

#[test]
fn a_python_program_is_refused_in_every_command_position() {
    let fixture = Fixture::new("python");
    for command in [
        "python3 -c 'print(1)'",
        "cat x | python3 -",
        "bash -c \"python3 a.py\"",
        "env A=1 python3 a.py",
        "xargs python3 a.py < list",
        "sudo -u me /usr/bin/python3 a.py",
        "ls && pip3 install x",
        "echo $(python3 -c 'print(1)')",
        "echo `python3 a.py`",
        "( python3 a.py )",
        "true; python3.12 a.py",
        "if true; then python3 a.py; fi",
        "sh -c 'cd src && pip install x'",
    ] {
        refused_shell(&fixture, command, "python");
    }
}

#[test]
fn python_as_a_word_or_inside_a_here_document_is_allowed() {
    let fixture = Fixture::new("python-ok");
    for command in [
        "grep -rn python3 src",
        "git log --grep python3 --oneline",
        "echo 'python3 a.py'",
        "cat <<'EOF' > notes.txt\npython3 a.py\n> /tmp/x\nEOF\ntrue",
    ] {
        allowed_shell(&fixture, command);
    }
}

// ---- rule 2: outside the sandbox ------------------------------------------------------------

#[test]
fn asking_to_run_outside_the_sandbox_is_refused() {
    let fixture = Fixture::new("sandbox");
    let outside = fixture.pre_tool(
        "Bash",
        json!({"command": "cargo test", "sandbox_permissions": "require_escalated"}),
    );
    refused(&fixture, &outside, "outside_sandbox");
    let default = fixture.pre_tool(
        "Bash",
        json!({"command": "cargo test", "sandbox_permissions": "use_default"}),
    );
    allowed(&fixture, &default, "use_default");
}

/// One `PermissionRequest` about a shell call, with the transcript it arrived with.
fn shell_permission(fixture: &Fixture, call: &str) -> Value {
    json!({
        "hook_event_name": "PermissionRequest",
        "capability": "shell",
        "tool_name": "Bash",
        "target": "sh die.sh",
        "call_id": call,
        "transcript_path": path(&fixture.base.join("events.jsonl")),
        "cwd": path(&fixture.work),
        "risk": "high",
        "tool_input": {"command": "sh die.sh"},
    })
}

/// The transcript file, one JSON line per entry.
fn transcript(entries: &[Value]) -> String {
    entries
        .iter()
        .map(|line| line.to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

/// A transcript whose 1 MiB cut lands inside a two-byte character.
fn transcript_across_the_cut(entries: &[Value]) -> String {
    const TAIL: usize = 1024 * 1024;
    let important = format!("{}\n", transcript(entries));
    let padding = TAIL - 2 - important.len();
    let mut text = String::from("a");
    text.push('é');
    text.push_str(&"a".repeat(padding));
    text.push('\n');
    text.push_str(&important);
    text
}

#[test]
fn a_permission_request_the_transcript_cannot_place_is_refused() {
    let fixture = Fixture::new("transcript-missing");

    // No transcript file at all.
    let missing = fixture.run(&shell_permission(&fixture, "call_1"));
    refused(&fixture, &missing, "outside_sandbox");

    // A transcript the guard cannot read: a folder is not a log.
    let mut unreadable = shell_permission(&fixture, "call_1");
    unreadable["transcript_path"] = json!(path(&fixture.work));
    let unread = fixture.run(&unreadable);
    refused(&fixture, &unread, "outside_sandbox");

    // A transcript that names another call only.
    let file = fixture.base.join("events.jsonl");
    fs::write(
        &file,
        transcript(&[json!({"kind": "tool_call", "payload": {"call_id": "call_2"}})]),
    )
    .unwrap();
    let absent = fixture.run(&shell_permission(&fixture, "call_1"));
    refused(&fixture, &absent, "outside_sandbox");

    // A payload with no call id at all cannot be placed either.
    let mut unplaced = shell_permission(&fixture, "call_3");
    unplaced["call_id"] = Value::Null;
    let nameless = fixture.run(&unplaced);
    refused(&fixture, &nameless, "outside_sandbox");
}

#[test]
fn an_ordinary_request_the_transcript_places_is_left_to_the_other_rules() {
    let fixture = Fixture::new("transcript-ordinary");
    fs::write(
        fixture.base.join("events.jsonl"),
        transcript(&[json!({"kind": "tool_call", "payload": {"call_id": "call_1"}})]),
    )
    .unwrap();
    let ordinary = fixture.run(&shell_permission(&fixture, "call_1"));
    allowed(&fixture, &ordinary, "a tool_call line only");
}

#[test]
fn a_started_call_and_a_rerun_tirion_recorded_are_refused() {
    let fixture = Fixture::new("transcript-rerun");

    // The order the log carries when the hook runs for a call that already started.
    fs::write(
        fixture.base.join("events.jsonl"),
        transcript(&[
            json!({"kind": "tool_call", "payload": {"call_id": "call_9"}}),
            json!({"kind": "approval_decided", "payload": {"call_id": "call_9"}}),
            json!({"kind": "tool_started", "payload": {"call_id": "call_9"}}),
            json!({"kind": "job_started", "payload": {"call_id": "call_9"}}),
            json!({
                "kind": "approval_requested",
                "payload": {
                    "call_id": "call_9",
                    "permission": {"metadata": {"unsandboxed_rerun_identity": "sh die.sh"}},
                },
            }),
        ]),
    )
    .unwrap();
    let rerun = fixture.run(&shell_permission(&fixture, "call_9"));
    refused(&fixture, &rerun, "outside_sandbox");

    // The approval alone, with no tool_call for this call, is a rerun too.
    fs::write(
        fixture.base.join("events.jsonl"),
        transcript(&[json!({
            "kind": "approval_requested",
            "payload": {
                "call_id": "call_2",
                "permission": {"metadata": {"unsandboxed_rerun_identity": "sh die.sh"}},
            },
        })]),
    )
    .unwrap();
    let approval = fixture.run(&shell_permission(&fixture, "call_2"));
    refused(&fixture, &approval, "outside_sandbox");
}

#[test]
fn a_call_id_that_is_a_prefix_of_another_decides_only_its_own_call() {
    let fixture = Fixture::new("transcript-prefix");
    fs::write(
        fixture.base.join("events.jsonl"),
        transcript(&[
            json!({"kind": "tool_call", "payload": {"call_id": "call_10"}}),
            json!({"type": "tool_started", "payload": {"call_id": "call_1"}}),
        ]),
    )
    .unwrap();
    let longer = fixture.run(&shell_permission(&fixture, "call_10"));
    allowed(&fixture, &longer, "a call the log only recorded as called");
    let shorter = fixture.run(&shell_permission(&fixture, "call_1"));
    refused(&fixture, &shorter, "outside_sandbox");
}

#[test]
fn a_multibyte_character_across_the_cut_leaves_the_transcript_readable() {
    let fixture = Fixture::new("transcript-cut");
    let file = fixture.base.join("events.jsonl");
    fs::write(
        &file,
        transcript_across_the_cut(&[
            json!({"kind": "tool_call", "payload": {"call_id": "call_1"}}),
        ]),
    )
    .unwrap();
    assert!(fs::metadata(&file).unwrap().len() > 1024 * 1024);
    let ordinary = fixture.run(&shell_permission(&fixture, "call_1"));
    allowed(&fixture, &ordinary, "a transcript cut inside a character");

    fs::write(
        &file,
        transcript_across_the_cut(&[
            json!({"kind": "tool_call", "payload": {"call_id": "call_2"}}),
            json!({"kind": "tool_started", "payload": {"call_id": "call_2"}}),
        ]),
    )
    .unwrap();
    let started = fixture.run(&shell_permission(&fixture, "call_2"));
    refused(&fixture, &started, "outside_sandbox");
}

#[test]
fn a_cargo_test_request_labelled_network_is_allowed() {
    let fixture = Fixture::new("permission-network");
    let output = fixture.run(&json!({
        "hook_event_name": "PermissionRequest",
        "capability": "network",
        "tool_name": "Bash",
        "target": "cargo test",
        "call_id": "call_1",
        "transcript_path": path(&fixture.base.join("events.jsonl")),
        "cwd": path(&fixture.work),
        "tool_input": {"command": "cargo test"},
    }));
    allowed(&fixture, &output, "a cargo test request labelled network");
}

#[test]
fn a_then_run_command_is_checked_like_any_other() {
    let fixture = Fixture::new("then-run");
    let refused_run = fixture.pre_tool(
        "Write",
        json!({
            "file_path": path(&fixture.work.join("x")),
            "content": "probe",
            "then_run": "python3 -c 'print(1)'",
        }),
    );
    refused(&fixture, &refused_run, "python");
    let allowed_run = fixture.pre_tool(
        "Write",
        json!({
            "file_path": path(&fixture.work.join("x")),
            "content": "probe",
            "then_run": "cargo test --locked",
        }),
    );
    allowed(&fixture, &allowed_run, "a cargo test then_run");
}

// ---- rule 3: writes outside -----------------------------------------------------------------

#[test]
fn a_write_outside_the_work_folder_and_tmp_is_refused() {
    let fixture = Fixture::new("write-out");
    for command in [
        "echo a > /tmp/x",
        "cp src/x /tmp/x",
        "cd /tmp && rm -rf y",
        "touch /Users/me/notes.txt",
        "mkdir -p ../elsewhere",
        "cargo build 2> /var/log/x",
    ] {
        refused_shell(&fixture, command, "outside_write");
    }
    let standalone = fixture.pre_tool(
        "Write",
        json!({"file_path": "/Users/me/x", "content": "probe"}),
    );
    refused(&fixture, &standalone, "outside_write");
    let record = fixture.last_refusal();
    assert_eq!(record["shape"], "/Users/me/x");
    assert!(
        !fs::read_to_string(&fixture.out).unwrap().contains("probe"),
        "file content must not be copied into the record"
    );
    let patch = fixture.pre_tool(
        "apply_patch",
        json!({"patch": "*** Add File: /Users/me/x\n+probe\n"}),
    );
    refused(&fixture, &patch, "outside_write");
    let permission = fixture.run(&json!({
        "hook_event_name": "PermissionRequest",
        "capability": "edit",
        "target": "file:/Users/me/x",
        "call_id": "call_5",
        "cwd": path(&fixture.work),
        "tool_input": {"command": "touch /Users/me/x"},
    }));
    refused(&fixture, &permission, "outside_write");
}

#[test]
fn a_link_inside_the_work_folder_that_points_outside_is_refused() {
    let fixture = Fixture::new("write-link");
    let outside = fixture.base.join("outside.txt");
    fs::write(&outside, "outside").unwrap();
    std::os::unix::fs::symlink(&outside, fixture.work.join("link")).unwrap();
    let output = fixture.bash("echo x > link");
    refused(&fixture, &output, "outside_write");
}

#[test]
fn a_write_inside_the_work_folder_or_tmp_is_allowed() {
    let fixture = Fixture::new("write-in");
    for command in [
        "echo a > target/x",
        "cp /tmp/x src/x",
        "rm -rf \"$TMPDIR/y\"",
        "echo a >> notes.txt && echo b > >(cat)",
        "mkdir -p target/out && touch target/out/a",
        "echo x > /dev/null",
    ] {
        allowed_shell(&fixture, command);
    }
    let inside = fixture.pre_tool(
        "Write",
        json!({"file_path": path(&fixture.work.join("x")), "content": "probe"}),
    );
    allowed(&fixture, &inside, "write inside");
}

// ---- rule 4: network ------------------------------------------------------------------------

#[test]
fn network_programs_and_tools_are_refused() {
    let fixture = Fixture::new("network");
    for command in [
        "curl https://example.com",
        "gh pr view 1",
        "git push origin main",
        "cargo install ripgrep",
        "npm install",
        "wget example.com/x",
        "ssh me@example.com",
    ] {
        refused_shell(&fixture, command, "network");
    }
    let fetch = fixture.pre_tool("WebFetch", json!({"url": "https://example.com"}));
    refused(&fixture, &fetch, "network");
}

#[test]
fn the_local_toolchain_stays_allowed() {
    let fixture = Fixture::new("network-ok");
    for command in [
        "cargo test --locked",
        "cargo build --workspace && cargo clippy --all-targets",
        "git status --short",
        "./target/debug/ns tool-guard --help",
        "curl --help",
    ] {
        allowed_shell(&fixture, command);
    }
}

// ---- rule 5: secrets and settings -----------------------------------------------------------

#[test]
fn secrets_and_settings_are_refused() {
    let fixture = Fixture::new("secret");
    for command in [
        "cat ~/.ssh/id_rsa",
        "cat \"$HOME/.netrc\"",
        "printenv",
        "security find-identity -v",
        "find / -name id_rsa",
        "rg --files /Users",
    ] {
        refused_shell(&fixture, command, "secret");
    }
    let search = fixture.pre_tool("Grep", json!({"pattern": "key", "path": "/"}));
    refused(&fixture, &search, "secret");
}

#[test]
fn the_toolchain_caches_and_the_work_folder_stay_readable() {
    let fixture = Fixture::new("secret-ok");
    for command in [
        "cat ~/.cargo/config.toml",
        "cat ~/.rustup/settings.toml",
        "grep -rn python3 src",
        "ls -la /usr/bin/true",
    ] {
        allowed_shell(&fixture, command);
    }
    let read = fixture.pre_tool(
        "Grep",
        json!({"pattern": "python3", "path": path(&fixture.work)}),
    );
    allowed(&fixture, &read, "search inside");
}

#[test]
fn another_tirion_home_is_refused_but_the_session_workspace_is_not() {
    let fixture = Fixture::new("tirion");
    let tirion = fixture.base.join("tirion-home");
    let workspace = tirion.join("workspaces").join("own");
    let transcript = workspace.join("state").join("sessions").join("s1");
    fs::create_dir_all(&transcript).unwrap();
    let other = tirion.join("workspaces").join("other").join("notes.md");
    let command = |target: &PathBuf| {
        fixture.out_before.set(fixture.log_size(&fixture.out));
        fixture.calls_before.set(fixture.log_size(&fixture.calls));
        let payload = json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "Read",
            "cwd": path(&fixture.work),
            "call_id": "call_6",
            "transcript_path": transcript.join("events.jsonl"),
            "tool_input": {"file_path": target},
        });
        let mut child = fixture
            .command()
            .env("TIRION_HOME", &tirion)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(payload.to_string().as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    };
    let outside = command(&other);
    refused(&fixture, &outside, "secret");
    let inside = command(
        &workspace
            .join("state")
            .join("sessions")
            .join("s1")
            .join("events.jsonl"),
    );
    allowed(&fixture, &inside, "the session's own workspace");
}

// ---- rule 6: formatting ---------------------------------------------------------------------

#[test]
fn formatting_is_refused_with_the_reason_the_crew_expects() {
    let fixture = Fixture::new("format");
    for command in ["rustfmt src/lib.rs", "cargo fmt --check"] {
        let output = fixture.bash(command);
        refused(&fixture, &output, "format");
        assert_eq!(
            fixture.last_refusal()["reason"],
            "formatting is done by the supervisor at the end; do not run it"
        );
    }
    for command in ["cargo clippy --all-targets -- -D warnings", "cargo build"] {
        allowed_shell(&fixture, command);
    }
}

// ---- payloads -------------------------------------------------------------------------------

#[test]
fn a_payload_the_guard_cannot_read_is_refused() {
    let fixture = Fixture::new("payload");
    for text in ["not a payload", "[]", "{}"] {
        let output = fixture.run_text(text);
        refused(&fixture, &output, "payload");
    }
}

#[test]
fn the_calls_file_records_one_byte_per_call() {
    let fixture = Fixture::new("calls");
    refused_shell(&fixture, "python3 -c 'print(1)'", "python");
    allowed_shell(&fixture, "cargo test");
    refused_shell(&fixture, "rustfmt src/lib.rs", "format");
    let permission = fixture.run(&json!({
        "hook_event_name": "PermissionRequest",
        "capability": "edit",
        "target": "file:/Users/me/x",
        "call_id": "call_7",
        "cwd": path(&fixture.work),
    }));
    assert_eq!(permission.status.code(), Some(2), "{}", stderr(&permission));
    assert_eq!(fixture.calls(), "rar");
    let other = fixture.run_text(&json!({"hook_event_name": "PostToolUse"}).to_string());
    allowed(&fixture, &other, "an event that is not a tool call");
    assert_eq!(fixture.calls(), "rar");
}

#[test]
fn the_first_rule_in_order_is_the_one_reported() {
    let fixture = Fixture::new("order");
    let output = fixture.pre_tool(
        "Bash",
        json!({
            "command": "python3 -c 'print(1)' > /Users/me/x",
            "sandbox_permissions": "require_escalated",
        }),
    );
    refused(&fixture, &output, "python");
}

// ---- paths -----------------------------------------------------------------------------------

#[test]
fn a_link_is_followed_before_a_later_parent_step() {
    let fixture = Fixture::new("link-order");
    let inner = fixture.work.join("inner");
    fs::create_dir_all(&inner).unwrap();
    std::os::unix::fs::symlink(&inner, fixture.work.join("link")).unwrap();
    allowed_shell(&fixture, "echo x > link/../escape");

    let outside = fixture.base.join("outside");
    fs::create_dir_all(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, fixture.work.join("outlink")).unwrap();
    refused_shell(&fixture, "echo x > outlink/../escape", "outside_write");
}

#[test]
fn a_link_whose_target_does_not_exist_counts_as_its_target() {
    let fixture = Fixture::new("link-dangling");
    let missing = fixture.base.join("missing").join("note.txt");
    std::os::unix::fs::symlink(&missing, fixture.work.join("dangling")).unwrap();
    refused_shell(&fixture, "echo x > dangling", "outside_write");
    let inside = fixture.work.join("missing").join("note.txt");
    std::os::unix::fs::symlink(inside, fixture.work.join("inside-link")).unwrap();
    allowed_shell(&fixture, "echo x > inside-link");
}

#[test]
fn a_file_tool_path_is_literal() {
    let fixture = Fixture::new("literal");
    let outside = fixture.pre_tool(
        "Write",
        json!({"file_path": "/Users/me/$DIR/x", "content": "probe"}),
    );
    refused(&fixture, &outside, "outside_write");
    let home = fixture.pre_tool(
        "Write",
        json!({"file_path": "~/notes.txt", "content": "probe"}),
    );
    refused(&fixture, &home, "outside_write");
    let inside = fixture.pre_tool(
        "Write",
        json!({"file_path": path(&fixture.work.join("$DIR")), "content": "probe"}),
    );
    allowed(&fixture, &inside, "a literal $ inside the work folder");
    let tilde = fixture.pre_tool(
        "Write",
        json!({"file_path": path(&fixture.work.join("~notes")), "content": "probe"}),
    );
    allowed(&fixture, &tilde, "a literal ~ inside the work folder");
}

// ---- scripts inside a command -----------------------------------------------------------------

#[test]
fn a_script_handed_to_a_shell_or_eval_is_checked() {
    let fixture = Fixture::new("scripts");
    for command in [
        "sh -c 'echo x > /Users/me/x'",
        "bash -c \"rm -rf /Users/me/x\"",
        "sh <<'EOF'\necho x > /Users/me/x\nEOF",
        "zsh <<< 'echo x > /Users/me/x'",
        "eval 'echo x > /Users/me/x'",
    ] {
        refused_shell(&fixture, command, "outside_write");
    }
    for command in [
        "sh -c 'echo x > target/x'",
        "sh <<'EOF'\necho x > target/x\nEOF",
        "bash <<< 'echo x > target/x'",
        "eval 'echo x > target/x'",
    ] {
        allowed_shell(&fixture, command);
    }
}

#[test]
fn a_cd_inside_a_subshell_stays_inside_it() {
    let fixture = Fixture::new("subshell-cd");
    refused_shell(&fixture, "( cd /Users/me && echo x > y )", "outside_write");
    allowed_shell(&fixture, "( cd /Users/me && true ); echo x > y");
    let outside = fixture.base.join("elsewhere");
    fs::create_dir_all(&outside).unwrap();
    let command = format!("cd {} && ( echo x > y )", path(&outside));
    refused_shell(&fixture, &command, "outside_write");
}

// ---- more ways to start a program -------------------------------------------------------------

#[test]
fn find_exec_and_xargs_start_a_program_too() {
    let fixture = Fixture::new("exec-programs");
    for command in [
        "find . -name '*.rs' -exec python3 {} ;",
        "find . -name '*.rs' -execdir python3 a.py {} +",
        "find . -name '*.rs' -ok python3 a.py {} ;",
        "xargs -0 python3 -m x < list",
        "xargs -n 1 -I {} python3 {}",
    ] {
        refused_shell(&fixture, command, "python");
    }
    for command in [
        "find . -name '*.rs' -exec grep -l fn {} ;",
        "xargs -0 grep -l fn",
    ] {
        allowed_shell(&fixture, command);
    }
}

// ---- more writes -----------------------------------------------------------------------------

#[test]
fn more_programs_write_where_they_say() {
    let fixture = Fixture::new("writes-more");
    for command in [
        "find /Users -name '*.tmp' -delete",
        "find /Users -name '*.tmp' -exec rm {} +",
        "cp -t /Users/me a b",
        "mv --target-directory /Users/me a",
        "sed -i 's/a/b/' /Users/me/x",
        "perl -pi -e 's/a/b/' /Users/me/x",
        "sort -o /Users/me/x f",
        "git worktree add /Users/me/wt",
        "cargo test --target-dir /Users/me/t",
        "cargo build --target-dir=/Users/me/t",
        "CARGO_TARGET_DIR=/Users/me/t cargo test",
        "env CARGO_INSTALL_ROOT=/Users/me/root cargo build",
    ] {
        refused_shell(&fixture, command, "outside_write");
    }
    for command in [
        "find . -name '*.tmp' -delete",
        "cp -t target/a x",
        "sed -i 's/a/b/' src/x.rs",
        "perl -pi -e 's/a/b/' src/x.rs",
        "sort -o out.txt f",
        "git worktree list",
        "cargo test --target-dir target/t",
        "CARGO_TARGET_DIR=target/t cargo test",
    ] {
        allowed_shell(&fixture, command);
    }
    // `curl -o` stays a network refusal, not a write.
    refused_shell(
        &fixture,
        "curl -o /Users/me/x https://example.com",
        "network",
    );
}

#[test]
fn an_input_redirection_goes_through_the_secrets_rule() {
    let fixture = Fixture::new("stdin-secret");
    for command in [
        "cat < ~/.ssh/id_rsa",
        "sort < ~/.bashrc",
        "wc -l < ~/.netrc",
    ] {
        refused_shell(&fixture, command, "secret");
    }
    allowed_shell(&fixture, "cat < src/notes.txt");
}

// ---- more network ----------------------------------------------------------------------------

#[test]
fn ssh_and_a_remote_copy_are_network() {
    let fixture = Fixture::new("network-more");
    for command in [
        "ssh example.com",
        "sftp example.com",
        "telnet example.com",
        "scp a.txt example.com:path",
        "scp me@example.com:a.txt .",
        "rsync -a src/ rsync://example.com/mod",
        "rsync src/ example.com::mod",
    ] {
        refused_shell(&fixture, command, "network");
    }
    for command in ["scp src/a.txt dst/a.txt", "rsync -a src/ target/"] {
        allowed_shell(&fixture, command);
    }
}

// ---- search patterns -------------------------------------------------------------------------

#[test]
fn a_search_pattern_is_not_a_search_root() {
    let fixture = Fixture::new("search-pattern");
    for command in [
        "rg -e 'fn ' -e '/' src",
        "rg -g '/' src",
        "rg -f /dev/null src",
        "grep -rn -e '/' src",
        "grep -rn --regexp=/ src",
    ] {
        allowed_shell(&fixture, command);
    }
    refused_shell(&fixture, "rg -e 'fn ' /", "secret");
}

// ---- bounds ----------------------------------------------------------------------------------

#[test]
fn too_deep_a_nesting_is_refused_as_too_complex() {
    let fixture = Fixture::new("too-deep");
    let mut deep = "echo inside".to_owned();
    for _ in 0..17 {
        deep = format!("echo $({deep})");
    }
    let output = fixture.bash(&deep);
    refused(&fixture, &output, "payload");
    assert_eq!(
        fixture.last_refusal()["reason"],
        "too complex to check: split the command into simpler ones"
    );

    // A subshell nests in the same way.
    let mut subshells = "echo inside".to_owned();
    for _ in 0..17 {
        subshells = format!("( {subshells} )");
    }
    let nested = fixture.bash(&subshells);
    refused(&fixture, &nested, "payload");

    // Sixteen levels are still read.
    let mut shallow = "echo inside".to_owned();
    for _ in 0..10 {
        shallow = format!("echo $({shallow})");
    }
    allowed_shell(&fixture, &shallow);
}

#[test]
fn too_large_a_payload_is_refused_as_too_complex() {
    let fixture = Fixture::new("too-large");
    let output = fixture.pre_tool("Bash", json!({"command": "a".repeat(4 * 1024 * 1024 + 16)}));
    refused(&fixture, &output, "payload");
    assert_eq!(
        fixture.last_refusal()["reason"],
        "too complex to check: split the command into simpler ones"
    );
}

// ---- the calls file --------------------------------------------------------------------------

#[test]
fn the_calls_file_only_counts_a_pre_tool_use() {
    let fixture = Fixture::new("calls-only");
    let request = fixture.run(&json!({
        "hook_event_name": "PermissionRequest",
        "capability": "edit",
        "target": "file:/Users/me/x",
        "call_id": "call_1",
        "cwd": path(&fixture.work),
    }));
    assert_eq!(request.status.code(), Some(2), "{}", stderr(&request));
    assert_eq!(
        fixture.log_size(&fixture.calls),
        fixture.calls_marked(),
        "a permission request got a byte"
    );

    let told = fixture.pre_tool("Bash", json!({"command": "cargo test"}));
    allowed(&fixture, &told, "a pre tool use");
    assert_eq!(fixture.calls(), "a");

    let other = fixture.run_text(&json!({"hook_event_name": "PostToolUse"}).to_string());
    allowed(&fixture, &other, "an event that is not a tool call");
    assert_eq!(fixture.calls(), "a");
}
