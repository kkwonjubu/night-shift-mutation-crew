#![cfg(unix)]
use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command};

#[test]
fn measurement_uses_requested_options_and_returns_real_counts() {
    let dir = std::env::temp_dir().join(format!("ns-measure-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let cargo = dir.join("cargo");
    fs::write(&cargo, "#!/bin/sh\necho \"$*\" > \"$FIXTURE/calls\"\nenv | grep -E '^CARGO_TARGET_[A-Z0-9_]+_RUNNER=' > \"$FIXTURE/runner\"\nif [ ! -d \"$NS_SWEEP_DIR\" ]; then echo missing > \"$FIXTURE/sweep-error\"; exit 9; fi\nls -a \"$NS_SWEEP_DIR\" > \"$FIXTURE/sweep-entries\"\nprintf '%s\\n' \"$NS_SWEEP_DIR\" > \"$FIXTURE/sweep\"\nprintf 'a\\nb\\n' >> \"$NS_SWEEP_DIR/removed.log\"\nwhile [ \"$1\" != --output ]; do shift; done\nshift\nmkdir -p \"$1/mutants.out\"\ncp \"$FIXTURE/source.json\" \"$1/mutants.out/outcomes.json\"\nexit 2\n").unwrap();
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
        serde_json::json!({
            "caught": 1,
            "missed": 1,
            "timeout": 1,
            "unviable": 1,
            "total": 4,
            "test_rss_limit_mb": 4096,
            "left_files_removed": 2
        })
    );
    assert_eq!(fs::read_to_string(&out).unwrap(), data);
    let call = fs::read_to_string(dir.join("calls")).unwrap();
    for arg in [
        "--timeout 60",
        "--jobs 4",
        "--no-default-features",
        "--features one",
    ] {
        assert!(call.contains(arg), "{call}");
    }
    let runner = fs::read_to_string(dir.join("runner")).unwrap();
    let runner = runner.trim();
    let (variable, value) = runner.split_once('=').unwrap();
    assert!(variable.starts_with("CARGO_TARGET_"), "{runner}");
    assert!(variable.ends_with("_RUNNER"), "{runner}");
    assert!(
        variable
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'),
        "{runner}"
    );
    assert!(value.contains("memguard --limit-mb 4096 --"), "{runner}");

    let sweep = fs::read_to_string(dir.join("sweep")).unwrap();
    let sweep = Path::new(sweep.trim());
    assert!(sweep.is_absolute(), "{}", sweep.display());
    let entries: Vec<String> = fs::read_to_string(dir.join("sweep-entries"))
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(entries, [".", ".."], "the sweep directory starts empty");

    let limited = Command::new(env!("CARGO_BIN_EXE_ns"))
        .arg("measure")
        .arg("--workdir")
        .arg(&dir)
        .arg("--out")
        .arg(&out)
        .args(["--test-rss-limit-mb", "64"])
        .env("FIXTURE", &dir)
        .env("PATH", format!("{}:/usr/bin:/bin", dir.display()))
        .output()
        .unwrap();
    assert!(
        limited.status.success(),
        "{}",
        String::from_utf8_lossy(&limited.stderr)
    );
    let counts: serde_json::Value = serde_json::from_slice(&limited.stdout).unwrap();
    assert_eq!(counts["test_rss_limit_mb"], 64);
    assert_eq!(counts["total"], 4);
    assert_eq!(counts["left_files_removed"], 2);
    let runner = fs::read_to_string(dir.join("runner")).unwrap();
    assert!(runner.contains("memguard --limit-mb 64 --"), "{runner}");
    fs::remove_dir_all(dir).unwrap();
}
