//! Tests for the markdown manual page renderer (`xh --generate=man-markdown`),
//! i.e. `generate_markdown` in `src/generation.rs`.
//!
//! The renderer appends clap's `[possible values: ...]` block to an option's
//! entry only when the option really does have possible values, was not marked
//! with `hide_possible_values`, and is not `--pretty` (which already lists its
//! values in its own long help).  Every assertion below pins the complete
//! rendered option entry, so a missing or extra line (or a blank line) in the
//! generated markdown is caught.

use std::process::Command;

/// Render the manual page in markdown format and return it verbatim.
fn render_man_markdown_024be48f() -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_xh"))
        .args(["--generate", "man-markdown"])
        .env("HOME", "")
        .env("NETRC", "")
        .env("XH_CONFIG_DIR", "")
        .env("RUST_BACKTRACE", "0")
        .env("XH_TEST_MODE", "1")
        .output()
        .expect("failed to run `xh --generate=man-markdown`");

    assert!(
        output.status.success(),
        "`xh --generate=man-markdown` failed with {}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );

    String::from_utf8(output.stdout).expect("markdown manual page is not valid UTF-8")
}

/// Extract one complete rendered option entry, starting at the line that begins
/// with `header_prefix` and ending just before the next option entry.
fn option_entry_024be48f(doc: &str, header_prefix: &str) -> String {
    let marker = format!("\n- {header_prefix}");
    let start = doc
        .find(&marker)
        .unwrap_or_else(|| panic!("no option entry starting with {header_prefix:?} in markdown page"))
        + 1;
    let rest = &doc[start..];
    let end = rest[1..]
        .find("\n- ")
        .map(|index| index + 1)
        .unwrap_or(rest.len());
    rest[..end].trim_end_matches('\n').to_string()
}

#[test]
fn man_markdown_shows_possible_values_for_visible_option_024be48f() {
    let doc = render_man_markdown_024be48f();

    // `--style` has possible values and does not hide them, so the entry must
    // end with a blank line and the `[possible values: ...]` block.
    assert_eq!(
        option_entry_024be48f(&doc, "`-s`, `--style=THEME`"),
        concat!(
            "- `-s`, `--style=THEME`: Output coloring style.\n",
            "\n",
            "  [possible values: `auto`, `solarized`, `monokai`, `fruity`]",
        )
    );
}

#[test]
fn man_markdown_hides_possible_values_for_hidden_option_024be48f() {
    let doc = render_man_markdown_024be48f();

    // `--generate` carries `hide_possible_values`, so no `[possible values: ...]`
    // block may be appended even though clap knows its possible values.
    assert_eq!(
        option_entry_024be48f(&doc, "`--generate=KIND`"),
        concat!(
            "- `--generate=KIND`: Generate shell completions or man pages. Possible values are:\n",
            "  \n",
            "  - `complete-bash`: Generate completions for bash\n",
            "  - `complete-elvish`: Generate completions for elvish\n",
            "  - `complete-fish`: Generate completions for fish\n",
            "  - `complete-nushell`: Generate completions for nushell\n",
            "  - `complete-powershell`: Generate completions for powershell\n",
            "  - `complete-zsh`: Generate completions for zsh\n",
            "  - `man`: Generate manual page in roff format\n",
            "  - `man-markdown`: Generate manual page in markdown format\n",
            "    \n",
            "  Example: xh --generate=complete-bash > xh.bash.",
        )
    );
}

#[test]
fn man_markdown_possible_values_blocks_024be48f() {
    let doc = render_man_markdown_024be48f();

    // Exactly these options (in this order) get a generated block: `--style`,
    // `--auth-type`, `--ssl` and `--http-version`. `--pretty` is skipped even
    // though it too has possible values.
    let blocks: Vec<&str> = doc
        .lines()
        .filter(|line| line.contains("[possible values:"))
        .collect();

    assert_eq!(
        blocks,
        [
            "  [possible values: `auto`, `solarized`, `monokai`, `fruity`]",
            "  [possible values: `basic`, `bearer`, `digest`]",
            "  [possible values: `auto`, `tls1`, `tls1.1`, `tls1.2`, `tls1.3`]",
            "  [possible values: `1.0`, `1.1`, `2`, `2-prior-knowledge`, `3-prior-knowledge`]",
        ]
    );
}
