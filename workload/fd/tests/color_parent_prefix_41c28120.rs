//! `fd --color=always` must paint the directory prefix of a printed path with the
//! directory color, not just the last path component.
//!
//! For an entry below the search root, `fd` prints the whole relative path, e.g.
//! `outer/red.foo`. The colorized printer splits that path at the first character
//! of the final component, so the leading `outer/` is drawn with the `di` style and
//! `red.foo` with the style for its own file type, which is what a user sees: the
//! directory part in the directory color and the file name in the file's color.
//! The unstyled part of the listing (and the colored listing with the escape
//! sequences removed) is the same text either way, so the boundary is exactly the
//! behavior under test here.

#![cfg(unix)]

mod color_parent_prefix_41c28120 {
    use std::fs;
    use std::path::Path;
    use std::process::Command;

    use tempfile::TempDir;

    const FD_EXE: &str = env!("CARGO_BIN_EXE_fd");

    /// Deterministic colors: the directory color differs from every file color.
    const LS_COLORS: &str = "di=35:*.foo=31:*.txt=36";

    /// Only the directory color is configured here, so a nested file's own name has
    /// no style of its own.
    const DIR_ONLY_LS_COLORS: &str = "di=35";

    const DIR_COLOR: &str = "\u{1b}[35m";
    const FOO_COLOR: &str = "\u{1b}[31m";
    const TXT_COLOR: &str = "\u{1b}[36m";
    const RESET: &str = "\u{1b}[0m";

    /// A tree with entries at several depths, so the printed paths have a
    /// non-empty directory prefix to color.
    fn fixture_41c28120() -> TempDir {
        let dir = TempDir::new().expect("create temporary directory");
        let root = dir.path();

        fs::create_dir(root.join("outer")).expect("create outer");
        fs::create_dir(root.join("outer/inner")).expect("create outer/inner");
        fs::write(root.join("outer/red.foo"), b"contents\n").expect("write red.foo");
        fs::write(root.join("outer/plain"), b"contents\n").expect("write plain");
        fs::write(root.join("outer/inner/deep.txt"), b"contents\n").expect("write deep.txt");

        dir
    }

    /// Run `fd` inside `dir` with the given `--color` mode and return its stdout.
    fn listing_41c28120(dir: &Path, color: &str, ls_colors: &str) -> String {
        let output = Command::new(FD_EXE)
            .current_dir(dir)
            .env("LS_COLORS", ls_colors)
            .env("TERM", "xterm-256color")
            .env_remove("NO_COLOR")
            .args(["--no-global-ignore-file", "--color", color, "."])
            .output()
            .expect("run fd");

        assert!(
            output.status.success(),
            "`fd --color {color}` failed\nstderr:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );

        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    /// Remove the SGR escape sequences `fd` emits, leaving the text a user reads.
    fn visible_41c28120(line: &str) -> String {
        let mut visible = String::new();
        let mut chars = line.chars();
        while let Some(c) = chars.next() {
            if c != '\u{1b}' {
                visible.push(c);
                continue;
            }
            // An SGR sequence is ESC '[' parameters 'm'; drop it entirely.
            if chars.next() == Some('[') {
                for parameter in chars.by_ref() {
                    if parameter == 'm' {
                        break;
                    }
                }
            }
        }
        visible
    }

    /// All output lines once the escape sequences are removed.
    fn visible_lines_41c28120(stdout: &str) -> Vec<String> {
        stdout.lines().map(visible_41c28120).collect()
    }

    /// The raw (still colored) line whose visible text is exactly `path`.
    fn colored_line_for_41c28120<'a>(stdout: &'a str, path: &str) -> &'a str {
        stdout
            .lines()
            .find(|line| visible_41c28120(line) == path)
            .unwrap_or_else(|| {
                panic!(
                    "`fd` printed no entry reading {path:?}\nvisible output:\n{:#?}",
                    visible_lines_41c28120(stdout)
                )
            })
    }

    /// The directory prefix of a printed path is drawn in the directory color and
    /// the last component in the color for its own file type.
    #[test]
    fn nested_path_prefix_uses_directory_color_41c28120() {
        let dir = fixture_41c28120();
        let stdout = listing_41c28120(dir.path(), "always", LS_COLORS);

        // A file two levels below the search root: `outer/` is the directory part.
        let line = colored_line_for_41c28120(&stdout, "outer/red.foo");
        assert_eq!(
            line,
            format!("{DIR_COLOR}outer/{RESET}{FOO_COLOR}red.foo{RESET}"),
            "the `outer/` prefix of `outer/red.foo` was not colored as a directory \
             while `red.foo` kept its own color"
        );

        // A file three levels below the root: the whole prefix, separators included,
        // is the directory part.
        let line = colored_line_for_41c28120(&stdout, "outer/inner/deep.txt");
        assert_eq!(
            line,
            format!("{DIR_COLOR}outer/inner/{RESET}{TXT_COLOR}deep.txt{RESET}"),
            "the `outer/inner/` prefix of `outer/inner/deep.txt` was not colored as a \
             directory while `deep.txt` kept its own color"
        );

        // A directory below the root: the prefix is colored as a directory and so is
        // its own last component (plus the trailing separator).
        let line = colored_line_for_41c28120(&stdout, "outer/inner/");
        assert_eq!(
            line,
            format!("{DIR_COLOR}outer/{RESET}{DIR_COLOR}inner{RESET}{DIR_COLOR}/{RESET}"),
            "the `outer/inner/` prefix of the nested directory was not colored as a \
             directory"
        );
    }

    /// A nested entry whose own name has no style rule still gets a colored
    /// directory prefix, and coloring never changes the text the user reads.
    #[test]
    fn unstyled_basename_keeps_colored_prefix_41c28120() {
        let dir = fixture_41c28120();

        let colored = listing_41c28120(dir.path(), "always", DIR_ONLY_LS_COLORS);
        let plain = listing_41c28120(dir.path(), "never", DIR_ONLY_LS_COLORS);

        // `plain` matches no style rule, so only the `outer/` prefix is colored.
        let line = colored_line_for_41c28120(&colored, "outer/plain");
        assert_eq!(
            line,
            format!("{DIR_COLOR}outer/{RESET}plain"),
            "for a file with no style of its own, only the `outer/` prefix should be \
             colored"
        );

        // Turning color on must not change the text of the listing: every line keeps
        // exactly the characters it has without color, including the full prefix.
        let mut visible_colored = visible_lines_41c28120(&colored);
        let mut visible_plain = visible_lines_41c28120(&plain);
        visible_colored.sort();
        visible_plain.sort();

        assert_eq!(
            visible_colored, visible_plain,
            "coloring the listing changed the text the user reads"
        );
        // Guard against a trivially empty listing making the comparison meaningless.
        assert!(
            visible_colored
                .iter()
                .any(|line| line == "outer/inner/deep.txt"),
            "the colored listing did not contain the nested entry at all: {visible_colored:?}"
        );
    }
}
