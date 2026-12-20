#![cfg(unix)]
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "ns-check-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&path).unwrap();
        let cargo = path.join("cargo");
        fs::write(&cargo, "#!/bin/sh\necho \"$*\" >> \"$FIXTURE/calls\"\nenv | grep -E '^CARGO_TARGET_[A-Z0-9_]+_RUNNER=' >> \"$FIXTURE/runner\"\nif [ \"$1\" = test ]; then cat \"$FIXTURE/baseline\"; exit \"$(cat \"$FIXTURE/status\")\"; fi\nwhile [ \"$1\" != --output ]; do shift; done\nshift\nmkdir -p \"$1/mutants.out\"\ncat \"$FIXTURE/caught\" > \"$1/mutants.out/caught.txt\"\n").unwrap();
        fs::set_permissions(cargo, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(
            path.join("baseline"),
            "test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n",
        )
        .unwrap();
        fs::write(path.join("status"), "0").unwrap();
        fs::write(path.join("caught"), "a.rs:2:1: replace x\n").unwrap();
        fs::write(path.join("outcomes"), r#"{"outcomes":[{"scenario":{"Mutant":{"name":"z.rs:1:1: replace z","file":"z.rs","span":{"start":{"line":1,"column":1}},"genre":"x"}},"summary":"CaughtMutant"},{"scenario":{"Mutant":{"name":"a.rs:2:1: replace x","file":"a.rs","span":{"start":{"line":2,"column":1}},"genre":"x"}},"summary":"CaughtMutant"}]}"#).unwrap();
        Self(path)
    }
    fn check(&self) -> serde_json::Value {
        let output = Command::new(env!("CARGO_BIN_EXE_ns"))
            .args(["check", "--workdir"])
            .arg(&self.0)
            .arg("--outcomes")
            .arg(self.0.join("outcomes"))
            .arg("--out")
            .arg(self.0.join("out"))
            .args([
                "--timeout",
                "5",
                "--no-default-features",
                "--feature",
                "example",
            ])
            .env("FIXTURE", &self.0)
            .env("PATH", format!("{}:/usr/bin:/bin", self.0.display()))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn baseline_and_known_mutant_are_both_required() {
    let f = Fixture::new();
    let passed = f.check();
    assert_eq!(passed["passed"], true);
    assert_eq!(passed["tests_passed"], 3);
    assert_eq!(passed["mutant"], "a.rs:2:1: replace x");
    assert_eq!(passed["mutant_result"], "Killed");
    // The mutant run, and only the mutant run, goes through the memory guard.
    let runner = fs::read_to_string(f.0.join("runner")).unwrap();
    assert_eq!(runner.lines().count(), 1, "{runner}");
    assert!(runner.contains("memguard --limit-mb 4096 --"), "{runner}");
    let calls = fs::read_to_string(f.0.join("calls")).unwrap();
    assert_eq!(calls.lines().count(), 2);
    assert!(calls
        .lines()
        .all(|s| s.contains("--no-default-features") && s.contains("--features example")));
    fs::write(f.0.join("caught"), "").unwrap();
    let survived = f.check();
    assert_eq!(survived["passed"], false);
    assert_eq!(survived["mutant_result"], "Survived");
    fs::write(
        f.0.join("baseline"),
        "test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n",
    )
    .unwrap();
    let zero = f.check();
    assert_eq!(zero["passed"], false);
    assert_eq!(zero["reason"], "baseline ran zero tests");
    fs::write(f.0.join("status"), "1").unwrap();
    fs::write(f.0.join("baseline"), "test suite::bad ... FAILED\ntest result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out\n").unwrap();
    let failed = f.check();
    assert_eq!(failed["failing_tests"][0], "suite::bad");
    assert_eq!(failed["reason"], "baseline tests failed");
}
