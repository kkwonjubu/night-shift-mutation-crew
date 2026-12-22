//! `xh --curl` translation of the `--ssl/--tls-version` option.
//!
//! A request configured for a specific TLS version must be translated into the
//! curl flags that request that same version, and no version option at all must
//! be emitted when xh is left at its default ("auto").

use crate::prelude::get_command;

/// The curl command xh prints for a request with the given extra flags.
fn translate_c2ece32b(extra: &[&str]) -> String {
    let output = get_command()
        .arg("--curl")
        .args(extra)
        .arg(":")
        .output()
        .expect("failed to run `xh --curl`");

    assert!(
        output.status.success(),
        "`xh --curl {:?} :` failed: {}",
        extra,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("the curl translation is valid UTF-8")
}

/// The arguments of a printed curl command. `:` and the TLS flags are unquoted,
/// so plain whitespace splitting is enough.
fn curl_args_c2ece32b(translation: &str) -> Vec<&str> {
    translation.split_whitespace().collect()
}

/// A curl command must start with `curl`, and `--flag value` pairs must be
/// adjacent: true for the whole invocation as xh prints it.
fn assert_curl_invocation_c2ece32b(translation: &str) {
    let args = curl_args_c2ece32b(translation);
    assert_eq!(
        args.first().copied(),
        Some("curl"),
        "expected a curl invocation, got: {translation:?}"
    );
    assert!(
        args.len() > 1,
        "expected arguments after `curl`, got: {translation:?}"
    );
}

fn has_flag_pair_c2ece32b(args: &[&str], flag: &str, value: &str) -> bool {
    args.windows(2).any(|w| w[0] == flag && w[1] == value)
}

/// A request asking for TLS 1.3 is translated to curl's TLS 1.3 option, capping
/// the maximum version at 1.3 and never mentioning another version.
#[test]
fn curl_translation_emits_tls_1_3_c2ece32b() {
    let translation = translate_c2ece32b(&["--ssl=tls1.3"]);
    assert_curl_invocation_c2ece32b(&translation);
    let args = curl_args_c2ece32b(&translation);

    assert!(
        args.contains(&"--tlsv1.3"),
        "a TLS 1.3 request should use --tlsv1.3, got: {translation:?}"
    );
    assert!(
        has_flag_pair_c2ece32b(&args, "--tls-max", "1.3"),
        "a TLS 1.3 request should cap --tls-max at 1.3, got: {translation:?}"
    );

    for other in ["--tlsv1.0", "--tlsv1.1", "--tlsv1.2"] {
        assert!(
            !args.contains(&other),
            "a TLS 1.3 request must not also ask for {other}, got: {translation:?}"
        );
    }
}

/// A request asking for TLS 1.2 still gets TLS 1.2: the 1.3 branch must not
/// shadow the version actually requested.
#[test]
fn curl_translation_emits_tls_1_2_c2ece32b() {
    let translation = translate_c2ece32b(&["--ssl=tls1.2"]);
    assert_curl_invocation_c2ece32b(&translation);
    let args = curl_args_c2ece32b(&translation);

    assert!(
        args.contains(&"--tlsv1.2"),
        "a TLS 1.2 request should use --tlsv1.2, got: {translation:?}"
    );
    assert!(
        has_flag_pair_c2ece32b(&args, "--tls-max", "1.2"),
        "a TLS 1.2 request should cap --tls-max at 1.2, got: {translation:?}"
    );
    assert!(
        !args.contains(&"--tlsv1.3"),
        "a TLS 1.2 request must not ask for TLS 1.3, got: {translation:?}"
    );
}

/// Without an explicit version xh negotiates ("auto"), so the translation pins
/// no version at all.
#[test]
fn curl_translation_omits_tls_version_by_default_c2ece32b() {
    for extra in [&[][..], &["--ssl=auto"][..]] {
        let translation = translate_c2ece32b(extra);
        assert_curl_invocation_c2ece32b(&translation);
        let args = curl_args_c2ece32b(&translation);

        assert!(
            !args
                .iter()
                .any(|arg| arg.starts_with("--tlsv1") || *arg == "--tls-max"),
            "an automatic TLS version needs no version flags (flags {extra:?}), got: {translation:?}"
        );
    }
}
