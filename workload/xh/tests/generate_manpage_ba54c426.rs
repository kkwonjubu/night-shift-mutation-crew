//! Behavioural tests for `xh --generate man`.
//!
//! An option's possible values must be listed in the manual page only when the
//! option does not hide them (and is not the special-cased `--pretty`). An
//! option that hides its possible values (listing them by hand in its long
//! help instead, such as `--generate` itself) must keep them out of the
//! generated manpage.

use std::process::Command;

/// Render the manual page and return it as a string.
fn render_manpage() -> String {
    let path = assert_cmd::cargo::cargo_bin!("xh");
    let output = Command::new(path)
        .env("HOME", "")
        .env("NETRC", "")
        .env("XH_CONFIG_DIR", "")
        // Pin the date that ends up in the manpage header.
        .env("SOURCE_DATE_EPOCH", "0")
        .arg("--generate=man")
        .output()
        .expect("failed to run `xh --generate=man`");
    assert!(
        output.status.success(),
        "`xh --generate=man` failed with {:?}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("manpage output is not valid UTF-8")
}

/// The roff block of the option whose header line contains `needle`.
fn option_section<'a>(manpage: &'a str, needle: &str) -> &'a str {
    let hit = manpage
        .find(needle)
        .unwrap_or_else(|| panic!("manpage has no option header containing {needle:?}"));
    let start = manpage[..hit].rfind('\n').map_or(0, |i| i + 1);
    let rest = &manpage[start..];
    let end = rest.find("\n.TP 4\n").unwrap_or(rest.len());
    &rest[..end]
}

#[test]
fn manpage_omits_possible_values_for_option_that_hides_them_ba54c426() {
    let manpage = render_manpage();
    let generate = option_section(&manpage, "\\-\\-generate");

    // The option and the values it accepts are still documented...
    assert!(
        generate.contains("complete\\-bash"),
        "`--generate` section lost its documented values:\n{generate}"
    );
    assert!(
        generate.contains("man\\-markdown"),
        "`--generate` section lost its documented values:\n{generate}"
    );

    // ...but not through the auto-generated list, because they are hidden.
    assert!(
        !generate.contains("possible values"),
        "`--generate` hides its possible values, but the manpage lists them:\n{generate}"
    );
}

#[test]
fn manpage_lists_possible_values_for_option_that_shows_them_ba54c426() {
    let manpage = render_manpage();

    let style = option_section(&manpage, "\\-\\-style");
    assert!(
        style.contains("[possible values: auto, solarized, monokai, fruity]"),
        "`--style` section is missing its possible values:\n{style}"
    );

    let auth_type = option_section(&manpage, "\\-\\-auth\\-type");
    assert!(
        auth_type.contains("[possible values: basic, bearer, digest]"),
        "`--auth-type` section is missing its possible values:\n{auth_type}"
    );
}
