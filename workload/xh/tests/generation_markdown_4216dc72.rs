//! Regression tests for `xh --generate man-markdown`, the markdown manual page.
//!
//! The only thing a user sees from `generate_markdown` is the markdown it prints,
//! so these tests run the documented entry point (`xh --generate man-markdown`)
//! and assert on the generated OPTIONS section.

mod markdown_options_4216dc72 {
    use std::process::Command;

    /// Cargo-cross for ARM runs tests using qemu.
    ///
    /// It sets an environment variable like this:
    /// CARGO_TARGET_ARM_UNKNOWN_LINUX_GNUEABIHF_RUNNER=qemu-arm
    fn find_runner() -> Option<String> {
        for (key, value) in std::env::vars() {
            if key.starts_with("CARGO_TARGET_") && key.ends_with("_RUNNER") && !value.is_empty() {
                return Some(value);
            }
        }
        None
    }

    /// A command for the `xh` binary under test, set up like `get_base_command`
    /// in `tests/cli.rs`.
    fn xh_command_4216dc72() -> Command {
        let path = env!("CARGO_BIN_EXE_xh");
        let mut cmd = if let Some(runner) = find_runner() {
            let mut runner = runner.split_whitespace();
            let mut cmd = Command::new(runner.next().unwrap());
            for arg in runner {
                cmd.arg(arg);
            }
            cmd.arg(path);
            cmd
        } else {
            Command::new(path)
        };
        cmd.env("HOME", "");
        cmd.env("NETRC", "");
        cmd.env("XH_CONFIG_DIR", "");
        cmd
    }

    /// Run `xh --generate man-markdown` and return the markdown it printed.
    fn generate_man_markdown_4216dc72() -> String {
        let output = xh_command_4216dc72()
            .args(["--generate", "man-markdown"])
            .output()
            .expect("failed to run `xh --generate man-markdown`");

        assert!(
            output.status.success(),
            "`xh --generate man-markdown` failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        String::from_utf8(output.stdout).expect("generated manual page should be valid UTF-8")
    }

    /// The body of the `## OPTIONS` section of the generated manual page.
    fn options_section_4216dc72(markdown: &str) -> &str {
        let (_, rest) = markdown
            .split_once("## OPTIONS\n")
            .expect("generated manual page should have an OPTIONS section");
        let end = rest
            .find("\n## ")
            .expect("OPTIONS section should be followed by another section");
        &rest[..end]
    }

    #[test]
    fn markdown_options_section_lists_each_option_4216dc72() {
        // `--generate man-markdown` neither sends a request nor reads stdin, and the
        // markdown manual page carries no date, so its output is deterministic.
        let markdown = generate_man_markdown_4216dc72();
        let options = options_section_4216dc72(&markdown);

        // The OPTIONS section documents the command line options, including their
        // short and long spellings and the value names of options taking a value.
        for expected in [
            "- `-j`, `--json`: ",
            "- `--multipart`: ",
            "- `--pretty=STYLE`: ",
            "- `-o`, `--output=FILE`: ",
            "- `--generate=KIND`: ",
        ] {
            assert!(
                options.contains(expected),
                "OPTIONS section should document {expected:?}:\n{options}"
            );
        }

        // Every top-level OPTIONS bullet documents a flag (`--option`, optionally with
        // its `-x` short form). Positional arguments such as the request items are
        // documented under POSITIONAL ARGUMENTS, never as option entries.
        for line in options.lines().filter(|line| line.starts_with("- ")) {
            assert!(
                line.starts_with("- `-") || line.starts_with("- `--"),
                "OPTIONS section should only list flags, found: {line:?}"
            );
        }
        assert!(
            !options.contains("REQUEST_ITEM"),
            "OPTIONS section should not document the REQUEST_ITEM positional argument:\n{options}"
        );

        // Option bodies keep their indented help, e.g. the possible values list.
        assert!(
            options.contains("\n  - `complete-bash`: Generate completions for bash\n"),
            "OPTIONS section should keep the indented help of options:\n{options}"
        );
    }
}
