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
mod xml_whitespace_6303ca2b {
    use super::format_xml;

    fn format(indent: usize, doc: &str) -> String {
        String::from_utf8(format_xml(indent, doc).unwrap()).unwrap()
    }

    /// Whitespace-only text nodes (existing indentation, blank lines, tabs) are
    /// stripped, so they must not influence the formatted output at all: a
    /// document whose element content is only whitespace has to format exactly
    /// like the same document without that whitespace.
    #[test]
    fn whitespace_only_content_is_stripped_6303ca2b() {
        let stripped = format(2, "<a></a>");
        for doc in [
            "<a>   </a>",
            "<a>\n  </a>",
            "<a>\t\t</a>",
            "<a>\r\n \t </a>",
            "<a>          </a>",
        ] {
            assert_eq!(
                format(2, doc),
                stripped,
                "formatting {doc:?} should ignore its whitespace-only content",
            );
        }
    }

    /// Formatting an already hand-indented document must produce exactly the same
    /// bytes as formatting the same document written without any of that
    /// indentation.
    #[test]
    fn existing_indentation_does_not_change_output_6303ca2b() {
        let messy = concat!(
            "<root>\n",
            "\t<a>1</a>\n",
            "\t<b>   </b>\n",
            "\t<c/>\n",
            "\t<d>\n",
            "\t\t<e>\n",
            "\t\t</e>\n",
            "\t</d>\n",
            "</root>",
        );
        let compact = "<root><a>1</a><b></b><c/><d><e></e></d></root>";
        assert_eq!(format(2, messy), format(2, compact));
    }

    /// Control: text content that is not purely whitespace is preserved verbatim,
    /// including its surrounding spaces.
    #[test]
    fn non_whitespace_content_is_preserved_6303ca2b() {
        let out = format(2, "<a> x </a>");
        assert!(out.contains(" x "), "unexpected output {out:?}");
        assert_ne!(out, format(2, "<a></a>"));
        assert_ne!(out, format(2, "<a>x</a>"));
    }
}

#[cfg(test)]
mod highlighter_flush_79755195 {
    use std::fs::{self, File};
    use std::path::PathBuf;

    use crate::buffer::Buffer;
    use crate::cli::Theme;
    use crate::utils::random_string;

    use super::Highlighter;

    /// The highlighter interleaves ANSI color escapes with the text it writes.
    /// Strip them so the text underneath can be compared.
    fn strip_ansi(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(start) = rest.find('\x1b') {
            out.push_str(&rest[..start]);
            // An escape sequence runs from the ESC up to its final letter.
            let after_esc = &rest[start + 1..];
            let end = after_esc
                .find(|c: char| c.is_ascii_alphabetic())
                .map(|i| i + 1)
                .unwrap_or(after_esc.len());
            rest = &after_esc[end..];
        }
        out.push_str(rest);
        out
    }

    /// A file for the highlighter to write into, plus a way to inspect what has
    /// actually reached the operating system so far.
    struct Sink {
        path: PathBuf,
    }

    impl Sink {
        fn new() -> Self {
            let mut path = std::env::temp_dir();
            path.push(format!("xh-highlighter-flush-{}-79755195", random_string()));
            Self { path }
        }

        fn buffer(&self) -> Buffer {
            Buffer::file(File::create(&self.path).unwrap())
        }

        /// The text that has reached the file, with color escapes stripped.
        fn text(&self) -> String {
            strip_ansi(&fs::read_to_string(&self.path).unwrap())
        }

        /// How many raw bytes have reached the file.
        fn written_len(&self) -> u64 {
            fs::metadata(&self.path).unwrap().len()
        }
    }

    impl Drop for Sink {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.path);
        }
    }

    /// Everything highlighted before a `flush` must be visible in the output
    /// destination once `flush` returns, and not only when the highlighter is
    /// dropped.
    #[test]
    fn flush_writes_pending_output_to_sink_79755195() {
        let sink = Sink::new();
        let mut buffer = sink.buffer();
        let mut highlighter = Highlighter::new("json", Theme::default(), &mut buffer);

        highlighter.highlight("{\"key\": \"value\"}\n").unwrap();

        // Output is buffered, so nothing has arrived yet.
        assert_eq!(sink.written_len(), 0);

        highlighter.flush().unwrap();

        // After flushing, the whole formatted line is in the file. Only the
        // color escapes have been added on top of the input text.
        assert_eq!(sink.text(), "{\"key\": \"value\"}\n");
        assert!(sink.written_len() > 0);
    }

    /// Each `flush` publishes exactly the chunks emitted since the previous
    /// one: nothing is withheld, nothing is duplicated, and the order is kept.
    #[test]
    fn each_flush_publishes_only_new_output_79755195() {
        let sink = Sink::new();
        let mut buffer = sink.buffer();
        let mut highlighter = Highlighter::new("json", Theme::default(), &mut buffer);

        highlighter.highlight("{\"first\": 1}\n").unwrap();
        highlighter.flush().unwrap();
        assert_eq!(sink.text(), "{\"first\": 1}\n");

        highlighter.highlight("{\"second\": 2}\n").unwrap();
        // Not visible yet.
        assert_eq!(sink.text(), "{\"first\": 1}\n");

        highlighter.flush().unwrap();
        assert_eq!(sink.text(), "{\"first\": 1}\n{\"second\": 2}\n");
    }

    /// Flushing with nothing pending succeeds and writes nothing.
    #[test]
    fn flush_with_no_pending_output_writes_nothing_79755195() {
        let sink = Sink::new();
        let mut buffer = sink.buffer();
        let mut highlighter = Highlighter::new("json", Theme::default(), &mut buffer);

        highlighter.flush().unwrap();
        assert_eq!(sink.written_len(), 0);

        highlighter.flush().unwrap();
        assert_eq!(sink.written_len(), 0);
    }
}

#[cfg(test)]
mod highlighter_drop_088860a7 {
    use std::io::{Read, Seek, SeekFrom};

    use super::*;

    #[test]
    fn dropping_highlighter_resets_terminal_style_088860a7() {
        let backing = tempfile::tempfile().unwrap();
        let mut reader = backing.try_clone().unwrap();
        let mut out = Buffer::file(backing);

        {
            let mut highlighter = Highlighter::new("json", Theme::Monokai, &mut out);
            highlighter.highlight("{\"key\": \"value\"}\n").unwrap();
            // `highlighter` is dropped here without an explicit reset or flush.
        }

        out.write_all(b"plain text\n").unwrap();
        out.flush().unwrap();

        reader.seek(SeekFrom::Start(0)).unwrap();
        let mut output = String::new();
        reader.read_to_string(&mut output).unwrap();

        let plain_start = output
            .find("plain text\n")
            .expect("plain text was not written");
        let highlighted = &output[..plain_start];
        assert!(
            highlighted.contains('\x1b'),
            "expected syntax highlighting escapes before plain text, got {highlighted:?}"
        );
        assert!(
            highlighted.ends_with("\x1b[0m"),
            "dropping the highlighter must emit a style reset, got {highlighted:?}"
        );
        assert_eq!(&output[plain_start..], "plain text\n");
    }
}

#[cfg(test)]
mod hyperlink_4fcd1ec6 {
    use super::create_hyperlink;

    /// Opening sequence of an OSC 8 hyperlink: `ESC ] 8 ; ; <url> ESC \`.
    const OSC8_OPEN: &str = "\x1b]8;;";
    /// String terminator that ends both the opening sequence and the link.
    const ST: &str = "\x1b\\";

    /// The full terminal markup a hyperlink with this label and destination must
    /// produce: an OSC 8 opening sequence carrying the URL, the label as the
    /// visible text, then an empty OSC 8 sequence that closes the link.
    fn expected_markup(label: &str, url: &str) -> String {
        format!("{OSC8_OPEN}{url}{ST}{label}{OSC8_OPEN}{ST}")
    }

    /// The text a user sees on screen, i.e. what remains once the terminal has
    /// interpreted the OSC 8 sequences.
    fn visible_text(markup: &str) -> &str {
        let (_, after_open) = markup
            .split_once(OSC8_OPEN)
            .expect("hyperlink should open with an OSC 8 sequence");
        let (_, after_url) = after_open
            .split_once(ST)
            .expect("opening sequence should be terminated");
        let (visible, _) = after_url
            .split_once(OSC8_OPEN)
            .expect("hyperlink should be closed with an OSC 8 sequence");
        visible
    }

    #[test]
    fn renders_label_and_destination_4fcd1ec6() {
        let label = "label-A-4fcd1ec6";
        let url = "https://example.test/a";

        let link = create_hyperlink(label, url);

        // Golden assertion: the exact bytes a terminal needs to turn this label
        // into a clickable link pointing at that destination.
        assert_eq!(
            link,
            "\x1b]8;;https://example.test/a\x1b\\label-A-4fcd1ec6\x1b]8;;\x1b\\"
        );
        assert_eq!(link, expected_markup(label, url));

        // The label and the URL passed in both show up, and the visible text is
        // exactly the label rather than the URL or a placeholder.
        assert_eq!(visible_text(&link), label);
        assert!(
            link.contains(url),
            "destination {url:?} missing from {link:?}"
        );
        assert!(
            !link.contains("xyzzy"),
            "hyperlink should not contain a stub string: {link:?}"
        );
    }

    #[test]
    fn distinct_links_render_distinctly_4fcd1ec6() {
        let first = create_hyperlink("label-A-4fcd1ec6", "https://example.test/a");
        let second = create_hyperlink("label-B-4fcd1ec6", "https://example.test/b");

        assert_ne!(first, second);
        assert_eq!(
            first,
            expected_markup("label-A-4fcd1ec6", "https://example.test/a")
        );
        assert_eq!(
            second,
            expected_markup("label-B-4fcd1ec6", "https://example.test/b")
        );
        assert_eq!(visible_text(&first), "label-A-4fcd1ec6");
        assert_eq!(visible_text(&second), "label-B-4fcd1ec6");
        assert!(!first.contains("xyzzy") && !second.contains("xyzzy"));

        // Each argument flows through on its own: same label with another
        // destination, and another label with the same destination, both differ
        // from the original markup.
        assert_ne!(
            first,
            create_hyperlink("label-A-4fcd1ec6", "https://example.test/c")
        );
        assert_ne!(
            first,
            create_hyperlink("label-C-4fcd1ec6", "https://example.test/a")
        );
    }
}

#[cfg(test)]
mod hyperlink_34f710bf {
    use super::create_hyperlink;

    const FAQ_URL: &str =
        "https://github.com/ducaale/xh/blob/master/FAQ.md#header-value-encoding";

    // An OSC 8 hyperlink is `ESC ] 8 ; ; <url> ESC \ <text> ESC ] 8 ; ; ESC \`.
    // A terminal renders only <text> and opens <url> when it is clicked, so both
    // the label and the target have to survive in the emitted bytes.
    // `print_headers` uses this for the FAQ link it appends to badly encoded
    // header values, so an empty result would silently drop that link.
    const OPEN: &str = "\x1B]8;;";
    const ST: &str = "\x1B\\";
    const CLOSE: &str = "\x1B]8;;\x1B\\";

    #[test]
    fn hyperlink_renders_label_and_url_34f710bf() {
        let link = create_hyperlink("UTF-8", FAQ_URL);

        assert!(!link.is_empty(), "hyperlink collapsed to nothing: {link:?}");
        assert!(link.starts_with(OPEN), "missing OSC 8 introducer: {link:?}");
        assert!(link.ends_with(CLOSE), "missing OSC 8 terminator: {link:?}");

        // Between the introducer and the terminator: `<url> ESC \ <text>`.
        let body = &link[OPEN.len()..link.len() - CLOSE.len()];
        let (url, visible_text) = body
            .split_once(ST)
            .unwrap_or_else(|| panic!("hyperlink has no URL terminator: {link:?}"));

        assert_eq!(url, FAQ_URL, "hyperlink lost its target URL: {link:?}");
        // This is what the user actually sees on screen.
        assert_eq!(visible_text, "UTF-8");
    }

    #[test]
    fn hyperlink_is_exact_osc8_sequence_34f710bf() {
        assert_eq!(
            create_hyperlink("docs", "https://example.com/a?b=c"),
            "\x1B]8;;https://example.com/a?b=c\x1B\\docs\x1B]8;;\x1B\\"
        );
    }
}
