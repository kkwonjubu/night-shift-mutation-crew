#![cfg(unix)]
use std::{
    env,
    process::Command,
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
