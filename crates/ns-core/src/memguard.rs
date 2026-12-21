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
    time::Duration,
};

/// Default limit for one test process tree, in mebibytes.
pub const DEFAULT_TEST_RSS_LIMIT_MB: u64 = 4096;
/// Exit code reported after the guard killed the process tree it started.
pub const KILLED_EXIT_CODE: i32 = 137;
const POLL: Duration = Duration::from_secs(1);
/// How often the guard looks at its child between two memory checks.
const TICK: Duration = Duration::from_millis(10);
const KILL_ROUNDS: usize = 2;
const KILL_PAUSE: Duration = Duration::from_millis(20);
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
    let mut child = command
        .spawn()
        .with_context(|| format!("starting {}", Path::new(&program[0]).display()))?;
    let limit_kb = limit_mb.saturating_mul(1024);
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(exit_code(status));
        }
        let signal = CAUGHT_SIGNAL.load(Ordering::SeqCst);
        if signal != 0 {
            kill_tree(child.id(), &mut child);
            terminate_by_signal(signal);
        }
        let total_kb = tree_memory_kb(child.id())?;
        if total_kb > limit_kb {
            kill_tree(child.id(), &mut child);
            eprintln!(
                "ns memguard: killed {} at {} MB, limit {} MB",
                Path::new(&program[0]).display(),
                total_kb.div_ceil(1024),
                limit_mb
            );
            return Ok(KILLED_EXIT_CODE);
        }
        wait_for_exit(&mut child)?;
    }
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

/// Sum the resident set, in kilobytes, of `root` and every live descendant.
fn tree_memory_kb(root: u32) -> Result<u64> {
    let table = process_table()?;
    Ok(table
        .iter()
        .filter(|entry| members(&table, root).contains(&entry.pid))
        .map(|entry| entry.rss_kb)
        .sum())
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

fn kill_tree(root: u32, child: &mut Child) {
    let mut pids = process_table()
        .map(|table| members(&table, root))
        .unwrap_or_else(|_| vec![root]);
    pids.reverse();
    for _ in 0..KILL_ROUNDS {
        for pid in &pids {
            unsafe {
                libc::kill(*pid as libc::pid_t, libc::SIGKILL);
            }
        }
        thread::sleep(KILL_PAUSE);
    }
    let _ = child.kill();
    let _ = child.wait();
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
