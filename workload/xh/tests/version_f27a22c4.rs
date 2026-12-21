//! Regression tests for the output of xh's `--version` / `-V` flags.
//!
//! `--version` reports the "long" version, which is the package version
//! followed by the enabled-features line, so users must see an actual
//! version string rather than just the bare program name.

use std::process::Command;

const XH: &str = env!("CARGO_BIN_EXE_xh");

/// Run the compiled binary with one version flag and return its stdout.
fn version_stdout(arg: &str) -> String {
    let output = Command::new(XH)
        .arg(arg)
        .output()
        .unwrap_or_else(|err| panic!("failed to run {XH}: {err}"));
    assert!(
        output.status.success(),
        "`xh {arg}` exited with {:?}",
        output.status
    );
    String::from_utf8(output.stdout).expect("version output should be valid UTF-8")
}

/// Split a version header line into its program name and version string.
fn split_version_header(output: &str) -> (String, String) {
    let header = output.lines().next().unwrap_or_default();
    let (name, version) = header
        .split_once(' ')
        .unwrap_or_else(|| panic!("expected `name version`, got {header:?}"));
    (name.to_string(), version.to_string())
}

#[test]
fn long_version_flag_prints_version_f27a22c4() {
    let stdout = version_stdout("--version");
    let (name, version) = split_version_header(&stdout);

    assert_eq!(name, "xh");
    assert_eq!(
        version,
        env!("CARGO_PKG_VERSION"),
        "`--version` should print the package version, got {stdout:?}"
    );
    assert!(
        version.contains('.'),
        "`--version` should print a version number, got {stdout:?}"
    );
}

#[test]
fn long_version_flag_prints_enabled_features_f27a22c4() {
    let stdout = version_stdout("--version");
    let mut lines = stdout.lines();

    let header = lines
        .next()
        .expect("`--version` should print a header line");
    assert!(
        header.starts_with(concat!("xh ", env!("CARGO_PKG_VERSION"))),
        "`--version` should print `xh <version>` first, got {stdout:?}"
    );

    let features = lines
        .next()
        .unwrap_or_else(|| panic!("`--version` should print the enabled features, got {stdout:?}"));
    assert!(
        !features.trim().is_empty(),
        "the features line should not be blank, got {stdout:?}"
    );
    for status in features.split_whitespace() {
        assert!(
            status.starts_with('+') || status.starts_with('-'),
            "unexpected feature status {status:?} in {features:?}"
        );
    }

    assert_eq!(
        lines.next(),
        None,
        "`--version` should print exactly two lines, got {stdout:?}"
    );
}

#[test]
fn short_version_flag_prints_version_f27a22c4() {
    let stdout = version_stdout("-V");
    let (name, version) = split_version_header(&stdout);

    assert_eq!(name, "xh");
    assert_eq!(
        version,
        env!("CARGO_PKG_VERSION"),
        "`-V` should print the package version, got {stdout:?}"
    );
}
