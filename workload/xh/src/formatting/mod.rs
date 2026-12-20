use std::{
    io::{self, Write},
    sync::{LazyLock, OnceLock},
};

use quick_xml::events::Event;
use quick_xml::{Reader, Writer};
use syntect::dumps::from_binary;
use syntect::easy::HighlightLines;
use syntect::highlighting::ThemeSet;
use syntect::parsing::SyntaxSet;
use syntect::util::LinesWithEndings;
use termcolor::WriteColor;

use crate::{buffer::Buffer, cli::Theme};

pub(crate) mod headers;
pub(crate) mod palette;

pub fn get_json_formatter(indent_level: usize) -> jsonxf::Formatter {
    let mut fmt = jsonxf::Formatter::pretty_printer();
    fmt.indent = " ".repeat(indent_level);
    fmt.record_separator = String::from("\n\n");
    fmt.eager_record_separators = true;
    fmt
}

/// Pretty-print an XML document. Whitespace-only text nodes (typically existing
/// indentation) are stripped so that already-formatted XML gets re-indented cleanly.
pub fn format_xml(indent: usize, text: &str) -> io::Result<Vec<u8>> {
    let mut reader = Reader::from_str(text);
    let mut writer = Writer::new_with_indent(Vec::new(), b' ', indent);
    loop {
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(Event::Text(ref e)) if e.iter().all(|b| b.is_ascii_whitespace()) => {}
            Ok(event) => writer.write_event(event)?,
            Err(e) => return Err(io::Error::new(io::ErrorKind::InvalidData, e)),
        }
    }
    Ok(writer.into_inner())
}

/// Format a JSON value using serde. Unlike jsonxf this decodes escaped Unicode values.
///
/// Note that if parsing fails this function will stop midway through and return an error.
/// It should only be used with known-valid JSON.
pub fn serde_json_format(indent_level: usize, text: &str, write: impl Write) -> io::Result<()> {
    let indent = " ".repeat(indent_level);
    let formatter = serde_json::ser::PrettyFormatter::with_indent(indent.as_bytes());
    let mut serializer = serde_json::Serializer::with_formatter(write, formatter);
    let mut deserializer = serde_json::Deserializer::from_str(text);
    serde_transcode::transcode(&mut deserializer, &mut serializer)?;
    Ok(())
}

pub(crate) static THEMES: LazyLock<ThemeSet> = LazyLock::new(|| {
    from_binary(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/themepack.themedump"
    )))
});
static PS_BASIC: LazyLock<SyntaxSet> =
    LazyLock::new(|| from_binary(include_bytes!(concat!(env!("OUT_DIR"), "/basic.packdump"))));
static PS_LARGE: LazyLock<SyntaxSet> =
    LazyLock::new(|| from_binary(include_bytes!(concat!(env!("OUT_DIR"), "/large.packdump"))));

pub struct Highlighter<'a> {
    highlighter: HighlightLines<'static>,
    syntax_set: &'static SyntaxSet,
    out: &'a mut Buffer,
}

/// A wrapper around a [`Buffer`] to add syntax highlighting when printing.
impl<'a> Highlighter<'a> {
    pub fn new(syntax: &'static str, theme: Theme, out: &'a mut Buffer) -> Self {
        let syntax_set: &SyntaxSet = match syntax {
            "json" => &PS_BASIC,
            _ => &PS_LARGE,
        };
        let syntax = syntax_set
            .find_syntax_by_extension(syntax)
            .expect("syntax not found");
        Self {
            highlighter: HighlightLines::new(syntax, theme.as_syntect_theme()),
            syntax_set,
            out,
        }
    }

    /// Write a single piece of highlighted text.
    /// May return a [`io::ErrorKind::Other`] when there is a problem
    /// during highlighting.
    pub fn highlight(&mut self, text: &str) -> io::Result<()> {
        for line in LinesWithEndings::from(text) {
            for (style, component) in self
                .highlighter
                .highlight_line(line, self.syntax_set)
                .map_err(io::Error::other)?
            {
                self.out.set_color(&convert_style(style))?;
                write!(self.out, "{component}")?;
            }
        }
        Ok(())
    }

    pub fn highlight_bytes(&mut self, line: &[u8]) -> io::Result<()> {
        self.highlight(&String::from_utf8_lossy(line))
    }

    pub fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

impl Drop for Highlighter<'_> {
    fn drop(&mut self) {
        // This is just a best-effort attempt to restore the terminal, failure can be ignored
        let _ = self.out.reset();
    }
}

fn convert_style(style: syntect::highlighting::Style) -> termcolor::ColorSpec {
    use syntect::highlighting::FontStyle;
    let mut spec = termcolor::ColorSpec::new();
    spec.set_fg(convert_color(style.foreground))
        .set_underline(style.font_style.contains(FontStyle::UNDERLINE))
        .set_bold(style.font_style.contains(FontStyle::BOLD))
        .set_italic(style.font_style.contains(FontStyle::ITALIC));
    spec
}

// https://github.com/sharkdp/bat/blob/3a85fd767bd1f03debd0a60ac5bc08548f95bc9d/src/terminal.rs
fn convert_color(color: syntect::highlighting::Color) -> Option<termcolor::Color> {
    use termcolor::Color;

    if color.a == 0 {
        // Themes can specify one of the user-configurable terminal colors by
        // encoding them as #RRGGBBAA with AA set to 00 (transparent) and RR set
        // to the 8-bit color palette number. The built-in themes ansi-light,
        // ansi-dark, base16, and base16-256 use this.
        match color.r {
            // For the first 7 colors, use the Color enum to produce ANSI escape
            // sequences using codes 30-37 (foreground) and 40-47 (background).
            // For example, red foreground is \x1b[31m. This works on terminals
            // without 256-color support.
            0x00 => Some(Color::Black),
            0x01 => Some(Color::Red),
            0x02 => Some(Color::Green),
            0x03 => Some(Color::Yellow),
            0x04 => Some(Color::Blue),
            0x05 => Some(Color::Magenta),
            0x06 => Some(Color::Cyan),
            // The 8th color is white. Themes use it as the default foreground
            // color, but that looks wrong on terminals with a light background.
            // So keep that text uncolored instead.
            0x07 => None,
            // For all other colors, produce escape sequences using
            // codes 38;5 (foreground) and 48;5 (background). For example,
            // bright red foreground is \x1b[38;5;9m. This only works on
            // terminals with 256-color support.
            n => Some(Color::Ansi256(n)),
        }
    } else {
        Some(Color::Rgb(color.r, color.g, color.b))
    }
}

pub(crate) fn supports_hyperlinks() -> bool {
    static SUPPORTS_HYPERLINKS: OnceLock<bool> = OnceLock::new();
    *SUPPORTS_HYPERLINKS.get_or_init(supports_hyperlinks::supports_hyperlinks)
}

pub(crate) fn create_hyperlink(text: &str, url: &str) -> String {
    // https://gist.github.com/egmontkob/eb114294efbcd5adb1944c9f3cb5feda
    format!("\x1B]8;;{url}\x1B\\{text}\x1B]8;;\x1B\\")
}

#[cfg(test)]
mod format_xml_6303ca2b {
    use super::format_xml;

    fn formatted(indent: usize, doc: &str) -> String {
        let out = format_xml(indent, doc).expect("format_xml should format well-formed XML");
        String::from_utf8(out).expect("format_xml output should be valid UTF-8")
    }

    /// Whitespace-only text nodes (the indentation you get in hand-written or
    /// already pretty-printed XML) must be discarded and regenerated for the
    /// requested indent width, so the visible layout follows `indent` rather than
    /// whatever spacing the input happened to use.
    #[test]
    fn reindents_whitespace_only_text_nodes_6303ca2b() {
        let cases = [
            // Existing two-space indentation is replaced by the requested four.
            (
                4,
                "<root>\n  <child/>\n</root>",
                "<root>\n    <child/>\n</root>",
            ),
            // Tabs around a child are whitespace-only text nodes too, and are stripped.
            (
                2,
                "<root>\t<child/>\t</root>",
                "<root>\n  <child/>\n</root>",
            ),
            // A whitespace-only node as the sole child of an empty element vanishes.
            (2, "<empty> </empty>", "<empty>\n</empty>"),
            // Several children indented four deep come back indented two deep.
            (
                2,
                "<root>\n    <a/>\n    <b/>\n</root>",
                "<root>\n  <a/>\n  <b/>\n</root>",
            ),
            // Whitespace-only text inside nested elements, including a tab, is
            // re-generated at the matching depth.
            (
                4,
                "<root><a><b/>\t</a>\n</root>",
                "<root>\n    <a>\n        <b/>\n    </a>\n</root>",
            ),
        ];

        for (indent, input, expected) in cases {
            assert_eq!(
                formatted(indent, input),
                expected,
                "formatting {input:?} with indent {indent}"
            );
        }
    }

    /// Text nodes that carry real content are still emitted, so stripping
    /// whitespace-only nodes does not mean dropping text.
    #[test]
    fn keeps_non_whitespace_text_nodes_6303ca2b() {
        assert_eq!(
            formatted(2, "<root> hi there </root>"),
            "<root> hi there </root>"
        );
        assert_eq!(
            formatted(2, "<root>\n  <b/>tail\n</root>"),
            "<root>\n  <b/>tail\n</root>"
        );
    }
}

#[cfg(test)]
mod highlighter_flush_79755195 {
    use super::*;

    /// Text whose highlighting is split into several styled pieces, so that a
    /// lost or half-flushed buffer is visible in the result.
    const INPUT: &str = "{\"greeting\": \"hello\", \"count\": 42}\n";

    /// Drop the ANSI escape sequences that `termcolor` interleaves with the
    /// text, leaving what a terminal would actually show.
    fn strip_ansi(bytes: &[u8]) -> String {
        let mut out = Vec::with_capacity(bytes.len());
        let mut bytes = bytes.iter().copied();
        while let Some(byte) = bytes.next() {
            if byte == 0x1b {
                // Skip the rest of the escape sequence, including its final byte.
                for byte in bytes.by_ref() {
                    if byte.is_ascii_alphabetic() {
                        break;
                    }
                }
            } else {
                out.push(byte);
            }
        }
        String::from_utf8(out).expect("highlighted output is valid UTF-8")
    }

    #[test]
    fn flush_delivers_pending_highlighted_output_79755195() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let path = file.path().to_owned();
        let mut buffer = Buffer::file(file.reopen().unwrap());
        let mut highlighter = Highlighter::new("json", Theme::default(), &mut buffer);

        highlighter.highlight(INPUT).unwrap();

        // Output is buffered, so the destination has not seen anything yet.
        assert_eq!(
            std::fs::read(&path).unwrap(),
            b"",
            "highlighted output should still be pending before flush"
        );

        highlighter.flush().unwrap();

        let written = std::fs::read(&path).unwrap();
        assert!(
            !written.is_empty(),
            "flush should push the pending highlighted output to the destination"
        );
        assert_eq!(
            strip_ansi(&written),
            INPUT,
            "the flushed output should render as the highlighted input, got {written:?}"
        );
    }

    #[test]
    fn flush_reports_writer_failure_79755195() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let path = file.path().to_owned();
        // A read-only handle swallows the small buffered writes but rejects them
        // once flush pushes them out, so the failure can only be seen by flushing.
        let mut buffer = Buffer::file(std::fs::File::open(&path).unwrap());
        let mut highlighter = Highlighter::new("json", Theme::default(), &mut buffer);

        highlighter.highlight(INPUT).unwrap();

        highlighter
            .flush()
            .expect_err("flush should report that the output could not be written");
        assert_eq!(
            std::fs::read(&path).unwrap(),
            b"",
            "nothing should have been written after the failed flush"
        );
    }
}
