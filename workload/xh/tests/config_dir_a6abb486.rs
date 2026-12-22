#![cfg(target_os = "macos")]
//! How `xh` picks its configuration directory on macOS.
//!
//! `~/Library/Application Support/xh` is the legacy location and
//! `$XDG_CONFIG_HOME/xh` (or `~/.config/xh`) the preferred one. The legacy
//! directory is only a *fallback*: it is used when it exists and the preferred
//! directory does not. As soon as the preferred directory exists it wins, so a
//! `config.json` in the legacy directory must not influence a run.
//!
//! The tests drive the real binary with a throwaway `$HOME` and
//! `$XDG_CONFIG_HOME`, put a different `default_options` in each location and
//! check which one is honoured.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use assert_cmd::cargo::cargo_bin;
use tempfile::TempDir;

/// The preferred configuration directory: `$XDG_CONFIG_HOME/xh`.
fn new_config_dir_a6abb486(config_home: &Path) -> PathBuf {
    config_home.join("xh")
}

/// The legacy configuration directory: `~/Library/Application Support/xh`.
fn legacy_config_dir_a6abb486(home: &Path) -> PathBuf {
    home.join("Library").join("Application Support").join("xh")
}

/// Write a `config.json` with the given `default_options` into `dir`.
fn write_config_a6abb486(dir: &Path, default_options: &str) {
    std::fs::create_dir_all(dir).expect("failed to create a config directory");
    std::fs::write(
        dir.join("config.json"),
        format!(r#"{{"default_options": {default_options}}}"#),
    )
    .expect("failed to write config.json");
}

/// A command that runs the real binary as if it were installed for the given
/// `$HOME` / `$XDG_CONFIG_HOME`. `XH_CONFIG_DIR` is removed so that the
/// configuration directory is really discovered from the environment.
fn xh_a6abb486(home: &Path, config_home: &Path) -> Command {
    let mut cmd = Command::new(cargo_bin!("xh"));
    cmd.env("HOME", home)
        .env("XDG_CONFIG_HOME", config_home)
        .env_remove("XH_CONFIG_DIR")
        .env("NETRC", "")
        .env("NO_COLOR", "1")
        .env("RUST_BACKTRACE", "0")
        // Keep output independent of whether a terminal is attached.
        .env("XH_TEST_MODE", "1")
        // Pretend stdin and stdout are terminals: stdin then carries no request
        // body, so the items below are the whole request data.
        .env("XH_TEST_MODE_TERM", "1")
        .stdin(Stdio::null())
        .args([":", "--offline", "--print=B", "sort=asc", "limit=100"]);
    cmd
}

/// Run `xh` and return its stdout, panicking on a non-zero exit.
fn run_xh_a6abb486(cmd: &mut Command) -> String {
    let output = cmd.output().expect("failed to run xh");
    assert!(
        output.status.success(),
        "xh failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("xh stdout is valid UTF-8")
}

/// Both directories exist: the preferred one wins, so the items are sent
/// form-encoded (`--form` from `$XDG_CONFIG_HOME/xh/config.json`) rather than
/// as the JSON body the legacy directory's config asks for.
#[test]
fn prefers_new_config_dir_when_both_exist_a6abb486() {
    let home = TempDir::new().unwrap();
    let config_home = TempDir::new().unwrap();

    write_config_a6abb486(&legacy_config_dir_a6abb486(home.path()), r#"["--json"]"#);
    write_config_a6abb486(
        &new_config_dir_a6abb486(config_home.path()),
        r#"["--form"]"#,
    );

    assert_eq!(
        run_xh_a6abb486(&mut xh_a6abb486(home.path(), config_home.path())),
        "sort=asc&limit=100\n\n",
        "the config in $XDG_CONFIG_HOME/xh should be the one that is read"
    );
}

/// Only the legacy directory exists: it is still used, so its `config.json`
/// takes effect.
#[test]
fn falls_back_to_legacy_config_dir_when_new_dir_is_absent_a6abb486() {
    let home = TempDir::new().unwrap();
    let config_home = TempDir::new().unwrap();

    write_config_a6abb486(&legacy_config_dir_a6abb486(home.path()), r#"["--form"]"#);
    assert!(
        !new_config_dir_a6abb486(config_home.path()).exists(),
        "the preferred config directory must not exist in this scenario"
    );

    assert_eq!(
        run_xh_a6abb486(&mut xh_a6abb486(home.path(), config_home.path())),
        "sort=asc&limit=100\n\n",
        "the legacy config should be read when the preferred directory is missing"
    );
}

/// Only the preferred directory exists: nothing falls back to the legacy path
/// (which is absent anyway) and its `config.json` takes effect.
#[test]
fn uses_new_config_dir_when_legacy_dir_is_absent_a6abb486() {
    let home = TempDir::new().unwrap();
    let config_home = TempDir::new().unwrap();

    write_config_a6abb486(
        &new_config_dir_a6abb486(config_home.path()),
        r#"["--form"]"#,
    );
    assert!(
        !legacy_config_dir_a6abb486(home.path()).exists(),
        "the legacy config directory must not exist in this scenario"
    );

    assert_eq!(
        run_xh_a6abb486(&mut xh_a6abb486(home.path(), config_home.path())),
        "sort=asc&limit=100\n\n"
    );
}
