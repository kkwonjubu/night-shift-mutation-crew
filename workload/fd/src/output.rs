use std::borrow::Cow;
use std::io::{self, Write};

use lscolors::{Indicator, LsColors, Style};

use crate::config::Config;
use crate::dir_entry::DirEntry;
use crate::fmt::FormatTemplate;
use crate::hyperlink::PathUrl;
use crate::sanitize::sanitize_for_term;

// TODO: when std::path::SEPARATORS is stabilized, use that.
// See https://github.com/rust-lang/rust/issues/153106
#[cfg(not(windows))]
const PATH_SEPARATORS: char = std::path::MAIN_SEPARATOR;

#[cfg(windows)]
const PATH_SEPARATORS: &[char] = &['\\', '/'];

fn replace_path_separator(path: &str, new_path_separator: &str) -> String {
    path.replace(PATH_SEPARATORS, new_path_separator)
}

// TODO: this function is performance critical and can probably be optimized
pub fn print_entry<W: Write>(stdout: &mut W, entry: &DirEntry, config: &Config) -> io::Result<()> {
    let mut has_hyperlink = false;
    if config.hyperlink
        && let Some(url) = PathUrl::new(entry.path())
    {
        write!(stdout, "\x1B]8;;{url}\x1B\\")?;
        has_hyperlink = true;
    }

    if let Some(ref format) = config.format {
        print_entry_format(stdout, entry, config, format)?;
    } else if let Some(ref ls_colors) = config.ls_colors {
        print_entry_colorized(stdout, entry, config, ls_colors)?;
    } else {
        print_entry_uncolorized(stdout, entry, config)?;
    };

    if has_hyperlink {
        write!(stdout, "\x1B]8;;\x1B\\")?;
    }

    if config.null_separator {
        write!(stdout, "\0")
    } else {
        writeln!(stdout)
    }
}

// Display a trailing slash if the path is a directory and the config option is enabled.
// If the path_separator option is set, display that instead.
// The trailing slash will not be colored.
#[inline]
fn print_trailing_slash<W: Write>(
    stdout: &mut W,
    entry: &DirEntry,
    config: &Config,
    style: Option<&Style>,
) -> io::Result<()> {
    if entry.file_type().is_some_and(|ft| ft.is_dir()) {
        write!(
            stdout,
            "{}",
            style
                .map(Style::to_nu_ansi_term_style)
                .unwrap_or_default()
                .paint(&config.actual_path_separator)
        )?;
    }
    Ok(())
}

// TODO: this function is performance critical and can probably be optimized
fn print_entry_format<W: Write>(
    stdout: &mut W,
    entry: &DirEntry,
    config: &Config,
    format: &FormatTemplate,
) -> io::Result<()> {
    let output = format.generate(
        entry.stripped_path(config),
        config.path_separator.as_deref(),
    );

    #[cfg(not(unix))]
    return print_entry_format_base(stdout, &output, config);

    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;

        if config.interactive_terminal {
            print_entry_format_base(stdout, &output, config)
        } else {
            // Preserve the original path bytes when stdout is not an interactive terminal.
            stdout.write_all(output.as_os_str().as_bytes())
        }
    }
}

fn print_entry_format_base<W: Write>(
    stdout: &mut W,
    output: &std::ffi::OsStr,
    config: &Config,
) -> io::Result<()> {
    let s = output.to_string_lossy();
    write!(
        stdout,
        "{}",
        sanitize_for_term(&s, config.interactive_terminal)
    )
}

// TODO: this function is performance critical and can probably be optimized
fn print_entry_colorized<W: Write>(
    stdout: &mut W,
    entry: &DirEntry,
    config: &Config,
    ls_colors: &LsColors,
) -> io::Result<()> {
    let mut offset = 0;
    let path = entry.stripped_path(config);
    let path_str = path.to_string_lossy();

    if let Some(parent) = path.parent() {
        offset = parent.to_string_lossy().len();
        for c in path_str[offset..].chars() {
            if std::path::is_separator(c) {
                offset += c.len_utf8();
            } else {
                break;
            }
        }
    }

    if offset > 0 {
        let mut parent_str = Cow::from(&path_str[..offset]);
        if let Some(ref separator) = config.path_separator {
            *parent_str.to_mut() = replace_path_separator(&parent_str, separator);
        }

        let style = ls_colors
            .style_for_indicator(Indicator::Directory)
            .map(Style::to_nu_ansi_term_style)
            .unwrap_or_default();
        let safe_parent = sanitize_for_term(&parent_str, config.interactive_terminal);
        // We explicitly use prefix/suffix instead of paint so that we can use Sanitized
        write!(
            stdout,
            "{}{}{}",
            style.prefix(),
            safe_parent,
            style.suffix()
        )?;
    }

    let style = entry
        .style(ls_colors)
        .map(Style::to_nu_ansi_term_style)
        .unwrap_or_default();
    let safe_basename = sanitize_for_term(&path_str[offset..], config.interactive_terminal);
    // We explicitly use prefix/suffix instead of paint so that we can use Sanitized
    write!(
        stdout,
        "{}{}{}",
        style.prefix(),
        safe_basename,
        style.suffix()
    )?;

    print_trailing_slash(
        stdout,
        entry,
        config,
        ls_colors.style_for_indicator(Indicator::Directory),
    )?;

    Ok(())
}

// TODO: this function is performance critical and can probably be optimized
fn print_entry_uncolorized_base<W: Write>(
    stdout: &mut W,
    entry: &DirEntry,
    config: &Config,
) -> io::Result<()> {
    let path = entry.stripped_path(config);

    let mut path_string = path.to_string_lossy();
    if let Some(ref separator) = config.path_separator {
        *path_string.to_mut() = replace_path_separator(&path_string, separator);
    }
    let safe = sanitize_for_term(&path_string, config.interactive_terminal);
    write!(stdout, "{safe}")?;
    print_trailing_slash(stdout, entry, config, None)
}

#[cfg(not(unix))]
fn print_entry_uncolorized<W: Write>(
    stdout: &mut W,
    entry: &DirEntry,
    config: &Config,
) -> io::Result<()> {
    print_entry_uncolorized_base(stdout, entry, config)
}

#[cfg(unix)]
fn print_entry_uncolorized<W: Write>(
    stdout: &mut W,
    entry: &DirEntry,
    config: &Config,
) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;

    if config.interactive_terminal || config.path_separator.is_some() {
        print_entry_uncolorized_base(stdout, entry, config)
    } else {
        // Piped output: raw bytes so invalid UTF-8 filenames reach downstream tools intact.
        stdout.write_all(entry.stripped_path(config).as_os_str().as_bytes())?;
        print_trailing_slash(stdout, entry, config, None)
    }
}

/// Tests for the `--format` output path. On Unix the formatted entry is only rendered via
/// `print_entry_format_base` when stdout is a terminal, so these tests drive `print_entry`
/// with `interactive_terminal` enabled and inspect the bytes it writes.
#[cfg(test)]
mod formatted_output_b5566963 {
    use std::ffi::OsString;
    use std::path::PathBuf;

    use super::*;

    fn config_with_format(format: &str) -> Config {
        Config {
            full_path_base: None,
            ignore_hidden: true,
            read_fdignore: true,
            read_parent_ignore: true,
            read_vcsignore: true,
            require_git_to_read_vcsignore: false,
            read_global_ignore: true,
            follow_links: false,
            one_file_system: false,
            null_separator: false,
            max_depth: None,
            min_depth: None,
            prune: false,
            threads: 1,
            quiet: false,
            max_buffer_time: None,
            ls_colors: None,
            interactive_terminal: true,
            file_types: None,
            extensions: None,
            format: Some(FormatTemplate::parse(format)),
            command: None,
            batch_size: 0,
            exclude_patterns: Vec::new(),
            ignore_files: Vec::new(),
            size_constraints: Vec::new(),
            time_constraints: Vec::new(),
            #[cfg(unix)]
            owner_constraint: None,
            show_filesystem_errors: false,
            path_separator: None,
            actual_path_separator: std::path::MAIN_SEPARATOR.to_string(),
            max_results: None,
            strip_cwd_prefix: false,
            hyperlink: false,
            ignore_contain: Vec::new(),
        }
    }

    /// A regular file with an ordinary name; the entry is rendered without touching the
    /// filesystem, since `--format` output does not consult metadata.
    fn entry(path: &str) -> DirEntry {
        DirEntry::broken_symlink(PathBuf::from(OsString::from(path)), Some(1))
    }

    fn render(config: &Config, paths: &[&str]) -> String {
        let mut stdout = Vec::new();
        for path in paths {
            print_entry(&mut stdout, &entry(path), config).expect("printing an entry must succeed");
        }
        String::from_utf8(stdout).expect("output is valid UTF-8")
    }

    /// Listing a single file with `--format {}` prints exactly that file's name.
    #[test]
    fn format_prints_single_entry_name_b5566963() {
        let config = config_with_format("{}");
        let output = render(&config, &["report.txt"]);
        assert_eq!(output, "report.txt\n");
        assert!(!output.is_empty(), "a listed entry must produce output");
    }

    /// Several entries each occupy their own output line, in the order they are printed.
    #[test]
    fn format_prints_one_line_per_entry_b5566963() {
        let config = config_with_format("{}");
        let output = render(&config, &["a.txt", "b.txt", "sub"]);
        assert_eq!(output, "a.txt\nb.txt\nsub\n");
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(lines, vec!["a.txt", "b.txt", "sub"]);
    }

    /// Literal text around the placeholder is kept, so a formatted column is emitted for
    /// every entry rather than an empty line.
    #[test]
    fn format_keeps_literal_text_around_placeholder_b5566963() {
        let config = config_with_format("found: {}");
        let output = render(&config, &["a.txt"]);
        assert_eq!(output, "found: a.txt\n");
    }

    /// On a terminal, control characters in a filename are escaped instead of being written
    /// raw, while the entry itself is still printed.
    #[test]
    fn format_escapes_control_characters_for_terminal_b5566963() {
        let config = config_with_format("{}");
        let output = render(&config, &["evil\x1b]52;c;payload.txt"]);
        assert_eq!(output, "evil\\x1B]52;c;payload.txt\n");
        assert!(!output.contains('\x1b'), "no raw escape may reach the terminal");
    }
}
