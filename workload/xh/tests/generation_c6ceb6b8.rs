//! Tests for the generated markdown manual page (`xh --generate man-markdown`).
//!
//! The possible-values listing is only rendered for options that are *not*
//! `--pretty`, because `--pretty` documents its values in its own long help.
//! These tests pin down both halves of that rule.

mod man_markdown_c6ceb6b8 {
    use std::process::Command;

    fn render_man_markdown_c6ceb6b8() -> String {
        let output = Command::new(env!("CARGO_BIN_EXE_xh"))
            .args(["--generate", "man-markdown"])
            .output()
            .expect("failed to run `xh --generate man-markdown`");
        assert!(
            output.status.success(),
            "`xh --generate man-markdown` failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("generated markdown is not valid UTF-8")
    }

    /// The generated markdown for a single option: its entry line plus
    /// everything up to the start of the next entry.
    fn option_section_c6ceb6b8<'a>(markdown: &'a str, header_piece: &str) -> &'a str {
        let start = markdown.find(header_piece).unwrap_or_else(|| {
            panic!(
                "option entry containing {header_piece:?} is missing from the generated markdown"
            )
        });
        let rest = &markdown[start..];
        let end = rest[1..].find("\n- ").map_or(rest.len(), |i| i + 1);
        &rest[..end]
    }

    #[test]
    fn man_markdown_lists_possible_values_for_style_c6ceb6b8() {
        let markdown = render_man_markdown_c6ceb6b8();

        let style = option_section_c6ceb6b8(&markdown, "`--style=THEME`");
        assert!(
            style.contains("  [possible values: `auto`, `solarized`, `monokai`, `fruity`]\n"),
            "--style should list its possible values in the generated markdown, got:\n{style}"
        );
    }

    #[test]
    fn man_markdown_omits_possible_values_for_pretty_c6ceb6b8() {
        let markdown = render_man_markdown_c6ceb6b8();

        let pretty = option_section_c6ceb6b8(&markdown, "`--pretty=STYLE`");
        assert!(
            pretty.contains("- `all`: (default) Enable both coloring and formatting"),
            "--pretty should document its values in its long help, got:\n{pretty}"
        );
        assert!(
            !pretty.contains("[possible values:"),
            "--pretty should not get an extra possible-values list, got:\n{pretty}"
        );
    }
}
