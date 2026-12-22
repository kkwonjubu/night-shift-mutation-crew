use predicates::prelude::PredicateBooleanExt as _;
use predicates::str::contains;

use crate::prelude::*;

/// The curl command printed by `xh --curl :`, which requests no compression.
fn plain_translation_stdout_d8f63364() -> Vec<u8> {
    get_command()
        .args(["--curl"])
        .arg(":")
        .assert()
        .success()
        .get_output()
        .stdout
        .clone()
}

/// Requesting compression has no curl equivalent, so the `--curl` translation
/// says so.
///
/// `-x` is a counter: every positive count asks for compression and must be
/// reported. The ignored flag is dropped from the translation, so the emitted
/// curl command itself must stay identical to the one printed without `-x`.
#[test]
fn curl_translation_warns_about_compress_when_requested_d8f63364() {
    const WARNING: &str = "Ignored -x/--compress";

    let baseline = plain_translation_stdout_d8f63364();
    assert!(
        !baseline.is_empty(),
        "expected --curl to print a translated command"
    );

    // At and above the threshold, whatever the count and whichever spelling.
    let requested: [&[&str]; 5] = [
        &["-x"],
        &["-x", "-x"],
        &["--compress"],
        &["-x", "-x", "-x"],
        &["-x", "-x", "-x", "-x", "-x"],
    ];
    for flags in requested {
        let mut args: Vec<&str> = vec!["--curl"];
        args.extend_from_slice(flags);

        let assert = get_command()
            .args(&args)
            .arg(":")
            .assert()
            .success()
            .stderr(contains(WARNING));

        // The ignored flag must not leak into the curl command itself.
        assert_eq!(
            assert.get_output().stdout,
            baseline,
            "--curl output changed when {flags:?} was passed"
        );
    }
}

/// Without `-x`, compression was not requested, so there is nothing to report:
/// the translation must not warn about a flag the user never passed.
#[test]
fn curl_translation_is_silent_about_compress_by_default_d8f63364() {
    get_command()
        .args(["--curl"])
        .arg(":")
        .assert()
        .success()
        .stderr(contains("Ignored -x/--compress").not());
}
