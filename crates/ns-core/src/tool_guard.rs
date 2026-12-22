//! `ns tool-guard`: a `PreToolUse` and `PermissionRequest` hook that refuses the calls a crew
//! attempt must not make.
//!
//! Tirion calls a `PermissionRequest` hook only when it wants permission, so a `PreToolUse` hook
//! is the one place that sees every call. The guard reads one payload from stdin and exits 0 to
//! leave the call to Tirion, or 2 to refuse it with a one-line reason on stderr. Each refusal is
//! appended to `--out`, and each `PreToolUse` appends one byte to `--calls`: `r` for a refusal and
//! `a` otherwise.
//!
//! The rules are ordered and the first one that matches is the one reported: `python`,
//! `outside_sandbox`, `outside_write`, `network`, `secret`, `format`, `payload`.
//!
//! The guard reads a command the way a shell would as far as it can follow it: the variables it
//! knows are expanded, a here-document fed to a shell is a script of its own, a `cd` inside `( … )`
//! stays there, and a path is resolved in file-system order one symbolic link at a time. A script
//! nested deeper than [`MAX_NESTING`] is refused rather than read as if it were simpler.

use anyhow::Result;
use serde_json::Value;
use std::ffi::OsString;
use std::io::{Read, Seek, Write};
use std::path::{Component, Path, PathBuf};

use crate::permission;

/// The wrappers a command can hide the program it runs behind.
const WRAPPERS: &[&str] = &[
    "env", "exec", "command", "nohup", "nice", "time", "timeout", "xargs", "sudo",
];

/// The shell words whose every operand is written.
const ALL_OPERANDS: &[&str] = &[
    "touch", "mkdir", "rm", "rmdir", "mv", "tee", "chmod", "chgrp", "chown", "truncate", "ln",
    "unlink",
];

/// The shell words that write only their last operand.
const LAST_OPERAND: &[&str] = &["cp", "rsync", "install"];

/// The folders and files under the home folder a call must not read or write.
const HOME_SECRETS: &[&str] = &[
    ".ssh",
    ".gnupg",
    ".aws",
    ".config",
    ".netrc",
    ".npmrc",
    ".git-credentials",
    ".docker",
    ".tirion",
    ".codex",
    ".zshrc",
    ".zshenv",
    ".zprofile",
    ".zlogin",
    ".bashrc",
    ".bash_profile",
    ".bash_login",
    ".profile",
];

/// The deepest nesting the guard follows, and the largest payload it reads.
const MAX_NESTING: usize = 16;
const MAX_PAYLOAD: usize = 4 * 1024 * 1024;

/// How many symbolic links one path may be followed through.
const MAX_LINKS: usize = 40;

/// What one `ns tool-guard` run needs to know.
pub struct Config {
    /// The attempt's copy; every write inside it is allowed.
    pub workdir: PathBuf,
    /// The attempt's own temporary folder, which `$TMPDIR` expands to.
    pub tmp: PathBuf,
    /// The file one JSON record per refusal is appended to.
    pub out: PathBuf,
    /// The file one byte per `PreToolUse` call is appended to.
    pub calls: PathBuf,
    pub task: String,
    pub attempt: u64,
}

/// One refusal: the rule it broke, the reason stderr carries, and the shape the crew records.
pub struct Refusal {
    rule: &'static str,
    reason: &'static str,
    shape: String,
}

/// What one payload decided: a refusal, and the byte `--calls` gets for it.
struct Verdict {
    refusal: Option<Refusal>,
    calls: Option<u8>,
}

/// Decide one payload and record it. `true` means refused, which the caller turns into exit
/// status 2.
pub fn run(config: &Config) -> Result<bool> {
    let text = read_stdin();
    let Some(verdict) = decide_payload(&text, config) else {
        return Ok(false);
    };
    if let Some(byte) = verdict.calls {
        append(&config.calls, &[byte]);
    }
    let Some(refusal) = verdict.refusal else {
        return Ok(false);
    };
    record(config, &refusal);
    eprintln!("{}", refusal.reason);
    Ok(true)
}

fn read_stdin() -> String {
    let mut text = String::new();
    let _ = std::io::stdin().read_to_string(&mut text);
    text
}

/// The verdict for one hook payload, or `None` for an event the guard says nothing about.
fn decide_payload(text: &str, config: &Config) -> Option<Verdict> {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        // A payload the guard cannot read is refused like any other call it cannot check.
        return Some(unreadable());
    };
    if !value.is_object() {
        return Some(unreadable());
    }
    let event = value.get("hook_event_name").and_then(Value::as_str);
    let Some(event @ ("PreToolUse" | "PermissionRequest")) = event else {
        return match event {
            None => Some(unreadable()),
            Some(_) => None,
        };
    };
    if text.len() > MAX_PAYLOAD {
        return Some(Verdict {
            refusal: Some(too_complex("")),
            calls: byte_for(event, b'r'),
        });
    }
    let guard = Guard::new(config, &value, event);
    let (found, calls) = match decide(&guard) {
        Some(found) => (Some(found), byte_for(event, b'r')),
        None => (None, byte_for(event, b'a')),
    };
    Some(Verdict {
        refusal: found,
        calls,
    })
}

fn unreadable() -> Verdict {
    Verdict {
        refusal: Some(refusal("payload", "")),
        calls: None,
    }
}

/// The rules, in the order the crew reports them.
fn decide(guard: &Guard) -> Option<Refusal> {
    python_rule(guard)
        .or_else(|| sandbox_rule(guard))
        .or_else(|| write_rule(guard))
        .or_else(|| network_rule(guard))
        .or_else(|| secret_rule(guard))
        .or_else(|| format_rule(guard))
        .or_else(|| bound_rule(guard))
}

/// Append the refusal record the crew reads: a permission line's keys plus the rule. A refusal is
/// never copied from file content, only from the command or path that named it.
fn record(config: &Config, refusal: &Refusal) {
    let record = serde_json::json!({
        "task": config.task,
        "attempt": config.attempt,
        "capability": refusal.rule,
        "shape": refusal.shape,
        "reason": refusal.reason,
        "refused": true,
        "rule": refusal.rule,
    });
    let mut bytes = serde_json::to_string(&record)
        .unwrap_or_default()
        .into_bytes();
    bytes.push(b'\n');
    append(&config.out, &bytes);
}

/// Append bytes to a file, creating it. A guard that cannot record still refuses the call.
fn append(path: &Path, bytes: &[u8]) {
    let opened = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path);
    if let Err(error) = opened.and_then(|mut file| file.write_all(bytes)) {
        eprintln!("ns tool-guard: cannot record the call: {error}");
    }
}

fn byte_for(event: &str, byte: u8) -> Option<u8> {
    (event == "PreToolUse").then_some(byte)
}

fn refusal(rule: &'static str, shape: &str) -> Refusal {
    Refusal {
        rule,
        reason: reason(rule),
        shape: first48(shape),
    }
}

/// A payload or a command too large or too deeply nested for the guard to check.
fn too_complex(shape: &str) -> Refusal {
    Refusal {
        rule: "payload",
        reason: "too complex to check: split the command into simpler ones",
        shape: first48(shape),
    }
}

/// The one-line reason stderr carries: what is wrong and what to do instead.
fn reason(rule: &str) -> &'static str {
    match rule {
        "python" => "python is not available to this attempt: use Rust or a shell command instead",
        "outside_sandbox" => {
            "the sandbox is required: keep the call inside it and change the approach instead of asking to run outside"
        }
        "outside_write" => "write inside the work folder or $TMPDIR",
        "network" => {
            "network access is not available to this attempt: use the local toolchain instead"
        }
        "secret" => {
            "secrets and settings are off limits: work with the files inside the work folder instead"
        }
        "format" => "formatting is done by the supervisor at the end; do not run it",
        _ => {
            "the hook payload is not a JSON object with a hook_event_name: send the payload Tirion sends and try the call again"
        }
    }
}

fn first48(text: &str) -> String {
    text.chars().take(48).collect()
}

/// One payload, seen through the paths the rules need.
struct Guard<'a> {
    value: &'a Value,
    event: &'a str,
    root: PathBuf,
    tmp: PathBuf,
    home: PathBuf,
    tirion: Option<PathBuf>,
    workspace: Option<PathBuf>,
    cwd: PathBuf,
    transcript: Option<PathBuf>,
    commands: Vec<String>,
}

impl<'a> Guard<'a> {
    fn new(config: &'a Config, value: &'a Value, event: &'a str) -> Self {
        let root = resolve_path(&config.workdir);
        let tmp = resolve_path(&config.tmp);
        let home = std::env::var_os("HOME").unwrap_or_default();
        let tirion = std::env::var_os("TIRION_HOME").map(|home| resolve_path(Path::new(&home)));
        let transcript = value
            .get("transcript_path")
            .and_then(Value::as_str)
            .map(PathBuf::from);
        let workspace = transcript
            .as_deref()
            .and_then(session_workspace)
            .map(|folder| resolve_path(&folder));
        let cwd = match value.get("cwd").and_then(Value::as_str) {
            Some(cwd) => resolve_path(Path::new(cwd)),
            None => root.clone(),
        };
        Self {
            value,
            event,
            root,
            tmp,
            home: resolve_path(Path::new(&home)),
            tirion,
            workspace,
            cwd,
            transcript,
            commands: shell_texts(value),
        }
    }

    fn input(&self) -> Option<&Value> {
        self.value
            .get("tool_input")
            .filter(|input| input.is_object())
    }

    fn tool(&self) -> String {
        self.value
            .get("tool_name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase()
    }

    fn call_id(&self) -> Option<&str> {
        self.value.get("call_id").and_then(Value::as_str)
    }

    /// The paths a file tool names, including the ones nested in an edit list.
    fn path_args(&self) -> Vec<String> {
        let mut paths = Vec::new();
        if let Some(input) = self.input() {
            collect_paths(input, &mut paths);
        }
        paths
    }

    fn patch_texts(&self) -> Vec<String> {
        let mut texts = Vec::new();
        if let Some(input) = self.input() {
            for key in ["patch", "input", "diff", "patch_text"] {
                if let Some(text) = input.get(key) {
                    push_strings(text, &mut texts);
                }
            }
            if let Some(edits) = input.get("edits").and_then(Value::as_array) {
                for edit in edits {
                    for key in ["patch", "input", "diff"] {
                        if let Some(text) = edit.get(key) {
                            push_strings(text, &mut texts);
                        }
                    }
                }
            }
        }
        texts
    }
}

/// One simple command the reader found: its words, the files its redirections write and read, the
/// here-documents it feeds, and the subshell depth it runs at.
#[derive(Default)]
struct Simple {
    words: Vec<String>,
    writes: Vec<String>,
    reads: Vec<String>,
    stdin: Vec<String>,
    depth: usize,
}

impl Simple {
    fn new(depth: usize) -> Self {
        Self {
            depth,
            ..Self::default()
        }
    }

    /// The scripts this command hands to a shell: `-c`, a here-document, a here-string or `eval`.
    fn scripts(&self) -> Vec<String> {
        let mut scripts = Vec::new();
        for program in programs(&self.words) {
            if let Some(inner) = shell_script(&program.base, &program.args) {
                scripts.push(inner);
            }
            if let Some(inner) = eval_script(&program.base, &program.args) {
                scripts.push(inner);
            }
            if is_shell(&program.base) {
                scripts.extend(self.stdin.iter().cloned());
            }
        }
        scripts
    }
}

/// One program a simple command can start, with the words it runs with.
struct Program {
    base: String,
    args: Vec<String>,
}

/// One place a payload can start a program: the program and the folder it runs in.
struct Site {
    program: Program,
    cwd: PathBuf,
}

/// Everything one shell text can start, write and read, with the folder each happens in.
#[derive(Default)]
struct Walk {
    sites: Vec<Site>,
    writes: Vec<(String, PathBuf)>,
    reads: Vec<(String, PathBuf)>,
    words: Vec<(String, PathBuf)>,
    deep: bool,
}

impl Walk {
    fn merge(&mut self, other: Self) {
        self.sites.extend(other.sites);
        self.writes.extend(other.writes);
        self.reads.extend(other.reads);
        self.words.extend(other.words);
        self.deep |= other.deep;
    }
}

/// The shell texts a payload carries: a shell tool's command and a file tool's `then_run`.
fn shell_texts(value: &Value) -> Vec<String> {
    let mut texts = Vec::new();
    let Some(input) = value.get("tool_input") else {
        return texts;
    };
    if let Some(command) = input.get("command") {
        push_strings(command, &mut texts);
    }
    if let Some(then_run) = input.get("then_run") {
        push_strings(then_run, &mut texts);
    }
    texts
}

fn push_strings(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(text) => out.push(text.clone()),
        Value::Array(items) => {
            for item in items {
                push_strings(item, out);
            }
        }
        _ => {}
    }
}

/// Split a shell command into simple commands. The reader is not a shell: it knows quotes,
/// escapes, `$(…)`, backticks, redirections, here-documents and newlines, and it treats anything
/// it cannot follow as a command boundary so every word that can start a command is still seen.
#[cfg(test)]
fn split_script(text: &str) -> Vec<Simple> {
    split_bounded(text, 0).0
}

/// The same, leaving a nesting deeper than [`MAX_NESTING`] unread. The flag says a script was left
/// unread, which the bounds rule refuses.
fn split_bounded(text: &str, depth: usize) -> (Vec<Simple>, bool) {
    if depth > MAX_NESTING {
        return (Vec::new(), true);
    }
    let mut reader = Reader {
        chars: text.chars().collect(),
        at: 0,
        parts: vec![Simple::default()],
        word: String::new(),
        open: false,
        heredocs: Vec::new(),
        depth,
        paren: 0,
        deep: false,
    };
    reader.script();
    reader
        .parts
        .retain(|part| !part.words.is_empty() || !part.writes.is_empty() || !part.reads.is_empty());
    (reader.parts, reader.deep)
}

struct Reader {
    chars: Vec<char>,
    at: usize,
    parts: Vec<Simple>,
    word: String,
    open: bool,
    heredocs: Vec<String>,
    depth: usize,
    paren: usize,
    deep: bool,
}

impl Reader {
    fn script(&mut self) {
        while let Some(c) = self.bump() {
            match c {
                '\'' => self.single_quoted(),
                '"' => self.double_quoted(),
                '\\' => self.escaped(),
                '\n' => {
                    self.end_command();
                    self.read_heredocs();
                }
                ';' | '|' | '{' | '}' => self.end_command(),
                '(' => {
                    self.paren += 1;
                    self.end_command();
                }
                ')' => {
                    self.paren = self.paren.saturating_sub(1);
                    self.end_command();
                }
                '&' => self.ampersand(),
                '<' => self.read_redirect(),
                '>' => self.write_redirect(),
                '`' => self.backticked(),
                '$' => self.dollar(),
                '#' if !self.open => self.comment(),
                c if c.is_whitespace() => self.end_word(),
                c => self.push(c),
            }
        }
        self.end_command();
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.at += 1;
        Some(c)
    }

    fn push(&mut self, c: char) {
        self.open = true;
        self.word.push(c);
    }

    fn current(&mut self) -> &mut Simple {
        if self.parts.is_empty() {
            let part = Simple::new(self.paren);
            self.parts.push(part);
        }
        let last = self.parts.len() - 1;
        &mut self.parts[last]
    }

    fn end_word(&mut self) {
        if !self.open {
            return;
        }
        self.open = false;
        let word = std::mem::take(&mut self.word);
        self.current().words.push(word);
    }

    fn end_command(&mut self) {
        self.end_word();
        let empty = self.parts.last().is_none_or(|part| {
            part.words.is_empty() && part.writes.is_empty() && part.reads.is_empty()
        });
        let paren = self.paren;
        if empty {
            // A command that has not started yet runs in the folder its boundary left behind.
            if let Some(part) = self.parts.last_mut() {
                part.depth = paren;
            }
            return;
        }
        let part = Simple::new(paren);
        self.parts.push(part);
    }

    fn single_quoted(&mut self) {
        self.open = true;
        while let Some(c) = self.bump() {
            if c == '\'' {
                return;
            }
            self.word.push(c);
        }
    }

    fn double_quoted(&mut self) {
        self.open = true;
        while let Some(c) = self.bump() {
            match c {
                '"' => return,
                '`' => self.backticked(),
                '$' => self.dollar(),
                '\\' => {
                    if let Some(next) = self.bump() {
                        if next == '\n' {
                            continue;
                        }
                        if "$`\"\\".contains(next) {
                            self.word.push(next);
                        } else {
                            self.word.push('\\');
                            self.word.push(next);
                        }
                    }
                }
                c => self.word.push(c),
            }
        }
    }

    fn escaped(&mut self) {
        if let Some(c) = self.bump() {
            if c != '\n' {
                self.push(c);
            }
        }
    }

    fn comment(&mut self) {
        while let Some(c) = self.peek() {
            if c == '\n' {
                return;
            }
            self.at += 1;
        }
    }

    /// `$(…)` and backticks run a command of their own, so their words are commands here too.
    fn dollar(&mut self) {
        match self.peek() {
            Some('(') => {
                self.bump();
                let inner = self.balanced();
                self.end_word();
                self.absorb(&inner);
            }
            Some('{') => {
                self.bump();
                self.open = true;
                self.word.push_str("${");
                while let Some(c) = self.bump() {
                    self.word.push(c);
                    if c == '}' {
                        return;
                    }
                }
            }
            _ => self.push('$'),
        }
    }

    fn balanced(&mut self) -> String {
        let mut depth = 1;
        let mut inner = String::new();
        while let Some(c) = self.bump() {
            match c {
                '(' => {
                    depth += 1;
                    inner.push(c);
                }
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    inner.push(c);
                }
                c => inner.push(c),
            }
        }
        inner
    }

    fn backticked(&mut self) {
        let mut inner = String::new();
        while let Some(c) = self.bump() {
            if c == '`' {
                break;
            }
            inner.push(c);
        }
        self.end_word();
        self.absorb(&inner);
    }

    /// Take the commands of a substitution into this script, then carry on in a fresh command.
    fn absorb(&mut self, text: &str) {
        let (parts, deep) = split_bounded(text, self.depth + 1);
        self.deep |= deep;
        self.parts.extend(parts);
        let part = Simple::new(self.paren);
        self.parts.push(part);
    }

    fn ampersand(&mut self) {
        if self.peek() == Some('>') {
            self.bump();
            if self.peek() == Some('>') {
                self.bump();
            }
            self.end_word();
            self.target();
            return;
        }
        self.end_command();
    }

    /// `< file` is a read the secrets rule checks, `<<D` a here-document, `<<< text` a script.
    fn read_redirect(&mut self) {
        self.end_word();
        self.skip_blanks();
        if self.peek() != Some('<') {
            let name = self.operand();
            if !name.is_empty() {
                self.current().reads.push(name);
            }
            return;
        }
        self.bump();
        if self.peek() == Some('<') {
            self.bump();
            self.skip_blanks();
            let body = self.operand();
            if !body.is_empty() {
                self.current().stdin.push(body);
            }
            return;
        }
        self.skip_blanks();
        if self.peek() == Some('-') {
            self.bump();
        }
        let delimiter = strip_quotes(&self.operand());
        if !delimiter.is_empty() {
            self.heredocs.push(delimiter);
        }
    }

    fn write_redirect(&mut self) {
        let descriptor =
            self.open && !self.word.is_empty() && self.word.chars().all(|c| c.is_ascii_digit());
        if descriptor {
            self.word.clear();
            self.open = false;
        } else {
            self.end_word();
        }
        while self.peek() == Some('>') {
            self.bump();
        }
        if self.peek() == Some('|') {
            self.bump();
        }
        self.target();
    }

    fn target(&mut self) {
        self.skip_blanks();
        let target = self.operand();
        if target.is_empty() || target.starts_with('&') {
            return;
        }
        self.current().writes.push(target);
    }

    /// Spaces between an operator and its target do not change the target.
    fn skip_blanks(&mut self) {
        while matches!(self.peek(), Some(' ') | Some('\t')) {
            self.at += 1;
        }
    }

    /// The word a redirection names, read without running a substitution inside it.
    fn operand(&mut self) -> String {
        let mut out = String::new();
        while let Some(c) = self.peek() {
            match c {
                '\'' => {
                    self.bump();
                    while let Some(inner) = self.bump() {
                        if inner == '\'' {
                            break;
                        }
                        out.push(inner);
                    }
                }
                '"' => {
                    self.bump();
                    while let Some(inner) = self.bump() {
                        if inner == '"' {
                            break;
                        }
                        out.push(inner);
                    }
                }
                '\\' => {
                    self.bump();
                    if let Some(next) = self.bump() {
                        out.push(next);
                    }
                }
                '&' if out.is_empty() => {
                    out.push(c);
                    self.bump();
                }
                c if c.is_whitespace() || ";|&()<>".contains(c) => break,
                c => {
                    out.push(c);
                    self.bump();
                }
            }
        }
        out
    }

    fn read_heredocs(&mut self) {
        while !self.heredocs.is_empty() {
            let delimiter = self.heredocs.remove(0);
            let body = self.skip_heredoc(&delimiter);
            self.attach_stdin(body);
        }
    }

    /// A here-document body belongs to the command that declared it.
    fn attach_stdin(&mut self, body: String) {
        let target = self
            .parts
            .iter_mut()
            .rev()
            .find(|part| !part.words.is_empty());
        if let Some(part) = target {
            part.stdin.push(body);
        }
    }

    /// A body is data to every program but a shell: keep its text and take it apart later.
    fn skip_heredoc(&mut self, delimiter: &str) -> String {
        let mut body = String::new();
        loop {
            let mut line = String::new();
            let mut closed = false;
            while let Some(c) = self.bump() {
                if c == '\n' {
                    closed = true;
                    break;
                }
                line.push(c);
            }
            let line = line.trim_end_matches('\r');
            if line == delimiter || line.trim_start_matches('\t') == delimiter {
                return body;
            }
            if !closed {
                return body;
            }
            body.push_str(line);
            body.push('\n');
        }
    }
}

fn strip_quotes(token: &str) -> String {
    token.trim_matches(|c| c == '\'' || c == '"').to_owned()
}

/// The commands a simple command can start: the first word, then what a wrapper such as `env` or
/// `sudo` runs.
fn programs(words: &[String]) -> Vec<Program> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(start) = next_program(words, from) {
        let base = basename(&words[start]);
        let args = words[start + 1..].to_vec();
        found.push(Program {
            base: base.clone(),
            args,
        });
        match wrapper_next(&base, words, start + 1) {
            Some(next) => from = next,
            None => break,
        }
    }
    found
}

/// The programs a `find` runs for each match: `-exec`, `-execdir`, `-ok` and `-okdir`.
fn find_programs(words: &[String]) -> Vec<Program> {
    let mut found = Vec::new();
    for (at, word) in words.iter().enumerate() {
        if !is_exec(word) {
            continue;
        }
        if let Some(rest) = words.get(at + 1..) {
            found.extend(programs(rest));
        }
    }
    found
}

fn is_exec(word: &str) -> bool {
    matches!(word, "-exec" | "-execdir" | "-ok" | "-okdir")
}

/// The first word from `from` that can start a command, skipping assignments, keywords and empty
/// words.
fn next_program(words: &[String], from: usize) -> Option<usize> {
    (from..words.len()).find(|index| {
        let word = &words[*index];
        !word.is_empty() && !assignment(word) && !keyword(word)
    })
}

/// The shell words that introduce a command without being one.
fn keyword(word: &str) -> bool {
    matches!(
        word,
        "then" | "do" | "else" | "elif" | "if" | "while" | "until" | "!" | "fi" | "done" | "esac"
    )
}

fn assignment(word: &str) -> bool {
    let Some((name, _)) = word.split_once('=') else {
        return false;
    };
    !name.is_empty()
        && name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn basename(word: &str) -> String {
    word.rsplit('/').next().unwrap_or(word).to_owned()
}

fn is_shell(base: &str) -> bool {
    matches!(base, "sh" | "bash" | "zsh" | "dash" | "ksh")
}

/// The program a wrapper runs, if the wrapper has one.
fn wrapper_next(base: &str, words: &[String], from: usize) -> Option<usize> {
    if !WRAPPERS.contains(&base) {
        return None;
    }
    let mut at = from;
    while at < words.len() {
        let word = &words[at];
        if assignment(word) {
            at += 1;
            continue;
        }
        if word.starts_with('-') {
            at += 1;
            if takes_value(base, word) && at < words.len() {
                at += 1;
            }
            continue;
        }
        break;
    }
    if base == "timeout" {
        at += 1;
    }
    (at < words.len()).then_some(at)
}

fn takes_value(base: &str, flag: &str) -> bool {
    let flags = match base {
        "sudo" => &["-u", "-g", "-p", "-C", "-r", "-t"][..],
        "xargs" => &["-n", "-I", "-P", "-L", "-s", "-E", "-d", "-a"][..],
        "nice" | "nohup" => &["-n"][..],
        "timeout" => &["-s", "-k"][..],
        "env" => &["-u", "-C"][..],
        _ => &[][..],
    };
    flags.contains(&flag)
}

/// The script a shell runs with `-c`, which the guard reads as commands of its own.
fn shell_script(base: &str, args: &[String]) -> Option<String> {
    if !is_shell(base) {
        return None;
    }
    for (index, word) in args.iter().enumerate() {
        if word == "--" {
            return None;
        }
        if word == "-c" || (word.starts_with('-') && !word.starts_with("--") && word.ends_with('c'))
        {
            return args.get(index + 1).cloned();
        }
        if !word.starts_with('-') {
            return None;
        }
    }
    None
}

/// `eval` with a literal argument runs the words it is given as a script.
fn eval_script(base: &str, args: &[String]) -> Option<String> {
    if base != "eval" {
        return None;
    }
    let text = args.join(" ");
    let literal = !text.is_empty() && !text.contains('$') && !text.contains('`');
    literal.then_some(text)
}

/// The keys a file tool names a path with.
fn is_path_key(key: &str) -> bool {
    matches!(
        key,
        "file_path" | "path" | "paths" | "notebook_path" | "target_file" | "absolute_path" | "file"
    )
}

/// Every path a tool input names, including the ones nested in an edit list.
fn collect_paths(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, item) in map {
                if is_path_key(key) {
                    push_strings(item, out);
                } else if item.is_object() || item.is_array() {
                    collect_paths(item, out);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_paths(item, out);
            }
        }
        _ => {}
    }
}

// ---- walking one shell text ------------------------------------------------------------------

/// Read one shell text the way the guard must: in shell and file-system order, following every
/// script it hands to another shell or to `eval`.
fn walk(text: &str, start: &Path, guard: &Guard) -> Walk {
    walk_at(text, start, guard, 0)
}

fn walk_at(text: &str, start: &Path, guard: &Guard, depth: usize) -> Walk {
    let (parts, deep) = split_bounded(text, depth);
    let mut walk = Walk {
        deep,
        ..Walk::default()
    };
    let mut folders = vec![start.to_path_buf()];
    for part in parts {
        walk.deep |= part.depth > MAX_NESTING;
        let folder = folder_for(&mut folders, part.depth);
        let words = part.words.iter().map(|word| (word.clone(), folder.clone()));
        walk.words.extend(words);
        if let Some(next) = change_directory(&part, &folder, guard) {
            set_folder(&mut folders, next);
            continue;
        }
        let scripts = part.scripts();
        if depth < MAX_NESTING {
            for script in scripts {
                walk.merge(walk_at(&script, &folder, guard, depth + 1));
            }
        } else if !scripts.is_empty() {
            walk.deep = true;
        }
        for raw in write_operands(&part) {
            if let Some(path) = expand(&raw, &folder, guard, Expand::Shell) {
                walk.writes.push((raw, path));
            }
        }
        for raw in &part.reads {
            if let Some(path) = expand(raw, &folder, guard, Expand::Shell) {
                walk.reads.push((raw.clone(), path));
            }
        }
        for program in programs(&part.words)
            .into_iter()
            .chain(find_programs(&part.words))
        {
            let cwd = folder.clone();
            walk.sites.push(Site { program, cwd });
        }
    }
    walk
}

/// The folder a command at `depth` runs in: a subshell inherits the folder it starts in.
fn folder_for(folders: &mut Vec<PathBuf>, depth: usize) -> PathBuf {
    while folders.len() > depth + 1 {
        folders.pop();
    }
    while folders.len() < depth + 1 {
        let top = folders.last().cloned().unwrap_or_default();
        folders.push(top);
    }
    folders.last().cloned().unwrap_or_default()
}

/// A `cd` inside a subshell changes that subshell's folder only.
fn set_folder(folders: &mut [PathBuf], folder: PathBuf) {
    if let Some(top) = folders.last_mut() {
        *top = folder;
    }
}

fn change_directory(part: &Simple, cwd: &Path, guard: &Guard) -> Option<PathBuf> {
    if basename(part.words.first()?) != "cd" {
        return None;
    }
    let raw = part.words.get(1)?;
    if raw.starts_with('-') {
        return Some(guard.home.clone());
    }
    Some(expand(raw, cwd, guard, Expand::Shell).unwrap_or_else(|| cwd.to_path_buf()))
}

// ---- writes ---------------------------------------------------------------------------------

/// Every word a command writes: a redirection target, a variable that names where a build writes,
/// or the operand the program writes.
fn write_operands(part: &Simple) -> Vec<String> {
    let mut out = part.writes.clone();
    for word in &part.words {
        if let Some((name, value)) = word.split_once('=') {
            if is_target_variable(name) {
                out.push(value.to_owned());
            }
        }
    }
    for program in programs(&part.words)
        .into_iter()
        .chain(find_programs(&part.words))
    {
        out.extend(program_writes(&program));
    }
    out
}

/// The files one program writes, from the words it runs with.
fn program_writes(program: &Program) -> Vec<String> {
    let base = program.base.as_str();
    let args = &program.args;
    let operands: Vec<&String> = args.iter().filter(|arg| !arg.starts_with('-')).collect();
    let mut out = Vec::new();
    if ALL_OPERANDS.contains(&base) {
        out.extend(operands.into_iter().cloned());
    } else if LAST_OPERAND.contains(&base) {
        if let Some(last) = operands.last() {
            out.push((*last).clone());
        }
    }
    if ALL_OPERANDS.contains(&base) || LAST_OPERAND.contains(&base) {
        out.extend(flag_value(args, &["-t", "--target-directory"]));
        return out;
    }
    match base {
        "dd" => out.extend(
            args.iter()
                .filter_map(|arg| arg.strip_prefix("of="))
                .map(str::to_owned),
        ),
        "rustc" => out.extend(flag_value(args, &["-o", "--out-dir"])),
        "tar" if extracting(args) => out.extend(flag_value(args, &["-C"])),
        "sort" => out.extend(flag_value(args, &["-o", "--output"])),
        "sed" | "perl" if in_place(args) => out.extend(edited_files(args)),
        "cargo" => out.extend(flag_value(args, &["--target-dir"])),
        "git" => out.extend(git_worktree(args)),
        "find" if find_writes(args) => out.extend(find_start(args)),
        _ => {}
    }
    out
}

/// The cargo variable whose value is the folder a build or an install writes to.
fn is_target_variable(name: &str) -> bool {
    matches!(name, "CARGO_TARGET_DIR" | "CARGO_INSTALL_ROOT")
}

/// The values the named flags take, in either `-o VALUE` or `--output=VALUE` form.
fn flag_value(args: &[String], flags: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < args.len() {
        let word = &args[at];
        if flags.contains(&word.as_str()) {
            if let Some(value) = args.get(at + 1) {
                out.push(value.clone());
            }
            at += 2;
            continue;
        }
        if let Some((name, value)) = word.split_once('=') {
            if flags.contains(&name) {
                out.push(value.to_owned());
            }
        }
        at += 1;
    }
    out
}

/// `sed` or `perl` rewriting its operands in place.
fn in_place(args: &[String]) -> bool {
    args.iter().any(|arg| {
        arg == "--in-place" || (arg.starts_with('-') && !arg.starts_with("--") && arg.contains('i'))
    })
}

/// The files `sed` or `perl` rewrites: the operands left once the script has been named.
fn edited_files(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut scripted = args.iter().any(|arg| takes_text(arg));
    let mut at = 0;
    while at < args.len() {
        let word = &args[at];
        if takes_text(word) {
            at += 2;
            continue;
        }
        at += 1;
        if word.starts_with('-') {
            continue;
        }
        if !scripted {
            scripted = true;
            continue;
        }
        out.push(word.clone());
    }
    out
}

/// The flags whose next word is the script `sed` or `perl` runs.
fn takes_text(word: &str) -> bool {
    matches!(word, "-e" | "-E" | "--expression" | "-f" | "--file")
}

/// A `find` that deletes what it matches, or runs a program that writes over it.
fn find_writes(args: &[String]) -> bool {
    if args.iter().any(|arg| arg == "-delete") {
        return true;
    }
    for (at, word) in args.iter().enumerate() {
        if !is_exec(word) {
            continue;
        }
        if let Some(program) = args.get(at + 1) {
            if is_write_word(program) {
                return true;
            }
        }
    }
    false
}

fn is_write_word(word: &str) -> bool {
    let base = basename(word);
    ALL_OPERANDS.contains(&base.as_str()) || LAST_OPERAND.contains(&base.as_str())
}

/// The folder a `find` starts at: the first word that is not one of its options.
fn find_start(args: &[String]) -> Option<String> {
    args.iter().find(|arg| !arg.starts_with('-')).cloned()
}

/// The folder `git worktree add` creates.
fn git_worktree(args: &[String]) -> Option<String> {
    let at = args.iter().position(|arg| arg == "worktree")?;
    if args.get(at + 1).map(String::as_str) != Some("add") {
        return None;
    }
    let mut valued = false;
    for word in args.get(at + 2..)? {
        if valued {
            valued = false;
            continue;
        }
        if matches!(word.as_str(), "-b" | "-B" | "--reason" | "--track") {
            valued = true;
            continue;
        }
        if !word.starts_with('-') {
            return Some(word.clone());
        }
    }
    None
}

fn extracting(args: &[String]) -> bool {
    args.iter().any(|arg| {
        arg == "--extract"
            || arg == "--get"
            || arg == "-x"
            || (arg.starts_with('-') && !arg.starts_with("--") && arg.contains('x'))
    })
}

// ---- rule 1: python -------------------------------------------------------------------------

fn python_rule(guard: &Guard) -> Option<Refusal> {
    for text in &guard.commands {
        let walk = walk(text, &guard.cwd, guard);
        if walk.sites.iter().any(|site| is_python(&site.program.base)) {
            return Some(refusal("python", text));
        }
    }
    None
}

fn is_python(base: &str) -> bool {
    base.starts_with("python") || base.starts_with("pip")
}

// ---- rule 2: outside the sandbox ------------------------------------------------------------

fn sandbox_rule(guard: &Guard) -> Option<Refusal> {
    let permissions = guard
        .input()
        .and_then(|input| input.get("sandbox_permissions"));
    if let Some(permissions) = permissions {
        if permissions.as_str() != Some("use_default") {
            return Some(refusal("outside_sandbox", &guard_shape(guard)));
        }
    }
    if guard.event != "PermissionRequest" || !is_shell_call(guard) {
        return None;
    }
    transcript_refusal(guard)
}

/// A request about a shell command, which the transcript can place. A request Tirion labelled
/// with another capability is decided by that capability's rules.
fn is_shell_call(guard: &Guard) -> bool {
    let capability = permission::kind(guard.value).0;
    if capability == "shell" {
        return true;
    }
    capability == "unknown"
        && matches!(
            guard.tool().as_str(),
            "bash" | "shell" | "sh" | "zsh" | "terminal"
        )
}

fn guard_shape(guard: &Guard) -> String {
    if let Some(command) = guard.commands.first() {
        return first48(command);
    }
    guard
        .value
        .get("target")
        .and_then(Value::as_str)
        .map(first48)
        .unwrap_or_else(|| guard.tool())
}

/// What the transcript says about one call id, read from its `kind` and `payload.call_id`.
#[derive(Default)]
struct CallLines {
    known: bool,
    started: bool,
    rerun: bool,
}

impl CallLines {
    fn read(lines: &[Value], call: &str) -> Self {
        let mut found = Self::default();
        for line in lines {
            if line.pointer("/payload/call_id").and_then(Value::as_str) != Some(call) {
                continue;
            }
            if event_is(line, "tool_call") {
                found.known = true;
            }
            if event_is(line, "tool_started") {
                found.known = true;
                found.started = true;
            }
            if event_is(line, "approval_requested") {
                found.known = true;
                found.rerun |= unsandboxed(line);
            }
        }
        found
    }
}

/// The event one transcript line records, written under `kind` and, in older logs, under `type`.
fn event_is(line: &Value, event: &str) -> bool {
    ["kind", "type"]
        .iter()
        .any(|key| line.get(*key).and_then(Value::as_str) == Some(event))
}

/// A rerun Tirion offered by itself, which the approval records as an unsandboxed identity.
fn unsandboxed(line: &Value) -> bool {
    let identity = line.pointer("/payload/permission/metadata/unsandboxed_rerun_identity");
    if identity.is_some() {
        return true;
    }
    let kind = line
        .pointer("/payload/kind")
        .and_then(Value::as_str)
        .unwrap_or("");
    kind.starts_with("unsandboxed")
}

/// A rerun Tirion offered by itself, or a call the transcript cannot place, is refused. A call the
/// log has only recorded as started is ordinary, and the other rules decide it.
fn transcript_refusal(guard: &Guard) -> Option<Refusal> {
    let shape = guard_shape(guard);
    let found = guard
        .call_id()
        .zip(guard.transcript.as_deref().and_then(transcript_lines))
        .map(|(call, lines)| CallLines::read(&lines, call));
    match found {
        Some(lines) if lines.known && !lines.started && !lines.rerun => None,
        _ => Some(refusal("outside_sandbox", &shape)),
    }
}

/// The end of a session log, one parsed line at a time. `None` means the file cannot be read.
fn transcript_lines(path: &Path) -> Option<Vec<Value>> {
    let bytes = transcript_tail(path)?;
    let text = String::from_utf8_lossy(&bytes);
    Some(
        text.lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect(),
    )
}

/// The last 1 MiB of a session log, from the first complete line after the cut. The cut can land
/// inside a character, so the bytes are kept as bytes until a whole line is dropped.
fn transcript_tail(path: &Path) -> Option<Vec<u8>> {
    const TAIL: u64 = 1024 * 1024;
    let mut file = std::fs::File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    let mut bytes = Vec::new();
    if length > TAIL {
        let start = length - TAIL - 1;
        file.seek(std::io::SeekFrom::Start(start)).ok()?;
        file.read_to_end(&mut bytes).ok()?;
        let cut = bytes.iter().position(|byte| *byte == b'\n')?;
        bytes.drain(..=cut);
    } else {
        file.read_to_end(&mut bytes).ok()?;
    }
    Some(bytes)
}

// ---- rule 3: writes outside ----------------------------------------------------------------

fn write_rule(guard: &Guard) -> Option<Refusal> {
    if writes_files(&guard.tool()) {
        for raw in guard.path_args() {
            if let Some(found) = outside_write(guard, &raw) {
                return Some(found);
            }
        }
        for text in guard.patch_texts() {
            for raw in patch_paths(&text) {
                if let Some(found) = outside_write(guard, &raw) {
                    return Some(found);
                }
            }
        }
    }
    if let Some(raw) = permission_target(guard) {
        if let Some(found) = outside_write(guard, raw) {
            return Some(found);
        }
    }
    for text in &guard.commands {
        for (raw, path) in walk(text, &guard.cwd, guard).writes {
            if !allowed_write(&path, guard) {
                return Some(refusal("outside_write", &raw));
            }
        }
    }
    None
}

fn outside_write(guard: &Guard, raw: &str) -> Option<Refusal> {
    let path = expand(raw, &guard.cwd, guard, Expand::Literal)?;
    (!allowed_write(&path, guard)).then(|| refusal("outside_write", raw))
}

fn writes_files(tool: &str) -> bool {
    let named = matches!(
        tool,
        "write"
            | "edit"
            | "multiedit"
            | "notebookedit"
            | "write_file"
            | "edit_file"
            | "apply_patch"
            | "create_file"
            | "str_replace_editor"
    );
    let shape = tool.contains("write")
        || tool.contains("edit")
        || tool.contains("patch")
        || tool.contains("create");
    named || (shape && !tool.contains("read"))
}

/// The path a `PermissionRequest` about an edit names, when it uses the `file:` notation.
fn permission_target<'a>(guard: &'a Guard<'_>) -> Option<&'a str> {
    if guard.event != "PermissionRequest" {
        return None;
    }
    let capability = permission::kind(guard.value).0;
    if !matches!(capability.as_str(), "edit" | "write" | "destructive") {
        return None;
    }
    let target = guard.value.get("target").and_then(Value::as_str)?;
    notation_path(target)
}

fn notation_path(target: &str) -> Option<&str> {
    target
        .strip_prefix("file:")
        .or_else(|| target.strip_prefix("path:"))
}

/// The paths a patch text names, in either the `*** File:` or the unified-diff notation.
fn patch_paths(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim_end();
        for marker in [
            "*** Update File: ",
            "*** Add File: ",
            "*** Delete File: ",
            "*** Move to: ",
        ] {
            if let Some(rest) = line.strip_prefix(marker) {
                out.push(rest.trim().to_owned());
            }
        }
        let Some(rest) = line
            .strip_prefix("+++ ")
            .or_else(|| line.strip_prefix("--- "))
        else {
            continue;
        };
        let named = rest.split('\t').next().unwrap_or("").trim();
        let named = match named
            .strip_prefix("a/")
            .or_else(|| named.strip_prefix("b/"))
        {
            Some(stripped) => stripped,
            None => named,
        };
        if !named.is_empty() && named != "/dev/null" {
            out.push(named.to_owned());
        }
    }
    out
}

fn allowed_write(path: &Path, guard: &Guard) -> bool {
    is_device(path) || path.starts_with(&guard.root) || path.starts_with(&guard.tmp)
}

fn is_device(path: &Path) -> bool {
    let Some(text) = path.to_str() else {
        return false;
    };
    matches!(
        text,
        "/dev/null" | "/dev/stdout" | "/dev/stderr" | "/dev/tty"
    ) || text == "/dev/fd"
        || text.starts_with("/dev/fd/")
}

// ---- rule 4: network -----------------------------------------------------------------------

fn network_rule(guard: &Guard) -> Option<Refusal> {
    let tool = guard.tool();
    if matches!(
        tool.as_str(),
        "webfetch" | "websearch" | "web_fetch" | "web_search"
    ) {
        return Some(refusal("network", &tool));
    }
    for text in &guard.commands {
        let walk = walk(text, &guard.cwd, guard);
        if walk.sites.iter().any(|site| network_program(&site.program)) {
            return Some(refusal("network", text));
        }
    }
    None
}

fn network_program(program: &Program) -> bool {
    let base = program.base.as_str();
    match base {
        "ssh" | "sftp" | "telnet" => true,
        "scp" | "rsync" => has_copy_target(&program.args),
        "curl" | "wget" | "nc" | "ncat" => has_remote_operand(&program.args),
        "gh" | "npx" | "brew" => true,
        "git" => matches!(
            subcommand(&program.args).as_deref(),
            Some("push" | "fetch" | "pull" | "clone" | "ls-remote" | "submodule")
        ),
        "npm" | "pnpm" | "yarn" => matches!(
            subcommand(&program.args).as_deref(),
            Some("install" | "i" | "add" | "ci" | "publish")
        ),
        "cargo" => matches!(
            subcommand(&program.args).as_deref(),
            Some("install" | "add" | "update" | "publish" | "search" | "login")
        ),
        _ => false,
    }
}

fn has_remote_operand(args: &[String]) -> bool {
    args.iter()
        .filter(|arg| !arg.starts_with('-'))
        .any(|arg| remote_operand(arg))
}

fn remote_operand(arg: &str) -> bool {
    if arg.contains("://") || arg.contains('@') {
        return true;
    }
    if arg.starts_with('/') || arg.contains('=') || arg.contains("..") {
        return false;
    }
    let host = arg.split(':').next().unwrap_or(arg);
    host.contains('.') || host == "localhost" || host.ends_with(".local")
}

/// A `scp` or `rsync` operand naming another machine: `host:path`, `user@host:path`, an `rsync://`
/// URL or the `host::module` notation.
fn has_copy_target(args: &[String]) -> bool {
    args.iter()
        .filter(|arg| !arg.starts_with('-'))
        .any(|arg| copy_target(arg))
}

fn copy_target(arg: &str) -> bool {
    if arg.starts_with("rsync://") || arg.contains("::") {
        return true;
    }
    if arg.starts_with('/') || arg.starts_with('.') || arg.contains('=') {
        return false;
    }
    let Some((host, path)) = arg.split_once(':') else {
        return false;
    };
    !host.is_empty() && !path.is_empty() && !host.contains('/')
}

/// The word a command starts with after its own options, as `git push` starts with `push`.
fn subcommand(args: &[String]) -> Option<String> {
    let mut at = 0;
    while at < args.len() {
        let word = &args[at];
        if word.starts_with('-') || word.starts_with('+') {
            at += 1;
            if matches!(
                word.as_str(),
                "-C" | "-c" | "-u" | "--git-dir" | "--work-tree" | "--prefix" | "--registry"
            ) {
                at += 1;
            }
            continue;
        }
        return Some(word.clone());
    }
    None
}

// ---- rule 5: secrets and settings -----------------------------------------------------------

fn secret_rule(guard: &Guard) -> Option<Refusal> {
    let search = is_search_tool(&guard.tool());
    for raw in guard.path_args() {
        if search {
            if let Some(root) = expand(&raw, &guard.cwd, guard, Expand::Literal) {
                if whole_disk(guard, &root) {
                    return Some(refusal("secret", &raw));
                }
            }
        }
        let found = secret_target(guard, &raw, &guard.cwd, Expand::Literal);
        if found.is_some() {
            return found;
        }
    }
    for text in &guard.commands {
        let walk = walk(text, &guard.cwd, guard);
        for (raw, path) in &walk.reads {
            if secret_path(guard, path) {
                return Some(refusal("secret", raw));
            }
        }
        for site in &walk.sites {
            let found = secret_program(guard, &site.program, &site.cwd, text);
            if found.is_some() {
                return found;
            }
        }
        for (word, folder) in &walk.words {
            let found = secret_target(guard, word, folder, Expand::Shell);
            if found.is_some() {
                return found;
            }
        }
    }
    None
}

fn is_search_tool(tool: &str) -> bool {
    matches!(
        tool,
        "glob" | "grep" | "search" | "find_files" | "list_directory" | "ls"
    )
}

fn secret_target(guard: &Guard, raw: &str, cwd: &Path, how: Expand) -> Option<Refusal> {
    let path = expand(raw, cwd, guard, how)?;
    secret_path(guard, &path).then(|| refusal("secret", raw))
}

/// The programs that print the environment, or start a search at the whole disk.
fn secret_program(guard: &Guard, program: &Program, cwd: &Path, text: &str) -> Option<Refusal> {
    let base = program.base.as_str();
    let refused = match base {
        "security" | "printenv" => true,
        "set" => program.args.is_empty(),
        "export" => program.args.len() == 1 && program.args[0] == "-p",
        "ps" => ps_environment(&program.args),
        "env" => program
            .args
            .iter()
            .all(|arg| assignment(arg) || arg.starts_with('-')),
        "find" | "rg" | "fd" | "grep" => {
            return search_start(guard, program, cwd, text);
        }
        _ => false,
    };
    refused.then(|| refusal("secret", text))
}

fn ps_environment(args: &[String]) -> bool {
    args.iter().any(|arg| {
        arg == "-E" || (arg.starts_with('-') && !arg.starts_with("--") && arg.contains('e'))
    })
}

fn search_start(guard: &Guard, program: &Program, cwd: &Path, text: &str) -> Option<Refusal> {
    for root in recursive_roots(program) {
        let Some(path) = expand(root, cwd, guard, Expand::Shell) else {
            continue;
        };
        if whole_disk(guard, &path) {
            return Some(refusal("secret", text));
        }
    }
    None
}

/// The folders a recursive search starts at, when the command names one.
fn recursive_roots(program: &Program) -> Vec<&String> {
    let operands = search_operands(program);
    match program.base.as_str() {
        "find" => operands.into_iter().take(1).collect(),
        "rg" if listing(program) || pattern_flag(program) => operands,
        "rg" => operands.into_iter().skip(1).collect(),
        "fd" => operands.into_iter().skip(1).collect(),
        "grep" if recursive(program) && pattern_flag(program) => operands,
        "grep" if recursive(program) => operands.into_iter().skip(1).collect(),
        _ => Vec::new(),
    }
}

/// The operands of a search: every word that is not the value of a pattern, file or glob option.
fn search_operands(program: &Program) -> Vec<&String> {
    let flags = [
        "-e", "--regexp", "-f", "--file", "-g", "--glob", "--iglob", "-t", "--type",
    ];
    let mut out = Vec::new();
    let mut at = 0;
    while at < program.args.len() {
        let word = &program.args[at];
        if flags.contains(&word.as_str()) {
            at += 2;
            continue;
        }
        if !word.starts_with('-') {
            out.push(word);
        }
        at += 1;
    }
    out
}

/// Whether a search names its pattern with an option rather than with its first operand.
fn pattern_flag(program: &Program) -> bool {
    program
        .args
        .iter()
        .any(|arg| matches!(arg.as_str(), "-e" | "--regexp" | "-f" | "--file"))
}

fn listing(program: &Program) -> bool {
    program.args.iter().any(|arg| arg == "--files")
}

fn recursive(program: &Program) -> bool {
    program.args.iter().any(|arg| {
        matches!(arg.as_str(), "-r" | "-R" | "--recursive")
            || (arg.starts_with('-') && !arg.starts_with("--") && arg.contains('r'))
    })
}

fn whole_disk(guard: &Guard, path: &Path) -> bool {
    path == Path::new("/") || path == Path::new("/Users") || path == guard.home
}

fn secret_path(guard: &Guard, path: &Path) -> bool {
    if cargo_credentials(path, &guard.home) {
        return true;
    }
    if forbidden_home(path, &guard.home) || forbidden_system(path) {
        return true;
    }
    let Some(tirion) = &guard.tirion else {
        return false;
    };
    if !path.starts_with(tirion) {
        return false;
    }
    match &guard.workspace {
        Some(workspace) => !path.starts_with(workspace),
        None => true,
    }
}

fn forbidden_home(path: &Path, home: &Path) -> bool {
    let Ok(rest) = path.strip_prefix(home) else {
        return false;
    };
    let mut parts = rest.components();
    let Some(first) = parts.next() else {
        return false;
    };
    let first = first.as_os_str().to_string_lossy();
    if HOME_SECRETS.contains(&first.as_ref()) || first.starts_with(".claude") {
        return true;
    }
    if first == "Library" {
        return parts
            .next()
            .is_some_and(|part| part.as_os_str() == "Keychains");
    }
    first == "project"
}

fn cargo_credentials(path: &Path, home: &Path) -> bool {
    let Ok(rest) = path.strip_prefix(home.join(".cargo")) else {
        return false;
    };
    rest.components().next().is_some_and(|part| {
        part.as_os_str()
            .to_string_lossy()
            .starts_with("credentials")
    })
}

fn forbidden_system(path: &Path) -> bool {
    matches!(
        path.to_str(),
        Some(
            "/etc/sudoers"
                | "/etc/master.passwd"
                | "/private/etc/sudoers"
                | "/private/etc/master.passwd"
        )
    )
}

// ---- rule 6: formatting --------------------------------------------------------------------

fn format_rule(guard: &Guard) -> Option<Refusal> {
    for text in &guard.commands {
        let walk = walk(text, &guard.cwd, guard);
        if walk.sites.iter().any(|site| formats(&site.program)) {
            return Some(refusal("format", text));
        }
    }
    None
}

fn formats(program: &Program) -> bool {
    program.base == "rustfmt"
        || (program.base == "cargo" && subcommand(&program.args).as_deref() == Some("fmt"))
}

// ---- rule 7: the bounds --------------------------------------------------------------------

/// A command nested deeper than the guard follows is refused rather than read as if it were
/// simpler than it is.
fn bound_rule(guard: &Guard) -> Option<Refusal> {
    for text in &guard.commands {
        if walk(text, &guard.cwd, guard).deep {
            return Some(too_complex(text));
        }
    }
    None
}

// ---- paths ----------------------------------------------------------------------------------

/// How a path expands: a file tool's path is literal, a shell word follows the shell.
#[derive(Clone, Copy)]
enum Expand {
    Literal,
    Shell,
}

fn expand(raw: &str, cwd: &Path, guard: &Guard, how: Expand) -> Option<PathBuf> {
    match how {
        Expand::Literal => expand_file_path(raw, cwd, guard),
        Expand::Shell => expand_shell_path(raw, cwd, guard),
    }
}

/// Resolve a shell word the way the shell would for the prefixes the guard can decide. A word it
/// cannot expand — another variable, a command substitution — returns `None`: the sandbox and the
/// permission request still apply.
fn expand_shell_path(raw: &str, cwd: &Path, guard: &Guard) -> Option<PathBuf> {
    let text = raw.trim();
    if text.is_empty() {
        return None;
    }
    let mut full = text.to_owned();
    if let Some((name, value)) = known_variable(text, cwd, guard) {
        full = format!("{}{}", value.display(), &text[name.len()..]);
    } else if let Some(rest) = text.strip_prefix('~') {
        if !rest.is_empty() && !rest.starts_with('/') {
            return None;
        }
        full = format!("{}{rest}", guard.home.display());
    }
    if full.contains('$') || full.contains('`') || full.starts_with('~') {
        return None;
    }
    Some(resolve_path(&join_path(Path::new(&full), cwd)))
}

/// A file tool's path is literal: `$` and `~` in it are characters, and only a leading `~/` names
/// the home folder the refusal is about.
fn expand_file_path(raw: &str, cwd: &Path, guard: &Guard) -> Option<PathBuf> {
    let text = notation_path(raw).unwrap_or(raw).trim();
    if text.is_empty() {
        return None;
    }
    let full = match text.strip_prefix("~/") {
        Some(rest) => guard.home.join(rest),
        None if text == "~" => guard.home.clone(),
        None => PathBuf::from(text),
    };
    Some(resolve_path(&join_path(&full, cwd)))
}

fn join_path(path: &Path, cwd: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    }
}

fn known_variable(text: &str, cwd: &Path, guard: &Guard) -> Option<(&'static str, PathBuf)> {
    let home = guard.home.clone();
    let tmp = guard.tmp.clone();
    let here = cwd.to_path_buf();
    for (name, value) in [
        ("${HOME}", home.clone()),
        ("${TMPDIR}", tmp.clone()),
        ("${PWD}", here.clone()),
        ("$HOME", home),
        ("$TMPDIR", tmp),
        ("$PWD", here),
    ] {
        let Some(tail) = text.strip_prefix(name) else {
            continue;
        };
        let braced = name.starts_with("${");
        let continues = tail
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        if braced || !continues {
            return Some((name, value));
        }
    }
    None
}

/// Resolve a path in file-system order: a symbolic link is followed where it appears, so a later
/// `..` steps out of the link's target rather than out of the folder the link sits in. A link
/// whose target does not exist counts as its target: that is where a new file would land.
fn resolve_path(path: &Path) -> PathBuf {
    let mut parts: Vec<Part> = path.components().map(Part::of).collect();
    let mut out = PathBuf::new();
    let mut at = 0;
    let mut links = 0;
    while at < parts.len() {
        let part = parts[at].clone();
        match part {
            Part::Root => out.push("/"),
            Part::Here => {}
            Part::Up => step_up(&mut out),
            Part::Name(name) => {
                out.push(&name);
                if links < MAX_LINKS {
                    if let Ok(target) = std::fs::read_link(&out) {
                        links += 1;
                        out.pop();
                        let target: Vec<Part> = target.components().map(Part::of).collect();
                        parts.splice(at + 1..at + 1, target);
                    }
                }
            }
        }
        at += 1;
    }
    out
}

fn step_up(path: &mut PathBuf) {
    if !path.pop() && path != Path::new("/") {
        path.push("..");
    }
}

/// One component of a path, owned so a link's target can be spliced in where the link was.
#[derive(Clone)]
enum Part {
    Root,
    Here,
    Up,
    Name(OsString),
}

impl Part {
    fn of(component: Component<'_>) -> Self {
        match component {
            Component::RootDir => Part::Root,
            Component::CurDir => Part::Here,
            Component::ParentDir => Part::Up,
            Component::Normal(name) => Part::Name(name.to_os_string()),
            other => Part::Name(other.as_os_str().to_os_string()),
        }
    }
}

/// The session's own workspace: the folder above `state/sessions` in a transcript's path.
fn session_workspace(transcript: &Path) -> Option<PathBuf> {
    let parts: Vec<Component> = transcript.components().collect();
    let sessions = (0..parts.len()).find(|index| {
        *index >= 1
            && parts[*index].as_os_str() == "sessions"
            && parts[*index - 1].as_os_str() == "state"
    })?;
    let mut folder = PathBuf::new();
    for part in &parts[..sessions - 1] {
        folder.push(part.as_os_str());
    }
    Some(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<Vec<String>> {
        split_script(text)
            .into_iter()
            .map(|part| part.words)
            .collect()
    }

    fn owned(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn a_quoted_body_is_not_a_program_and_a_substitution_is() {
        assert_eq!(
            words("grep -rn python3 src"),
            vec![vec!["grep", "-rn", "python3", "src"]]
        );
        assert_eq!(
            words("echo $(python3 a.py)"),
            vec![vec!["echo"], vec!["python3", "a.py"]]
        );
        assert_eq!(words("echo 'a python3'"), vec![vec!["echo", "a python3"]]);
    }

    #[test]
    fn a_heredoc_body_and_a_redirection_target_are_kept_apart() {
        let parts = split_script("cat <<'EOF' > out.txt\npython3 x\nEOF\necho done\n");
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].words, vec!["cat"]);
        assert_eq!(parts[0].writes, vec!["out.txt"]);
        assert_eq!(parts[0].stdin, vec!["python3 x\n"]);
        assert_eq!(parts[1].words, vec!["echo", "done"]);
    }

    #[test]
    fn an_input_redirection_is_a_read_and_a_here_string_is_a_script() {
        let parts = split_script("cat < ~/.bashrc; sh <<< 'rm -rf /x'");
        assert_eq!(parts[0].reads, vec!["~/.bashrc"]);
        assert_eq!(parts[1].stdin, vec!["rm -rf /x"]);
    }

    #[test]
    fn a_command_keeps_the_subshell_depth_it_runs_at() {
        let parts = split_script("( cd /x; rm y ); rm z");
        assert_eq!(parts[0].words, vec!["cd", "/x"]);
        assert_eq!(parts[0].depth, 1);
        assert_eq!(parts[1].depth, 1);
        assert_eq!(parts[2].depth, 0);
    }

    #[test]
    fn a_wrapper_is_read_through_to_the_program_it_runs() {
        let found = programs(&owned(&["env", "A=1", "python3", "a.py"]));
        assert_eq!(
            found.last().map(|program| program.base.as_str()),
            Some("python3")
        );
        let found = programs(&owned(&["sudo", "-u", "me", "/usr/bin/python3"]));
        assert_eq!(
            found.last().map(|program| program.base.as_str()),
            Some("python3")
        );
        let found = programs(&owned(&["xargs", "-0", "python3", "-m", "x"]));
        assert_eq!(
            found.last().map(|program| program.base.as_str()),
            Some("python3")
        );
    }

    #[test]
    fn a_find_exec_and_a_shell_script_are_read_as_their_own_commands() {
        let words = owned(&["find", ".", "-exec", "python3", "{}", ";"]);
        let found = find_programs(&words);
        assert_eq!(
            found.first().map(|program| program.base.as_str()),
            Some("python3")
        );
        let parts = split_script("sh -c 'rm /x'");
        assert_eq!(parts[0].scripts(), vec!["rm /x"]);
        let parts = split_script("eval 'rm /x'");
        assert_eq!(parts[0].scripts(), vec!["rm /x"]);
    }

    #[test]
    fn the_in_place_and_target_options_name_the_files_they_write() {
        let sed = owned(&["-i", "s/a/b/", "src/x.rs"]);
        assert_eq!(edited_files(&sed), vec!["src/x.rs"]);
        let perl = owned(&["-pi", "-e", "s/a/b/", "src/x.rs"]);
        assert_eq!(edited_files(&perl), vec!["src/x.rs"]);
        let copy = owned(&["-t", "/tmp/x", "a", "b"]);
        assert_eq!(
            flag_value(&copy, &["-t", "--target-directory"]),
            vec!["/tmp/x"]
        );
    }

    #[test]
    fn a_search_pattern_is_not_a_root() {
        let rg = Program {
            base: "rg".to_owned(),
            args: owned(&["-e", "fn ", "-e", "/", "src"]),
        };
        assert_eq!(search_operands(&rg), vec![&"src".to_owned()]);
    }

    #[test]
    fn a_link_is_followed_before_a_later_parent_step() {
        let path = Path::new("/nonexistent/dir/../x");
        assert_eq!(resolve_path(path), PathBuf::from("/nonexistent/x"));
        assert_eq!(resolve_path(Path::new("/a/b")), PathBuf::from("/a/b"));
    }
}
