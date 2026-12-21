#![cfg(unix)]
use std::{
    env, fs,
    path::PathBuf,
    process::{Command, Output},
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
