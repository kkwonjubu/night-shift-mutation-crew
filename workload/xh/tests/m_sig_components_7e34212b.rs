//! Tests for `MessageSignature::has_components()` (`src/cli.rs`).
//!
//! `has_components()` answers "did the user give this request any message
//! signature components?", and two user-visible behaviours hang off it:
//!
//! - `--curl` reports `--unstable-m-sig-comp` as ignored when (and only when)
//!   components were actually supplied, because curl has no equivalent.
//! - A binary built without the `http-message-signatures` feature refuses any
//!   message signature option, components included.
//!
//! Both are asserted from the outside (stdout/stderr/exit status only), so
//! inverting the predicate inside `has_components()` is caught.

mod m_sig_components_7e34212b {
    use std::process::Command;

    /// Like `tests/cli.rs`'s `get_command()`, isolated from the user's own
    /// config, session and netrc files so the assertions stay deterministic.
    fn xh() -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_xh"));
        cmd.env("HOME", "")
            .env("NETRC", "")
            .env("XH_CONFIG_DIR", "")
            .env("RUST_BACKTRACE", "0")
            .env("XH_TEST_MODE", "1")
            .env("XH_TEST_MODE_TERM", "1");
        #[cfg(target_os = "windows")]
        cmd.env("XH_TEST_MODE_WIN_HOME_DIR", "");
        cmd
    }

    fn run(mut cmd: Command) -> (bool, String, String) {
        let output = cmd.output().expect("failed to run xh");
        (
            output.status.success(),
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    }

    #[test]
    fn curl_translation_warns_about_supplied_signature_components_7e34212b() {
        let mut cmd = xh();
        cmd.args([
            "--curl",
            "--unstable-m-sig-comp=@method,@authority",
            "http://example.com/get",
        ]);
        let (success, stdout, stderr) = run(cmd);

        assert!(success, "xh --curl should succeed, stderr: {stderr:?}");
        // The translation itself still happens.
        assert!(
            stdout.starts_with("curl ") && stdout.contains("example.com/get"),
            "expected a curl translation on stdout, got: {stdout:?}"
        );
        // Those components have no curl equivalent, so the user must be told.
        assert!(
            stderr.contains("Ignored --unstable-m-sig-comp"),
            "expected a warning that --unstable-m-sig-comp is ignored, got: {stderr:?}"
        );
    }

    #[test]
    fn curl_translation_is_quiet_about_absent_signature_components_7e34212b() {
        let mut cmd = xh();
        cmd.args(["--curl", "http://example.com/get"]);
        let (success, stdout, stderr) = run(cmd);

        assert!(success, "xh --curl should succeed, stderr: {stderr:?}");
        assert!(
            stdout.starts_with("curl ") && stdout.contains("example.com/get"),
            "expected a curl translation on stdout, got: {stdout:?}"
        );
        // Nothing to drop, so nothing to warn about.
        assert!(
            !stderr.contains("unstable-m-sig-comp"),
            "a request without signature components must not mention \
             --unstable-m-sig-comp, got: {stderr:?}"
        );
    }

    /// Without the `http-message-signatures` feature, supplying components must
    /// be a hard error rather than a silently dropped option. `--offline` keeps
    /// the test from touching the network.
    #[cfg(not(feature = "http-message-signatures"))]
    #[test]
    fn supplied_components_are_rejected_without_signature_support_7e34212b() {
        let mut cmd = xh();
        cmd.args([
            "--offline",
            "--unstable-m-sig-comp=@method",
            "http://example.com/get",
        ]);
        let (success, stdout, stderr) = run(cmd);

        assert!(
            !success,
            "expected xh to fail, stdout: {stdout:?}, stderr: {stderr:?}"
        );
        assert!(
            stderr.contains("built without message signature support"),
            "expected the missing-feature error, got: {stderr:?}"
        );
    }
}
