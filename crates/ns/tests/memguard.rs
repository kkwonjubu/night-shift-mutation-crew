#![cfg(unix)]
use ns_core::memguard::KILLED_EXIT_CODE;
use std::{
    env, fs,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};

fn ns() -> Command {
    Command::new(env!("CARGO_BIN_EXE_ns"))
}

#[test]
fn passes_through_output_and_exit_code() {
    let output = ns()
        .args([
            "memguard",
            "--limit-mb",
            "64",
            "--",
            "/bin/sh",
            "-c",
            "echo out; echo err >&2; exit 7",
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(7));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "out\n");
    assert_eq!(String::from_utf8_lossy(&output.stderr), "err\n");
}

/// The helper the guard test below runs: allocate until the guard kills this process.
#[test]
#[ignore = "allocates memory until the guard kills it"]
fn allocate_until_killed() {
    let mut held = Vec::new();
    loop {
        let mut block = vec![0u8; 4 << 20];
        for page in (0..block.len()).step_by(4096) {
            block[page] = 1;
        }
        held.push(block);
        thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn kills_a_process_tree_that_exceeds_the_limit() {
    let helper = env::current_exe().unwrap();
    let started = Instant::now();
    let output = ns()
        .args(["memguard", "--limit-mb", "64", "--"])
        .arg(&helper)
        .args(["allocate_until_killed", "--exact", "--ignored"])
        .output()
        .unwrap();
    assert!(
        !output.status.success(),
        "a killed test must not look like a pass"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("ns memguard: killed"), "{stderr}");
    assert!(stderr.contains("limit 64 MB"), "{stderr}");
    assert!(
        started.elapsed() < Duration::from_secs(120),
        "the guard took too long"
    );
}

#[test]
fn rejects_a_missing_limit_and_missing_program() {
    let no_program = ns()
        .args(["memguard", "--limit-mb", "64"])
        .output()
        .unwrap();
    assert!(!no_program.status.success());
    assert!(String::from_utf8_lossy(&no_program.stderr).contains("PROGRAM"));

    let zero = ns()
        .args(["memguard", "--limit-mb", "0", "--", "true"])
        .output()
        .unwrap();
    assert!(!zero.status.success());
    assert!(
        String::from_utf8_lossy(&zero.stderr).contains("at least 1 MB"),
        "{}",
        String::from_utf8_lossy(&zero.stderr)
    );
}

#[test]
fn removes_the_cargo_runner_from_the_child_environment() {
    let output = ns()
        .env("CARGO_TARGET_AARCH64_APPLE_DARWIN_RUNNER", "x")
        .env("CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER", "y")
        .env("NS_T53_KEEP", "1")
        .args(["memguard", "--limit-mb", "64", "--", "/usr/bin/env"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        !stdout
            .lines()
            .any(|line| line.starts_with("CARGO_TARGET_") && line.contains("_RUNNER=")),
        "{stdout}"
    );
    assert!(
        stdout.lines().any(|line| line == "NS_T53_KEEP=1"),
        "{stdout}"
    );
}

#[test]
fn returns_as_soon_as_the_child_exits() {
    let started = Instant::now();
    for _ in 0..10 {
        let status = ns()
            .args(["memguard", "--limit-mb", "64", "--", "true"])
            .status()
            .unwrap();
        assert!(
            status.success(),
            "the guard must report the child's exit code"
        );
    }
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "ten short runs took {:?}",
        started.elapsed()
    );
}

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// A temporary directory to run the guard in, plus the sweep directory `ns measure` passes.
struct Fixture {
    root: PathBuf,
    state: PathBuf,
}

impl Fixture {
    /// A copy named the way cargo-mutants names its own, so the guard sweeps it.
    fn copy(tag: &str) -> Self {
        Self::create(tag, true)
    }

    /// A directory that no cargo-mutants copy contains.
    fn plain(tag: &str) -> Self {
        Self::create(tag, false)
    }

    /// A fixture whose directory is named like a cargo-mutants copy when `copy` is set.
    fn create(tag: &str, copy: bool) -> Self {
        let base = format!(
            "ns-memguard-{}-{tag}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        );
        let name = if copy {
            format!("cargo-mutants-{base}.tmp")
        } else {
            base.clone()
        };
        let fixture = Self {
            root: env::temp_dir().join(name),
            state: env::temp_dir().join(format!("{base}-state")),
        };
        fs::create_dir_all(&fixture.root).unwrap();
        fs::create_dir_all(&fixture.state).unwrap();
        fixture
    }

    /// The guard run in the directory, with `NS_SWEEP_DIR` unset.
    fn command(&self, script: &str) -> Command {
        let mut command = ns();
        command
            .current_dir(&self.root)
            .env_remove("NS_SWEEP_DIR")
            .args([
                "memguard",
                "--limit-mb",
                "64",
                "--",
                "/bin/sh",
                "-c",
                script,
            ]);
        command
    }

    /// The guard run in the directory, with `NS_SWEEP_DIR` set as `ns measure` sets it.
    fn run(&self, script: &str) -> Output {
        self.command(script)
            .env("NS_SWEEP_DIR", &self.state)
            .output()
            .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
        let _ = fs::remove_dir_all(&self.state);
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn removes_the_files_the_program_leaves_behind() {
    let copy = Fixture::copy("leaves");
    fs::write(copy.root.join("keep.txt"), "keep\n").unwrap();
    let output = copy.run("mkdir -p sub && echo x > left.txt && echo y > sub/left2.txt && exit 3");
    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
    assert!(!copy.root.join("left.txt").exists());
    assert!(!copy.root.join("sub/left2.txt").exists());
    assert_eq!(
        fs::read_to_string(copy.root.join("keep.txt")).unwrap(),
        "keep\n"
    );
}

#[test]
fn removes_a_file_left_by_a_killed_run_before_the_next_run_starts() {
    let copy = Fixture::copy("between");
    let first = copy.run("true");
    assert!(first.status.success(), "{}", stderr(&first));
    fs::write(copy.root.join("late.txt"), "late").unwrap();
    let second = copy.run("if [ -e late.txt ]; then exit 42; fi");
    assert_eq!(second.status.code(), Some(0), "{}", stderr(&second));
    assert!(!copy.root.join("late.txt").exists());
}

#[test]
fn leaves_the_copies_target_directory_alone() {
    let copy = Fixture::copy("target");
    fs::create_dir_all(copy.root.join("target")).unwrap();
    fs::write(copy.root.join("target/keep.rlib"), "built").unwrap();
    let output = copy.run("echo new > target/gen.o");
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(copy.root.join("target/keep.rlib").exists());
    assert!(copy.root.join("target/gen.o").exists());
}

#[test]
fn removes_a_symbolic_link_without_following_it() {
    let copy = Fixture::copy("link");
    let outside = copy.state.join("outside.txt");
    fs::write(&outside, "outside").unwrap();
    let output = copy
        .command("ln -s \"$NS_LINK_TARGET\" out.png")
        .env("NS_SWEEP_DIR", &copy.state)
        .env("NS_LINK_TARGET", &outside)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(fs::symlink_metadata(copy.root.join("out.png")).is_err());
    assert_eq!(fs::read_to_string(&outside).unwrap(), "outside");
}

#[test]
fn deletes_nothing_outside_a_copy() {
    let plain = Fixture::plain("plain");
    let output = plain.run("echo x > left.txt");
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(plain.root.join("left.txt").exists());
    assert_eq!(fs::read_dir(&plain.state).unwrap().count(), 0);
}

#[test]
fn deletes_nothing_without_the_sweep_directory() {
    let copy = Fixture::copy("noenv");
    let output = copy.command("echo x > left.txt").output().unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(copy.root.join("left.txt").exists());
}

#[test]
fn keeps_the_sweep_directory_out_of_the_program() {
    let copy = Fixture::copy("env");
    let output = copy.run("echo \"${NS_SWEEP_DIR-unset}\"");
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "unset\n");
}

fn write_executable(path: &Path, script: &str) {
    use std::os::unix::fs::PermissionsExt;
    fs::write(path, script).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn read_pid(path: &Path) -> u32 {
    let text = fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()));
    text.trim()
        .parse()
        .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()))
}

/// True while `pid` names a process, including one this test may not signal.
fn running(pid: u32) -> bool {
    Command::new("/bin/sh")
        .args(["-c", &format!("kill -0 {pid}")])
        .stderr(std::process::Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

/// True once `pid` has ended, waiting up to `limit` for it.
fn wait_until_gone(pid: u32, limit: Duration) -> bool {
    let started = Instant::now();
    while started.elapsed() < limit {
        if running(pid) {
            thread::sleep(Duration::from_millis(20));
        } else {
            return true;
        }
    }
    !running(pid)
}

/// The fake `ps`: it counts the call in `calls` and then runs `body`, where `$n` is the number
/// of the call and whatever `body` writes is the table the guard reads.
fn ps_script(calls: &Path, body: &str) -> String {
    let calls = calls.display();
    let exists = format!("if [ -f '{calls}' ]; then n=$(cat '{calls}'); fi\n");
    let counted = format!("echo \"$n\" > '{calls}'\n{body}\n");
    let mut script = String::from("#!/bin/sh\nn=0\n");
    script.push_str(&exists);
    script.push_str("n=$((n + 1))\n");
    script.push_str(&counted);
    script
}

/// The `ps` the guard finds first in `PATH`, and the file it counts its calls in.
struct FakePs {
    work: Fixture,
    calls: PathBuf,
}

impl FakePs {
    fn new(tag: &str, body: &str) -> Self {
        let work = Fixture::plain(tag);
        let bin = work.root.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let calls = work.root.join("calls");
        write_executable(&bin.join("ps"), &ps_script(&calls, body));
        Self { work, calls }
    }

    /// The guard run with this `ps` ahead of the real programs in `PATH`.
    fn command(&self, script: &str) -> Command {
        let mut command = self.work.command(script);
        let bin = self.work.root.join("bin");
        command.env("PATH", format!("{}:/usr/bin:/bin", bin.display()));
        command
    }

    /// How many times the fake `ps` has run.
    fn calls(&self) -> u32 {
        fs::read_to_string(&self.calls)
            .unwrap_or_default()
            .trim()
            .parse()
            .unwrap_or(0)
    }
}

/// A program that names itself and the child it starts, in the table form the guard reads. The
/// script ends with the table, so a caller appends the command the shell runs last.
const REPORT_A_CHILD: &str = "\
echo $$ > program.pid
/bin/sleep 60 &
echo $! > child.pid
printf '%s 1 512\\n%s %s 512\\n' \"$$\" \"$!\" \"$$\" > table.txt
";

/// The pid `path` names, once the program has written it.
fn wait_for_pid(path: &Path, limit: Duration) -> u32 {
    let started = Instant::now();
    while started.elapsed() < limit {
        if path.exists() {
            return read_pid(path);
        }
        thread::sleep(Duration::from_millis(20));
    }
    panic!("{} was never written", path.display());
}

/// Send `signal` to the process group `group`.
fn signal_group(group: u32, signal: &str) {
    let status = Command::new("/bin/kill")
        .args(["-s", signal, "--", &format!("-{group}")])
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success(), "signalling process group {group}");
}

/// A `ps` that always fails, as a sandbox that refuses it does: the guard starts nothing, because
/// nothing could limit what it started.
#[test]
fn does_not_start_the_program_when_ps_keeps_failing() {
    let ps = FakePs::new("always", "exit 1");
    let started = Instant::now();
    let output = ps.command("echo started > started.txt").output().unwrap();
    assert_eq!(
        output.status.code(),
        Some(KILLED_EXIT_CODE),
        "{}",
        stderr(&output)
    );
    assert!(
        !ps.work.root.join("started.txt").exists(),
        "the guard started the program without a reading"
    );
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "the guard took {:?}",
        started.elapsed()
    );
    let err = stderr(&output);
    assert!(
        err.contains("ns memguard: did not start /bin/sh: could not read memory"),
        "{err}"
    );
    assert!(err.contains("times in a row: ps failed"), "{err}");
}

/// A `ps` that reads a table naming the real pids and then keeps failing: the guard stops the
/// program and the child the last good table knows of.
#[test]
fn stops_the_program_and_its_child_when_ps_keeps_failing() {
    let ps = FakePs::new(
        "later",
        // The first call runs before the program starts; the second waits for the program's
        // table, so the last good reading always names the child it started.
        "if [ \"$n\" -le 1 ]; then printf '1 0 512\\n'; exit 0; fi\n\
         i=0\n\
         while [ ! -f table.txt ] && [ \"$i\" -lt 50 ]; do /bin/sleep 0.01; i=$((i + 1)); done\n\
         if [ -f table.txt ] && [ \"$n\" -le 2 ]; then cat table.txt; exit 0; fi\n\
         exit 1",
    );
    let started = Instant::now();
    // `exec` makes the shell replace itself with `sleep`, so the pid in `program.pid` and in the
    // table is the sleep the guard must stop: otherwise the shell starts the sleep as a process no
    // reading names, and it keeps the output pipe open until it ends on its own.
    let output = ps
        .command(&format!("{REPORT_A_CHILD}exec /bin/sleep 60"))
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(KILLED_EXIT_CODE),
        "{}",
        stderr(&output)
    );
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "the guard took {:?}",
        started.elapsed()
    );
    let program = read_pid(&ps.work.root.join("program.pid"));
    let child = read_pid(&ps.work.root.join("child.pid"));
    assert!(
        wait_until_gone(program, Duration::from_secs(2)),
        "the program is still running"
    );
    assert!(
        wait_until_gone(child, Duration::from_secs(2)),
        "the program's child is still running"
    );
    let err = stderr(&output);
    assert!(
        err.contains("ns memguard: stopped /bin/sh: could not read memory"),
        "{err}"
    );
    assert!(err.contains("times in a row: ps failed"), "{err}");
    assert!(
        err.contains("a process started since the last good reading may still run"),
        "{err}"
    );
}

/// The program lives in the guard's process group: a supervisor signals that group, and the
/// program must go with it.
#[test]
fn keeps_the_program_in_the_guards_process_group() {
    let ps = FakePs::new("group", "printf '1 0 512\\n'");
    let mut command = ps.command("echo $$ > program.pid; exec /bin/sleep 60");
    // A group of its own keeps this signal away from the test that sends it.
    let mut guard = command
        .process_group(0)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let program = wait_for_pid(&ps.work.root.join("program.pid"), Duration::from_secs(5));
    signal_group(guard.id(), "USR1");
    let gone = wait_until_gone(program, Duration::from_secs(5));
    let _ = Command::new("/bin/kill")
        .args(["-KILL", &program.to_string()])
        .stderr(Stdio::null())
        .status();
    let _ = guard.wait();
    assert!(
        gone,
        "the program outlived a signal to the guard's process group"
    );
}

/// A `ps` that fails once and then prints a fixed table.
#[test]
fn keeps_the_program_when_ps_fails_once() {
    let ps = FakePs::new(
        "once",
        "if [ \"$n\" -lt 2 ]; then exit 1; fi\nprintf '1 0 512\\n'",
    );
    let output = ps.command("/bin/sleep 4; exit 3").output().unwrap();
    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
    assert!(stderr(&output).is_empty(), "{}", stderr(&output));
    assert!(
        ps.calls() >= 2,
        "the guard read the tree {} times",
        ps.calls()
    );
}

/// A `ps` that fails on every other call, so no run of failures reaches the limit.
#[test]
fn keeps_the_program_when_ps_fails_now_and_then() {
    let ps = FakePs::new(
        "every-other",
        "if [ $((n % 2)) -eq 1 ]; then exit 1; fi\nprintf '1 0 512\\n'",
    );
    let output = ps.command("/bin/sleep 4; exit 5").output().unwrap();
    assert_eq!(output.status.code(), Some(5), "{}", stderr(&output));
    assert!(
        ps.calls() >= 3,
        "the guard read the tree {} times",
        ps.calls()
    );
}
