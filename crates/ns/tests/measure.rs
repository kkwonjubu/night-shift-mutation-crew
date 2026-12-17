#![cfg(unix)]
use std::{fs, os::unix::fs::PermissionsExt, process::Command};

#[test]
fn measurement_uses_requested_options_and_returns_real_counts() {
    let dir = std::env::temp_dir().join(format!("ns-measure-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let cargo = dir.join("cargo");
    fs::write(&cargo, "#!/bin/sh\necho \"$*\" > \"$FIXTURE/calls\"\nwhile [ \"$1\" != --output ]; do shift; done\nshift\nmkdir -p \"$1/mutants.out\"\ncp \"$FIXTURE/source.json\" \"$1/mutants.out/outcomes.json\"\nexit 2\n").unwrap();
    fs::set_permissions(&cargo, fs::Permissions::from_mode(0o700)).unwrap();
    let data = r#"{"outcomes":[{"scenario":"Baseline","summary":"Success"},{"scenario":{"Mutant":{}},"summary":"CaughtMutant"},{"scenario":{"Mutant":{}},"summary":"MissedMutant"},{"scenario":{"Mutant":{}},"summary":"Timeout"},{"scenario":{"Mutant":{}},"summary":"Unviable"}]}"#;
    fs::write(dir.join("source.json"), data).unwrap();
    let out = dir.join("combined.json");
    let result = Command::new(env!("CARGO_BIN_EXE_ns"))
        .arg("measure")
        .arg("--workdir")
        .arg(&dir)
        .arg("--out")
        .arg(&out)
        .args(["--no-default-features", "--feature", "one"])
        .env("FIXTURE", &dir)
        .env("PATH", format!("{}:/usr/bin:/bin", dir.display()))
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let counts: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(
        counts,
        serde_json::json!({"caught":1,"missed":1,"timeout":1,"unviable":1,"total":4})
    );
    assert_eq!(fs::read_to_string(out).unwrap(), data);
    let call = fs::read_to_string(dir.join("calls")).unwrap();
    for arg in [
        "--timeout 60",
        "--jobs 4",
        "--no-default-features",
        "--features one",
    ] {
        assert!(call.contains(arg), "{call}");
    }
    fs::remove_dir_all(dir).unwrap();
}
