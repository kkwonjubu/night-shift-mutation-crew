//! Regression tests for the "possible values" block of `xh --generate man`.
//!
//! The man page generator only appends a `[possible values: ...]` paragraph for
//! options that actually enumerate their values, that do not hide them, and
//! that are not the `--pretty` option (whose values are spelled out in its long
//! help instead). An option without enumerated values must never show up with
//! an empty list.

use std::process::Command;

/// Run `xh --generate man` reproducibly and return its stdout.
fn generate_man_page_8d347125() -> String {
    let mut cmd = Command::new(assert_cmd::cargo::cargo_bin!("xh"));
    cmd.env("HOME", "")
        .env("NETRC", "")
        .env("XH_CONFIG_DIR", "")
        // Keep the rendered date stable and independent of the wall clock.
        .env("SOURCE_DATE_EPOCH", "0")
        .arg("--generate")
        .arg("man");

    let output = cmd.output().expect("failed to run `xh --generate man`");
    assert!(
        output.status.success(),
        "`xh --generate man` failed with {:?}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr),
    );
    String::from_utf8(output.stdout).expect("man page output is not valid UTF-8")
}

fn possible_values_lines_8d347125(man_page: &str) -> Vec<&str> {
    man_page
        .lines()
        .map(str::trim)
        .filter(|line| line.contains("[possible values:"))
        .collect()
}

#[test]
fn man_page_lists_possible_values_only_for_enumerated_options_8d347125() {
    let man_page = generate_man_page_8d347125();
    let lines = possible_values_lines_8d347125(&man_page);

    // `--theme`, `--auth-type`, `--tls-version` and `--http-version` are the
    // options whose values the generated man page documents.
    assert_eq!(
        lines,
        vec![
            "[possible values: auto, solarized, monokai, fruity]",
            "[possible values: basic, bearer, digest]",
            "[possible values: auto, tls1, tls1.1, tls1.2, tls1.3]",
            "[possible values: 1.0, 1.1, 2, 2\\-prior\\-knowledge, 3\\-prior\\-knowledge]",
        ],
        "man page should list possible values only for options that enumerate them",
    );
}

#[test]
fn man_page_never_shows_an_empty_possible_values_list_8d347125() {
    let man_page = generate_man_page_8d347125();

    assert!(
        !man_page.contains("[possible values: ]"),
        "man page contains an empty possible-values list:\n{man_page}",
    );

    // `--generate` hides its own possible values (`hide_possible_values`) and
    // documents them in its long help, so they must not be repeated in a
    // generated list either.
    assert!(
        !man_page.contains("[possible values: complete-bash"),
        "man page lists values for `--generate`, which hides them:\n{man_page}",
    );

    // Sanity check: the enumerated options are still documented.
    assert!(
        man_page.contains("[possible values: basic, bearer, digest]"),
        "man page is missing the possible values of `--auth-type`",
    );
}
