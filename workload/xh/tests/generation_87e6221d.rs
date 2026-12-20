//! Tests for generated man pages (`xh --generate man`).
//!
//! The man page writer renders a `[possible values: ...]` note for options that
//! take a fixed set of values, and only for those options.

mod generation_87e6221d {
    use std::process::Command;

    /// Runs `xh --generate man` in an isolated environment and returns its stdout.
    fn generate_manpage() -> String {
        let binary = assert_cmd::cargo::cargo_bin!("xh");
        let output = Command::new(binary)
            .env("HOME", "")
            .env("NETRC", "")
            .env("XH_CONFIG_DIR", "")
            .env("RUST_BACKTRACE", "0")
            .arg("--generate")
            .arg("man")
            .output()
            .expect("failed to run `xh --generate man`");

        assert!(
            output.status.success(),
            "`xh --generate man` failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("generated man page is not valid UTF-8")
    }

    /// Every `[possible values: ...]` note in the page, with its value list.
    fn possible_value_notes(page: &str) -> Vec<&str> {
        page.match_indices("[possible values: ")
            .map(|(start, _)| {
                let rest = &page[start..];
                let end = rest
                    .find(']')
                    .expect("unterminated `[possible values` note");
                &rest[..=end]
            })
            .collect()
    }

    #[test]
    fn manpage_lists_possible_values_87e6221d() {
        let page = generate_manpage();

        // The page is a man page for xh.
        assert!(page.starts_with(".TH"), "man page has no .TH header");

        let notes = possible_value_notes(&page);
        assert!(
            notes.contains(&"[possible values: basic, bearer, digest]"),
            "man page for --auth-type is missing its possible values,\nnotes: {notes:?}"
        );
        assert!(
            notes.contains(&"[possible values: auto, solarized, monokai, fruity]"),
            "man page for --style is missing its possible values,\nnotes: {notes:?}"
        );

        // The note belongs to the option it documents, in the option's own block.
        let auth_type_block = page
            .split(".TP 4")
            .find(|block| block.contains("\\fB\\-A\\fR, \\fB\\-\\-auth\\-type\\fR"))
            .expect("man page has no --auth-type option");
        assert!(
            auth_type_block.contains("[possible values: basic, bearer, digest]"),
            "`[possible values: ...]` is not attached to --auth-type:\n{auth_type_block}"
        );
    }

    #[test]
    fn manpage_has_no_empty_possible_values_87e6221d() {
        let page = generate_manpage();

        // Options without a fixed value set (flags such as --follow, free-form
        // options such as --header) must not be decorated with a value list.
        assert!(
            !page.contains("[possible values: ]"),
            "man page contains an empty `[possible values: ]` note"
        );

        for note in possible_value_notes(&page) {
            let values = note
                .trim_start_matches("[possible values: ")
                .trim_end_matches(']');
            assert!(
                !values.trim().is_empty(),
                "man page contains an empty value list: {note}"
            );
        }
    }
}
