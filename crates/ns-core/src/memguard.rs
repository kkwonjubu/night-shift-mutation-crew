//! A resident-memory guard for test processes started by cargo-mutants.
//!
//! A few mutants turn a test into an endless writer: the test keeps output in memory until
//! its timeout, and one such process reached about 21 GB. Running the test through this
//! guard caps a process tree at a chosen resident set, so the mutant fails instead of the
//! host running out of memory.

use anyhow::{bail, Context, Result};
use std::{
    ffi::{OsStr, OsString},
    path::Path,
    process::{Child, Command, ExitStatus, Stdio},
    sync::atomic::{AtomicI32, Ordering},
    thread,
    time::{Duration, Instant},
};

/// Default limit for one test process tree, in mebibytes.
pub const DEFAULT_TEST_RSS_LIMIT_MB: u64 = 4096;
/// Exit code reported after the guard killed the process tree it started.
pub const KILLED_EXIT_CODE: i32 = 137;
const POLL: Duration = Duration::from_secs(1);
/// How often the guard looks at its child between two memory checks.
const TICK: Duration = Duration::from_millis(10);
/// Consecutive failed memory readings before the guard gives up on the process table.
///
/// The guard reads memory once per `POLL`, so this is about four seconds without a reading. A
/// test that allocates a gigabyte a second can take roughly 4 GB in that time, which the default
/// limit refuses anyway: one failed reading (a `ps` a sandbox refused, a busy host) must not end
/// a healthy night, and a run of them must not leave the program free to grow. The guard also
/// tries this many readings in a row before it starts the program at all.
const MAX_READ_FAILURES: usize = 4;
/// The pause between two attempts at the reading that decides whether the guard can watch.
const READ_PAUSE: Duration = Duration::from_millis(50);
/// How long the guard keeps looking for the processes it has stopped.
const STOP_LIMIT: Duration = Duration::from_millis(500);
/// The pause between two looks at the processes the guard has stopped.
const STOP_PAUSE: Duration = Duration::from_millis(20);
const SIGNALS: [libc::c_int; 3] = [libc::SIGTERM, libc::SIGINT, libc::SIGHUP];

static CAUGHT_SIGNAL: AtomicI32 = AtomicI32::new(0);

pub fn check_limit(limit_mb: u64) -> Result<()> {
    if limit_mb == 0 {
        bail!("test RSS limit must be at least 1 MB");
    }
    Ok(())
}

pub fn check_program(program: &[OsString]) -> Result<()> {
    if program.is_empty() {
        bail!("memguard needs a program to run after --");
    }
    Ok(())
}

/// The cargo variable that names a runner for one target triple.
pub fn runner_variable(triple: &str) -> String {
    format!(
        "CARGO_TARGET_{}_RUNNER",
        triple.to_uppercase().replace('-', "_")
    )
}

/// True for the per-triple cargo runner variables, such as
/// `CARGO_TARGET_AARCH64_APPLE_DARWIN_RUNNER`.
fn is_runner_variable(name: &OsStr) -> bool {
    name.to_str()
        .map(|name| name.starts_with("CARGO_TARGET_") && name.ends_with("_RUNNER"))
        .unwrap_or(false)
}

/// The runner value cargo splits on whitespace: `<ns> memguard --limit-mb N --`.
pub fn runner_value(ns: &Path, limit_mb: u64) -> OsString {
    let mut value = ns.as_os_str().to_owned();
    value.push(format!(" memguard --limit-mb {limit_mb} --"));
    value
}

/// Make `command` run every test binary through this `ns` executable under a memory limit.
pub fn apply(command: &mut Command, limit_mb: u64) -> Result<()> {
    check_limit(limit_mb)?;
    let exe = std::env::current_exe().context("resolving the ns executable")?;
    command.env(
        runner_variable(&host_triple()),
        runner_value(&exe, limit_mb),
    );
    Ok(())
}

/// The host triple cargo builds and tests for; `rustc -vV` is authoritative, the compiled-in
/// target is the fallback when `rustc` is not on PATH.
pub fn host_triple() -> String {
    rustc_host().unwrap_or_else(compiled_triple)
}

fn rustc_host() -> Option<String> {
    let output = Command::new("rustc")
        .arg("-vV")
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines()
        .find_map(|line| line.strip_prefix("host: ").map(str::trim))
        .filter(|host| !host.is_empty())
        .map(str::to_owned)
}

fn compiled_triple() -> String {
    let arch = std::env::consts::ARCH;
    match std::env::consts::OS {
        "macos" => format!("{arch}-apple-darwin"),
        "linux" => format!("{arch}-unknown-linux-gnu"),
        other => format!("{arch}-unknown-{other}"),
    }
}

/// Run `program` under the limit and return the exit code the caller should use.
pub fn guard(limit_mb: u64, program: &[OsString]) -> Result<i32> {
    check_limit(limit_mb)?;
    check_program(program)?;
    let sweep = crate::sweep::Sweep::discover()?;
    if let Some(sweep) = &sweep {
        if let Err(error) = sweep.before() {
            // A copy that cannot be cleaned must not look like a passing test.
            eprintln!("ns memguard: sweep failed: {error:#}");
            return Ok(1);
        }
    }
    let code = watch(limit_mb, program)?;
    if let Some(sweep) = &sweep {
        if let Err(error) = sweep.after() {
            // The next sweep before a run in this copy removes what is left.
            eprintln!("ns memguard: sweep failed: {error:#}");
        }
    }
    Ok(code)
}

/// Start `program` under the limit and return the exit code it ended with.
fn watch(limit_mb: u64, program: &[OsString]) -> Result<i32> {
    install_signal_handlers()?;
    let first = match first_table() {
        Ok(table) => table,
        Err(error) => {
            // A guard that cannot read memory must not start a program it cannot limit.
            eprintln!(
                "ns memguard: did not start {}: could not read memory {} times in a row: {error:#}",
                program_name(program),
                MAX_READ_FAILURES
            );
            return Ok(KILLED_EXIT_CODE);
        }
    };
    let mut guard = Guard::start(limit_mb, program, first)?;
    loop {
        match guard.step() {
            Ok(Turn::Ended(code)) => return Ok(code),
            Ok(Turn::Stopping(stop)) => return Ok(guard.stop(&stop)),
            Ok(Turn::Watching) => {}
            // A guard that cannot watch must not leave the program running either.
            Err(error) => return Ok(guard.stop(&Stop::Failed(error))),
        }
    }
}

/// The process table before the program starts, read up to `MAX_READ_FAILURES` times with a short
/// pause between the attempts.
fn first_table() -> Result<Vec<Process>> {
    let mut attempts = 0;
    loop {
        attempts += 1;
        match process_table() {
            Ok(table) => return Ok(table),
            Err(error) if attempts >= MAX_READ_FAILURES => return Err(error),
            Err(_) => thread::sleep(READ_PAUSE),
        }
    }
}

/// The name the guard reports for the program it runs.
fn program_name(program: &[OsString]) -> String {
    Path::new(&program[0]).display().to_string()
}

/// What one turn of the guard's watch loop found.
enum Turn {
    /// The program ended with this exit code.
    Ended(i32),
    /// The guard must stop the program.
    Stopping(Stop),
    /// Nothing to stop yet; the guard looks again after `POLL`.
    Watching,
}

/// Why the guard stops the program it started.
enum Stop {
    /// The process tree reached this resident set, in kilobytes.
    Exceeded(u64),
    /// The memory reading failed this many times in a row; the error is the last one.
    Unreadable(anyhow::Error),
    /// The guard cannot keep watching, for example after a failed `try_wait`.
    Failed(anyhow::Error),
}

/// The guard's state while it watches the program it started.
struct Guard {
    child: Child,
    name: String,
    limit_kb: u64,
    limit_mb: u64,
    failures: usize,
    last_good: Vec<Process>,
}

impl Guard {
    fn start(limit_mb: u64, program: &[OsString], table: Vec<Process>) -> Result<Self> {
        Ok(Self {
            child: spawn(program)?,
            name: program_name(program),
            limit_kb: limit_mb.saturating_mul(1024),
            limit_mb,
            failures: 0,
            // The reading that let the program start stands in until a fresh one works.
            last_good: table,
        })
    }

    /// One turn: the program's exit, a caught signal, or the tree's memory after a `POLL` wait.
    fn step(&mut self) -> Result<Turn> {
        if let Some(status) = self.child.try_wait()? {
            return Ok(Turn::Ended(exit_code(status)));
        }
        self.check_signal();
        let turn = self.measure();
        if matches!(turn, Turn::Watching) {
            wait_for_exit(&mut self.child)?;
        }
        Ok(turn)
    }

    /// Stop what the guard watches and die from the signal it caught.
    fn check_signal(&mut self) {
        let signal = CAUGHT_SIGNAL.load(Ordering::SeqCst);
        if signal != 0 {
            self.stop_all();
            terminate_by_signal(signal);
        }
    }

    /// Read the tree's memory and keep the table, so a later stop still knows the descendants; a
    /// good reading resets the count of failed ones.
    fn measure(&mut self) -> Turn {
        match tree_reading(self.child.id()) {
            Ok((table, total_kb)) => {
                self.last_good = table;
                self.failures = 0;
                self.over_limit(total_kb)
            }
            Err(error) => self.unreadable(error),
        }
    }

    fn over_limit(&self, total_kb: u64) -> Turn {
        if total_kb > self.limit_kb {
            Turn::Stopping(Stop::Exceeded(total_kb))
        } else {
            Turn::Watching
        }
    }

    /// Count a failed reading; one of them does not stop the program, a run of them does.
    fn unreadable(&mut self, error: anyhow::Error) -> Turn {
        self.failures += 1;
        if self.failures >= MAX_READ_FAILURES {
            Turn::Stopping(Stop::Unreadable(error))
        } else {
            Turn::Watching
        }
    }

    /// Stop the program and everything the guard knows of it, say what it did, and return the
    /// exit code that must never look like a pass.
    fn stop(&mut self, reason: &Stop) -> i32 {
        let survivors = self.stop_all();
        self.report(reason);
        if !survivors.is_empty() {
            eprintln!(
                "ns memguard: {}: still alive after the stop: {survivors:?}",
                self.name
            );
        }
        KILLED_EXIT_CODE
    }

    /// Kill the program and every descendant the guard knows of, and look again until they have
    /// ended or `STOP_LIMIT` passes; return the pids still alive.
    fn stop_all(&mut self) -> Vec<u32> {
        let mut alive = self.tree_pids();
        let started = Instant::now();
        while started.elapsed() < STOP_LIMIT && alive.iter().any(|pid| running(*pid)) {
            kill_all(&alive);
            thread::sleep(STOP_PAUSE);
            // Reaping the program here keeps it from hiding as a zombie of this guard.
            let _ = self.child.try_wait();
            alive.retain(|pid| running(*pid));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        alive.retain(|pid| running(*pid));
        alive
    }

    /// The program and its descendants: from a fresh reading when one works, and from the last
    /// good one, with a warning about what it cannot know, when it does not.
    fn tree_pids(&self) -> Vec<u32> {
        let root = self.child.id();
        match process_table() {
            Ok(fresh) => members(&fresh, root),
            Err(error) => {
                eprintln!(
                    "ns memguard: {}: could not read a fresh process table ({error:#}), \
                     so a process started since the last good reading may still run",
                    self.name
                );
                members(&self.last_good, root)
            }
        }
    }

    /// Say on stderr what the guard did and why.
    fn report(&self, reason: &Stop) {
        match reason {
            Stop::Exceeded(total_kb) => eprintln!(
                "ns memguard: killed {} at {} MB, limit {} MB",
                self.name,
                total_kb.div_ceil(1024),
                self.limit_mb
            ),
            Stop::Unreadable(error) => eprintln!(
                "ns memguard: stopped {}: could not read memory {} times in a row: {error:#}",
                self.name, self.failures
            ),
            Stop::Failed(error) => eprintln!("ns memguard: stopped {}: {error:#}", self.name),
        }
    }
}

/// Start `program` with this guard's environment.
fn spawn(program: &[OsString]) -> Result<Child> {
    let mut command = Command::new(&program[0]);
    command
        .args(&program[1..])
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    // A test that starts the crate's own binary through assert_cmd honours
    // CARGO_TARGET_<TRIPLE>_RUNNER, so leaving it set would wrap every such call in a second
    // guard; this guard already counts the whole tree. The sweep directory is this guard's
    // own state, which the program it starts must not see.
    for (name, _) in std::env::vars_os() {
        if is_runner_variable(&name) || crate::sweep::is_variable(&name) {
            command.env_remove(&name);
        }
    }
    command
        .spawn()
        .with_context(|| format!("starting {}", Path::new(&program[0]).display()))
}

/// Wait up to `POLL` for the child to exit, looking at it and at `CAUGHT_SIGNAL` every `TICK`
/// so a short-lived child is noticed in milliseconds rather than a whole second later.
fn wait_for_exit(child: &mut Child) -> Result<()> {
    let mut waited = Duration::ZERO;
    while waited < POLL {
        if child.try_wait()?.is_some() || CAUGHT_SIGNAL.load(Ordering::SeqCst) != 0 {
            return Ok(());
        }
        thread::sleep(TICK);
        waited += TICK;
    }
    Ok(())
}

fn exit_code(status: ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    use std::os::unix::process::ExitStatusExt;
    match status.signal() {
        Some(signal) => 128 + signal,
        None => 1,
    }
}

extern "C" fn remember_signal(signal: libc::c_int) {
    CAUGHT_SIGNAL.store(signal, Ordering::SeqCst);
}

fn install_signal_handlers() -> Result<()> {
    let handler = remember_signal as extern "C" fn(libc::c_int);
    for signal in SIGNALS {
        if unsafe { libc::signal(signal, handler as libc::sighandler_t) } == libc::SIG_ERR {
            bail!("installing a handler for signal {signal}");
        }
    }
    Ok(())
}

/// Die from the signal the guard received, after its process tree is gone.
fn terminate_by_signal(signal: libc::c_int) -> ! {
    unsafe {
        libc::signal(signal, libc::SIG_DFL);
        libc::raise(signal);
    }
    std::process::exit(128 + signal);
}

/// The process table, and the resident set in kilobytes of `root` and every live descendant.
fn tree_reading(root: u32) -> Result<(Vec<Process>, u64)> {
    let table = process_table()?;
    let total_kb = total_kb(&table, root);
    Ok((table, total_kb))
}

/// The resident set, in kilobytes, of `root` and its descendants in `table`.
fn total_kb(table: &[Process], root: u32) -> u64 {
    let members = members(table, root);
    table
        .iter()
        .filter(|entry| members.contains(&entry.pid))
        .map(|entry| entry.rss_kb)
        .sum()
}

struct Process {
    pid: u32,
    ppid: u32,
    rss_kb: u64,
}

fn process_table() -> Result<Vec<Process>> {
    let output = Command::new("ps")
        .args(["-A", "-o", "pid=,ppid=,rss="])
        .output()
        .context("running ps")?;
    if !output.status.success() {
        bail!(
            "ps failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            Some(Process {
                pid: fields.next()?.parse().ok()?,
                ppid: fields.next()?.parse().ok()?,
                rss_kb: fields.next()?.parse().ok()?,
            })
        })
        .collect())
}

/// `root` followed by its descendants, in breadth-first order.
fn members(table: &[Process], root: u32) -> Vec<u32> {
    let mut found = vec![root];
    let mut index = 0;
    while index < found.len() {
        let parent = found[index];
        index += 1;
        for entry in table {
            if entry.ppid == parent && !found.contains(&entry.pid) {
                found.push(entry.pid);
            }
        }
    }
    found
}

/// True while `pid` names a process, including one this guard may not signal.
fn running(pid: u32) -> bool {
    if unsafe { libc::kill(pid as libc::pid_t, 0) } == 0 {
        return true;
    }
    std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Kill the pids the guard knows of. The program shares the guard's process group, so the guard
/// never signals a group: that would reach the guard itself.
fn kill_all(pids: &[u32]) {
    for pid in pids {
        unsafe {
            libc::kill(*pid as libc::pid_t, libc::SIGKILL);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runner_variable_uses_the_host_triple() {
        assert_eq!(
            runner_variable("aarch64-apple-darwin"),
            "CARGO_TARGET_AARCH64_APPLE_DARWIN_RUNNER"
        );
        assert_eq!(
            runner_variable("x86_64-unknown-linux-gnu"),
            "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER"
        );
        let host = runner_variable(&host_triple());
        assert!(host.starts_with("CARGO_TARGET_") && host.ends_with("_RUNNER"));
        assert!(host
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'));
    }

    #[test]
    fn runner_value_names_memguard_with_the_limit() {
        assert_eq!(
            runner_value(Path::new("/opt/ns"), 64),
            OsString::from("/opt/ns memguard --limit-mb 64 --")
        );
    }

    #[test]
    fn guard_rejects_a_missing_limit_or_program() {
        assert!(check_limit(0).is_err());
        assert!(check_limit(1).is_ok());
        assert!(check_program(&[]).is_err());
        assert!(check_program(&[OsString::from("true")]).is_ok());
        let mut command = Command::new("cargo");
        assert!(apply(&mut command, 0).is_err());
        apply(&mut command, 64).unwrap();
        let (variable, value) = command
            .get_envs()
            .find(|(name, _)| name.to_string_lossy().ends_with("_RUNNER"))
            .unwrap();
        let expected = runner_variable(&host_triple());
        assert_eq!(variable.to_string_lossy(), expected.as_str());
        assert!(value
            .unwrap()
            .to_string_lossy()
            .contains("memguard --limit-mb 64 --"));
    }
}
