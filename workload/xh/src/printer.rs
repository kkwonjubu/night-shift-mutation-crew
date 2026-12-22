use std::borrow::Cow;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::time::Instant;

use encoding_rs::Encoding;
use encoding_rs_io::DecodeReaderBytesBuilder;
use mime::Mime;
use reqwest::blocking::{Body, Request, Response};
use reqwest::cookie::CookieStore;
use reqwest::header::{ACCEPT, CONTENT_LENGTH, CONTENT_TYPE, COOKIE, HOST, HeaderMap, HeaderValue};
use url::Url;

use crate::formatting::headers::HeaderFormatter;
use crate::utils::reason_phrase;
use crate::{
    buffer::Buffer,
    cli::FormatOptions,
    cli::{Pretty, Theme},
    decoder::{decompress, get_compression_type},
    formatting::serde_json_format,
    formatting::{Highlighter, format_xml, get_json_formatter},
    middleware::ResponseExt,
    utils::{BUFFER_SIZE, copy_largebuf, test_mode},
};

const BINARY_SUPPRESSOR: &str = concat!(
    "+-----------------------------------------+\n",
    "| NOTE: binary data not shown in terminal |\n",
    "+-----------------------------------------+\n",
    "\n"
);

/// A wrapper around a reader that reads line by line, (optionally) returning
/// an error if the line appears to be binary.
///
/// This is meant for streaming output. `checked` should typically be
/// set to buffer.is_terminal(), but if you need neither checking nor
/// highlighting then you may not need a `BinaryGuard` at all.
///
/// This reader does not validate UTF-8.
struct BinaryGuard<'a, T: Read> {
    reader: BufReader<&'a mut T>,
    buffer: Vec<u8>,
    checked: bool,
}

#[derive(Debug)]
struct FoundBinaryData;

impl std::fmt::Display for FoundBinaryData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("binary data not shown in terminal")
    }
}

impl std::error::Error for FoundBinaryData {}

impl<'a, T: Read> BinaryGuard<'a, T> {
    fn new(reader: &'a mut T, checked: bool) -> Self {
        Self {
            reader: BufReader::with_capacity(BUFFER_SIZE, reader),
            buffer: Vec::new(),
            checked,
        }
    }

    /// Return at least one complete line.
    ///
    /// Compared to returning exactly one line, this gives you more information
    /// about when data comes in. It's better to flush after each `read_lines`
    /// call than to flush after each individual line.
    ///
    /// We only work with complete lines to accommodate the syntax highlighting
    /// and the binary data (null byte) detection. HTTPie processes exactly
    /// one line at a time.
    ///
    /// We work off the assumption that if the response contains a null byte
    /// then none of it should be shown, and therefore the earlier we detect
    /// the null byte, the better. This basically matches the non-streaming
    /// behavior. But if it takes a while for the first null byte to show up
    /// then it's unpredictable when the plain text output is cut off by the
    /// binary suppressor. HTTPie is more consistent in this regard.
    fn read_lines(&mut self) -> io::Result<Option<&[u8]>> {
        self.buffer.clear();
        loop {
            let buf = match self.reader.fill_buf() {
                Ok(buf) => buf,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            };
            if self.checked && buf.contains(&b'\0') {
                return Err(io::Error::new(io::ErrorKind::InvalidData, FoundBinaryData));
            } else if buf.is_empty() {
                if self.buffer.is_empty() {
                    return Ok(None);
                } else {
                    return Ok(Some(&self.buffer));
                }
            } else if let Some(ind) = memchr::memrchr(b'\n', buf) {
                // Potential optimization: return a slice of buf instead of copying.
                // (We'd have to delay the call to .consume() until the next call.)
                // (There is a weird borrow checker problem.)
                self.buffer.extend_from_slice(&buf[..=ind]);
                self.reader.consume(ind + 1);
                return Ok(Some(&self.buffer));
            } else {
                self.buffer.extend_from_slice(buf);
                let n = buf.len(); // borrow checker
                self.reader.consume(n);
                // It would be nice to return early if self.buffer is growing very large
                // or if it's been a long time since the last read. But especially the
                // second is hard to implement, and we'd want to pair this with flushing
                // the output buffer. (HTTPie does nothing of this kind.)
            }
        }
    }
}

pub struct Printer {
    format_json: bool,
    json_indent_level: usize,
    format_xml: bool,
    xml_indent_level: usize,
    sort_headers: bool,
    color: bool,
    theme: Theme,
    stream: Option<bool>,
    buffer: Buffer,
}

impl Printer {
    pub fn new(
        pretty: Pretty,
        theme: Theme,
        stream: impl Into<Option<bool>>,
        buffer: Buffer,
        format_options: FormatOptions,
    ) -> Self {
        Printer {
            format_json: format_options.json_format.unwrap_or(pretty.format()),
            json_indent_level: format_options.json_indent.unwrap_or(4),
            format_xml: format_options.xml_format.unwrap_or(pretty.format()),
            xml_indent_level: format_options.xml_indent.unwrap_or(2),
            sort_headers: format_options.headers_sort.unwrap_or(pretty.format()),
            color: pretty.color(),
            stream: stream.into(),
            theme,
            buffer,
        }
    }

    fn get_highlighter(&mut self, syntax: &'static str) -> Highlighter<'_> {
        Highlighter::new(syntax, self.theme, &mut self.buffer)
    }

    fn get_header_formatter(&mut self) -> HeaderFormatter<'_, Buffer> {
        let is_terminal = self.buffer.is_terminal();
        HeaderFormatter::new(
            &mut self.buffer,
            self.color.then(|| self.theme.as_syntect_theme()),
            is_terminal,
            self.sort_headers,
        )
    }

    fn print_colorized_text(&mut self, text: &str, syntax: &'static str) -> io::Result<()> {
        self.get_highlighter(syntax).highlight(text)
    }

    fn print_syntax_text(&mut self, text: &str, syntax: &'static str) -> io::Result<()> {
        if self.color {
            self.print_colorized_text(text, syntax)
        } else {
            self.buffer.print(text)
        }
    }

    fn print_json_text(&mut self, text: &str, check_valid: bool) -> io::Result<()> {
        if !self.format_json {
            // We don't have to do anything specialized, so fall back to the generic version
            return self.print_syntax_text(text, "json");
        }

        if check_valid && !valid_json(text) {
            // JSONXF may mess up the text, e.g. by removing whitespace
            // This is somewhat common as application/json is the default
            // content type for requests
            return self.print_syntax_text(text, "json");
        }

        if self.color {
            let mut buf = Vec::new();
            serde_json_format(self.json_indent_level, text, &mut buf)?;
            buf.write_all(b"\n\n")?;
            // in principle, buf should already be valid UTF-8,
            // because JSONXF doesn't mangle it
            let text = String::from_utf8_lossy(&buf);
            self.print_colorized_text(&text, "json")
        } else {
            serde_json_format(self.json_indent_level, text, &mut self.buffer)?;
            self.buffer.write_all(b"\n\n")?;
            self.buffer.flush()?;
            Ok(())
        }
    }

    fn print_xml_text(&mut self, body: &str) -> io::Result<()> {
        if !self.format_xml {
            return self.print_syntax_text(body, "xml");
        }

        let mut buf = match format_xml(self.xml_indent_level, body) {
            Ok(buf) => buf,
            Err(err) => {
                log::debug!("Failed to format XML: {err}");
                return self.print_syntax_text(body, "xml");
            }
        };
        buf.extend_from_slice(b"\n\n");

        if self.color {
            let text = String::from_utf8_lossy(&buf);
            self.print_colorized_text(&text, "xml")
        } else {
            self.buffer.write_all(&buf)?;
            self.buffer.flush()?;
            Ok(())
        }
    }

    fn print_body_text(&mut self, content_type: ContentType, body: &str) -> io::Result<()> {
        match content_type {
            ContentType::Json => self.print_json_text(body, true),
            ContentType::Xml => self.print_xml_text(body),
            ContentType::Html => self.print_syntax_text(body, "html"),
            ContentType::Css => self.print_syntax_text(body, "css"),
            // In HTTPie part of this behavior is gated behind the --json flag
            // But it does JSON formatting even without that flag, so doing
            // this check unconditionally is fine
            ContentType::Text | ContentType::JavaScript if valid_json(body) => {
                self.print_json_text(body, false)
            }
            ContentType::JavaScript => self.print_syntax_text(body, "js"),
            _ => self.buffer.print(body),
        }
    }

    fn print_stream(&mut self, reader: &mut impl Read) -> io::Result<()> {
        if !self.buffer.is_terminal() {
            return copy_largebuf(reader, &mut self.buffer, true);
        }
        let mut guard = BinaryGuard::new(reader, true);
        while let Some(lines) = guard.read_lines()? {
            self.buffer.write_all(lines)?;
            self.buffer.flush()?;
        }
        Ok(())
    }

    fn print_colorized_stream(
        &mut self,
        stream: &mut impl Read,
        syntax: &'static str,
    ) -> io::Result<()> {
        let mut guard = BinaryGuard::new(stream, self.buffer.is_terminal());
        let mut highlighter = self.get_highlighter(syntax);
        while let Some(lines) = guard.read_lines()? {
            for line in lines.split_inclusive(|&b| b == b'\n') {
                highlighter.highlight_bytes(line)?;
            }
            highlighter.flush()?;
        }
        Ok(())
    }

    fn print_syntax_stream(
        &mut self,
        stream: &mut impl Read,
        syntax: &'static str,
    ) -> io::Result<()> {
        if self.color {
            self.print_colorized_stream(stream, syntax)
        } else {
            self.print_stream(stream)
        }
    }

    fn print_json_stream(&mut self, stream: &mut impl Read) -> io::Result<()> {
        if !self.format_json {
            // We don't have to do anything specialized, so fall back to the generic version
            self.print_syntax_stream(stream, "json")
        } else if self.color {
            let mut guard = BinaryGuard::new(stream, self.buffer.is_terminal());
            let mut formatter = get_json_formatter(self.json_indent_level);
            let mut highlighter = self.get_highlighter("json");
            let mut buf = Vec::new();
            while let Some(lines) = guard.read_lines()? {
                formatter.format_buf(lines, &mut buf)?;
                for line in buf.split_inclusive(|&b| b == b'\n') {
                    highlighter.highlight_bytes(line)?;
                }
                highlighter.flush()?;
                buf.clear();
            }
            Ok(())
        } else {
            let mut formatter = get_json_formatter(self.json_indent_level);
            if !self.buffer.is_terminal() {
                let mut buf = vec![0; BUFFER_SIZE];
                loop {
                    match stream.read(&mut buf) {
                        Ok(0) => return Ok(()),
                        Ok(n) => {
                            formatter.format_buf(&buf[0..n], &mut self.buffer)?;
                            self.buffer.flush()?;
                        }
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(e) => return Err(e),
                    }
                }
            }
            let mut guard = BinaryGuard::new(stream, true);
            while let Some(lines) = guard.read_lines()? {
                formatter.format_buf(lines, &mut self.buffer)?;
                self.buffer.flush()?;
            }
            Ok(())
        }
    }

    fn print_body_stream(
        &mut self,
        content_type: ContentType,
        body: &mut impl Read,
    ) -> io::Result<()> {
        match content_type {
            ContentType::Json => self.print_json_stream(body),
            ContentType::Xml => self.print_syntax_stream(body, "xml"),
            ContentType::Html => self.print_syntax_stream(body, "html"),
            ContentType::Css => self.print_syntax_stream(body, "css"),
            // print_body_text() has fancy JSON detection, but we can't do that here
            ContentType::JavaScript => self.print_syntax_stream(body, "js"),
            _ => self.print_stream(body),
        }
    }

    pub fn print_separator(&mut self) -> io::Result<()> {
        self.buffer.print("\n")?;
        self.buffer.flush()?;
        Ok(())
    }

    pub fn print_request_headers<T>(&mut self, request: &Request, cookie_jar: &T) -> io::Result<()>
    where
        T: CookieStore,
    {
        let url = request.url();
        let version = request.version();
        let mut headers = request.headers().clone();

        headers
            .entry(ACCEPT)
            .or_insert_with(|| HeaderValue::from_static("*/*"));

        if let Some(cookie) = cookie_jar.cookies(url) {
            headers.insert(COOKIE, cookie);
        }

        // See https://github.com/seanmonstar/reqwest/issues/1030
        // reqwest and hyper add certain headers, but only in the process of
        // sending the request, which we haven't done yet
        if let Some(body) = request.body().and_then(Body::as_bytes) {
            // Added at https://github.com/seanmonstar/reqwest/blob/c4ebb07343/src/blocking/request.rs#L144
            headers
                .entry(CONTENT_LENGTH)
                .or_insert_with(|| body.len().into());
        }
        if let Some(host) = request.url().host_str() {
            // FIXME: in case of HTTP/2 we probably don't send this. But we probably
            // do send the :authority pseudo-header, and without --http-version we don't
            // even know if we're going to use HTTP/2 yet.
            headers.entry(HOST).or_insert_with(|| {
                // Added at https://github.com/hyperium/hyper-util/blob/53aadac50d/src/client/legacy/client.rs#L278
                if test_mode() {
                    HeaderValue::from_str("http.mock")
                } else if let Some(port) = request.url().port() {
                    HeaderValue::from_str(&format!("{host}:{port}"))
                } else {
                    HeaderValue::from_str(host)
                }
                .expect("hostname should already be validated/parsed")
            });
        }

        self.get_header_formatter().print_request_headers(
            request.method(),
            request.url(),
            version,
            &headers,
        )?;

        self.buffer.print("\n")?;
        self.buffer.flush()?;
        Ok(())
    }

    pub fn print_response_headers(&mut self, response: &Response) -> io::Result<()> {
        self.get_header_formatter().print_response_headers(
            response.version(),
            response.status(),
            &reason_phrase(response),
            response.headers(),
        )?;

        self.buffer.print("\n")?;
        self.buffer.flush()?;
        Ok(())
    }

    pub fn print_request_body(&mut self, request: &mut Request) -> anyhow::Result<()> {
        let content_type = get_content_type(request.headers());
        if let Some(body) = request.body_mut() {
            let body = body.buffer()?;
            if body.contains(&b'\0') {
                self.buffer.print(BINARY_SUPPRESSOR)?;
            } else {
                self.print_body_text(content_type, &String::from_utf8_lossy(body))?;
                self.buffer.print("\n")?;
            }
            // Breathing room between request and response
            self.buffer.print("\n")?;
            self.buffer.flush()?;
        }
        Ok(())
    }

    pub fn print_response_body(
        &mut self,
        response: &mut Response,
        encoding: Option<&'static Encoding>,
        mime: Option<&str>,
    ) -> anyhow::Result<()> {
        let starting_time = Instant::now();
        let url = response.url().clone();
        let content_type =
            mime.map_or_else(|| get_content_type(response.headers()), ContentType::from);
        let encoding = encoding.or_else(|| get_charset(response));
        let compression_type = get_compression_type(response.headers());
        let mut body = decompress(response, compression_type);

        // Automatically activate stream mode when it hasn't been set by the user and the content type is stream
        let stream = self.stream.unwrap_or(content_type.is_stream());

        if !self.buffer.is_terminal() {
            if (self.color || self.format_json || self.format_xml) && content_type.is_text() {
                // The user explicitly asked for formatting even though this is
                // going into a file, and the response is at least supposed to be
                // text, so decode it

                // TODO: HTTPie re-encodes output in the original encoding, we don't
                // encoding_rs::Encoder::encode_from_utf8_to_vec_without_replacement()
                // and guess_encoding() may help, but it'll require refactoring

                // The current design is a bit unfortunate because there's no way to
                // force UTF-8 output without coloring or formatting
                // Unconditionally decoding is not an option because the body
                // might not be text at all
                if stream {
                    self.print_body_stream(
                        content_type,
                        &mut decode_stream(&mut body, encoding, &url)?,
                    )?;
                } else {
                    let mut buf = Vec::new();
                    body.read_to_end(&mut buf)?;
                    let text = decode_blob_unconditional(&buf, encoding, &url);
                    self.print_body_text(content_type, &text)?;
                }
            } else if stream {
                copy_largebuf(&mut body, &mut self.buffer, true)?;
            } else {
                let mut buf = Vec::new();
                body.read_to_end(&mut buf)?;
                self.buffer.write_all(&buf)?;
            }
        } else if stream {
            match self
                .print_body_stream(content_type, &mut decode_stream(&mut body, encoding, &url)?)
            {
                Ok(_) => {
                    self.buffer.print("\n")?;
                }
                Err(err) if err.get_ref().is_some_and(|err| err.is::<FoundBinaryData>()) => {
                    self.buffer.print(BINARY_SUPPRESSOR)?;
                }
                Err(err) => return Err(err.into()),
            }
        } else {
            let mut buf = Vec::new();
            body.read_to_end(&mut buf)?;
            match decode_blob(&buf, encoding, &url) {
                None => {
                    self.buffer.print(BINARY_SUPPRESSOR)?;
                }
                Some(text) => {
                    self.print_body_text(content_type, &text)?;
                    self.buffer.print("\n")?;
                }
            };
        }
        self.buffer.flush()?;
        drop(body); // silence the borrow checker
        response.meta_mut().content_download_duration = Some(starting_time.elapsed());
        Ok(())
    }

    pub fn print_response_meta(&mut self, response: &Response) -> anyhow::Result<()> {
        let meta = response.meta();
        let mut total_elapsed_time = meta.request_duration.as_secs_f64();
        if let Some(content_download_duration) = meta.content_download_duration {
            total_elapsed_time += content_download_duration.as_secs_f64();
        }
        self.buffer
            .print(&format!("Elapsed time: {total_elapsed_time:.5}s\n"))?;

        if let Some(remote_addr) = response.remote_addr() {
            self.buffer
                .print(&format!("Remote address: {remote_addr:?}\n"))?;
        }

        self.buffer.print("\n")?;
        Ok(())
    }
}

enum ContentType {
    Json,
    Html,
    Xml,
    JavaScript,
    Css,
    Text,
    UrlencodedForm,
    Multipart,
    EventStream,
    Unknown,
}

impl ContentType {
    fn is_text(&self) -> bool {
        match self {
            ContentType::Unknown | ContentType::UrlencodedForm | ContentType::Multipart => false,
            ContentType::Json
            | ContentType::Html
            | ContentType::Xml
            | ContentType::JavaScript
            | ContentType::Css
            | ContentType::Text
            | ContentType::EventStream => true,
        }
    }
    fn is_stream(&self) -> bool {
        match self {
            ContentType::EventStream => true,
            ContentType::Json
            | ContentType::Html
            | ContentType::Xml
            | ContentType::JavaScript
            | ContentType::Css
            | ContentType::Text
            | ContentType::UrlencodedForm
            | ContentType::Multipart
            | ContentType::Unknown => false,
        }
    }
}

impl From<&str> for ContentType {
    fn from(content_type: &str) -> Self {
        if content_type.contains("json") {
            ContentType::Json
        } else if content_type.contains("xml") {
            ContentType::Xml
        } else if content_type.contains("html") {
            ContentType::Html
        } else if content_type.contains("multipart") {
            ContentType::Multipart
        } else if content_type.contains("x-www-form-urlencoded") {
            ContentType::UrlencodedForm
        } else if content_type.contains("javascript") {
            ContentType::JavaScript
        } else if content_type.contains("css") {
            ContentType::Css
        } else if content_type.contains("event-stream") {
            ContentType::EventStream
        } else if content_type.contains("text") {
            // We later check if this one's JSON
            // HTTPie checks for "json", "javascript" and "text" in one place:
            // https://github.com/httpie/httpie/blob/a32ad344dd/httpie/output/formatters/json.py#L14
            // We have it more spread out but it behaves more or less the same
            ContentType::Text
        } else {
            ContentType::Unknown
        }
    }
}

fn get_content_type(headers: &HeaderMap) -> ContentType {
    headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map_or(ContentType::Unknown, ContentType::from)
}

fn valid_json(text: &str) -> bool {
    serde_json::from_str::<serde::de::IgnoredAny>(text).is_ok()
}

/// Decode a response, using BOM sniffing or chardet if the encoding is unknown.
///
/// This is different from [`Response::text`], which assumes UTF-8 as a fallback.
///
/// Returns `None` if the decoded text would contain null codepoints (i.e., is binary).
fn decode_blob<'a>(
    raw: &'a [u8],
    encoding: Option<&'static Encoding>,
    url: &Url,
) -> Option<Cow<'a, str>> {
    let encoding = encoding.unwrap_or_else(|| detect_encoding(raw, true, url));
    // If the encoding is ASCII-compatible then a null byte corresponds to a
    // null codepoint and vice versa, so we can check for them before decoding.
    // For a 11MB binary file this saves 100ms, that's worth doing.
    // UTF-16 is not ASCII-compatible: all ASCII characters are padded with a
    // null byte, so finding a null byte doesn't mean anything.
    if encoding.is_ascii_compatible() && raw.contains(&0) {
        return None;
    }
    // Don't allow the BOM to override the encoding. But do remove it if
    // it matches the encoding.
    let text = encoding.decode_with_bom_removal(raw).0;
    if !encoding.is_ascii_compatible() && text.contains('\0') {
        None
    } else {
        Some(text)
    }
}

/// Like [`decode_blob`], but without binary detection.
fn decode_blob_unconditional<'a>(
    raw: &'a [u8],
    encoding: Option<&'static Encoding>,
    url: &Url,
) -> Cow<'a, str> {
    let encoding = encoding.unwrap_or_else(|| detect_encoding(raw, true, url));
    encoding.decode_with_bom_removal(raw).0
}

/// Decode a streaming response in a way that matches [`decode_blob`].
///
/// As-is this should do a lossy decode with replacement characters, so the
/// output is valid UTF-8, but a differently configured DecodeReaderBytes can
/// produce invalid UTF-8.
fn decode_stream<'a>(
    stream: &'a mut impl Read,
    encoding: Option<&'static Encoding>,
    url: &Url,
) -> io::Result<impl Read + 'a> {
    // 16 KiB is the largest initial read I could achieve.
    // That was with a HTTP/2 miniserve running on Linux.
    // I think this is a buffer size for hyper, it could change. But it seems
    // large enough for a best-effort attempt.
    // (16 is otherwise used because 0 seems dangerous, but it shouldn't matter.)
    let capacity = if encoding.is_some() { 16 } else { 16 * 1024 };
    let mut reader = BufReader::with_capacity(capacity, stream);
    let encoding = match encoding {
        Some(encoding) => encoding,
        None => {
            // We need to guess the encoding.
            // The more data we have the better our guess, but we can't just wait
            // for all of it to arrive. The user explicitly asked us to hurry.
            // HTTPie solves this by detecting the encoding separately for each line,
            // but that's silly, and we don't necessarily go linewise.
            // We'll just hope we get enough data in the very first read.
            let peek = reader.fill_buf()?;
            detect_encoding(peek, false, url)
        }
    };
    // We could set .utf8_passthru(true) to not sanitize invalid UTF-8. It would
    // arrive more faithfully in the terminal.
    // But that has questionable benefit and writing invalid UTF-8 to stdout
    // causes an error on Windows (because the console is UTF-16).
    let reader = DecodeReaderBytesBuilder::new()
        .encoding(Some(encoding))
        .build(reader);
    Ok(reader)
}

fn detect_encoding(mut bytes: &[u8], mut complete: bool, url: &Url) -> &'static Encoding {
    // chardetng doesn't seem to take BOMs into account, so check those manually.
    // We trust them unconditionally. (Should we?)
    if bytes.starts_with(b"\xEF\xBB\xBF") {
        return encoding_rs::UTF_8;
    } else if bytes.starts_with(b"\xFF\xFE") {
        return encoding_rs::UTF_16LE;
    } else if bytes.starts_with(b"\xFE\xFF") {
        return encoding_rs::UTF_16BE;
    }

    // 64 KiB takes 2-5 ms to check on my machine. So even on slower machines
    // that should be acceptable.
    // If we check the full document we can easily spend most of our runtime
    // inside chardetng. That's especially problematic because we usually get
    // here for binary files, which we won't even end up showing.
    const CHARDET_PEEK_SIZE: usize = 64 * 1024;
    if bytes.len() > CHARDET_PEEK_SIZE {
        bytes = &bytes[..CHARDET_PEEK_SIZE];
        complete = false;
    }

    // HTTPie uses https://pypi.org/project/charset-normalizer/
    // ISO-2022-JP detection was always enabled before chardetng v1, so
    // keep that behavior.
    let mut detector = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Allow);
    detector.feed(bytes, complete);
    let tld = url.domain().and_then(get_tld).map(str::as_bytes);
    // The `allow_utf8` parameter is meant for HTML content:
    // https://hsivonen.fi/utf-8-detection/
    // We always enable it because we're more geared toward APIs than
    // toward plain webpages, and because we don't have a full HTML parser
    // to implement proper UTF-8 detection.
    detector.guess(tld, chardetng::Utf8Detection::Allow)
}

fn get_tld(domain: &str) -> Option<&str> {
    // Fully qualified domain names end with a .
    domain.trim_end_matches('.').rsplit('.').next()
}

/// Get the response's encoding from its Content-Type.
///
/// reqwest doesn't provide an API for this, and we don't want a fixed default.
///
/// See https://github.com/seanmonstar/reqwest/blob/2940740493/src/async_impl/response.rs#L172
fn get_charset(response: &Response) -> Option<&'static Encoding> {
    let content_type = response.headers().get(CONTENT_TYPE)?.to_str().ok()?;
    let mime: Mime = content_type.parse().ok()?;
    let encoding_name = mime.get_param("charset")?.as_str();
    Encoding::for_label(encoding_name.as_bytes())
}

#[cfg(test)]
mod tests {
    use crate::utils::random_string;
    use crate::{buffer::Buffer, cli::Cli, vec_of_strings};

    use super::*;

    fn run_cmd(args: impl IntoIterator<Item = String>, is_stdout_tty: bool) -> Printer {
        let args = Cli::try_parse_from(args).unwrap();
        let theme = args.style.unwrap_or_default();
        let buffer = Buffer::new(args.download, args.output.as_deref(), is_stdout_tty).unwrap();
        let pretty = args.pretty.unwrap_or_else(|| buffer.guess_pretty());
        Printer::new(pretty, theme, false, buffer, FormatOptions::default())
    }

    fn temp_path() -> String {
        let mut dir = std::env::temp_dir();
        let filename = random_string();
        dir.push(filename);
        dir.to_str().unwrap().to_owned()
    }

    #[test]
    fn terminal_mode() {
        let p = run_cmd(vec_of_strings!["xh", "httpbin.org/get"], true);
        assert_eq!(p.color, true);
        assert!(p.buffer.is_stdout());
    }

    #[test]
    fn redirect_mode() {
        let p = run_cmd(vec_of_strings!["xh", "httpbin.org/get"], false);
        assert_eq!(p.color, false);
        assert!(p.buffer.is_redirect());
    }

    #[test]
    fn terminal_mode_with_output_file() {
        let output = temp_path();
        let p = run_cmd(vec_of_strings!["xh", "httpbin.org/get", "-o", output], true);
        assert_eq!(p.color, false);
        assert!(p.buffer.is_file());
    }

    #[test]
    fn redirect_mode_with_output_file() {
        let output = temp_path();
        let p = run_cmd(
            vec_of_strings!["xh", "httpbin.org/get", "-o", output],
            false,
        );
        assert_eq!(p.color, false);
        assert!(p.buffer.is_file());
    }

    #[test]
    fn terminal_mode_download() {
        let p = run_cmd(vec_of_strings!["xh", "httpbin.org/get", "-d"], true);
        assert_eq!(p.color, true);
        assert!(p.buffer.is_stderr());
    }

    #[test]
    fn redirect_mode_download() {
        let p = run_cmd(vec_of_strings!["xh", "httpbin.org/get", "-d"], false);
        assert_eq!(p.color, true);
        assert!(p.buffer.is_stderr());
    }

    #[test]
    fn terminal_mode_download_with_output_file() {
        let output = temp_path();
        let p = run_cmd(
            vec_of_strings!["xh", "httpbin.org/get", "-d", "-o", output],
            true,
        );
        assert_eq!(p.color, true);
        assert!(p.buffer.is_stderr());
    }

    #[test]
    fn redirect_mode_download_with_output_file() {
        let output = temp_path();
        let p = run_cmd(
            vec_of_strings!["xh", "httpbin.org/get", "-d", "-o", output],
            false,
        );
        assert_eq!(p.color, true);
        assert!(p.buffer.is_stderr());
    }

    // The binary-detection sentinel is rendered through its `Display` impl
    // wherever its message reaches the user. Formatting must produce the
    // explanatory text, never an empty (or whitespace-only) string.
    #[test]
    fn binary_marker_message_is_descriptive_87694cf5() {
        let rendered = format!("{}", FoundBinaryData);
        assert!(
            !rendered.trim().is_empty(),
            "binary detection message rendered blank: {rendered:?}"
        );
        assert!(
            rendered.contains("binary data not shown"),
            "unexpected binary detection message: {rendered:?}"
        );
        assert!(
            rendered.contains("terminal"),
            "binary detection message should say where the data was suppressed: {rendered:?}"
        );

        // The printer wraps the sentinel in an io::Error, so the message has to
        // survive that wrapper as well (that is the string an error report shows).
        let wrapped = io::Error::new(io::ErrorKind::InvalidData, FoundBinaryData);
        let message = wrapped.to_string();
        assert!(
            !message.trim().is_empty(),
            "wrapped binary detection message rendered blank: {message:?}"
        );
        assert!(
            message.contains("binary data not shown"),
            "unexpected wrapped binary detection message: {message:?}"
        );
    }

    // End-to-end through the streaming path that actually raises the sentinel:
    // a body containing a null byte must be reported with a non-blank,
    // descriptive message instead of silently blanking out.
    #[test]
    fn binary_guard_reports_non_blank_message_87694cf5() {
        let mut input: &[u8] = b"hello\0world";
        let mut guard = BinaryGuard::new(&mut input, true);
        let err = guard
            .read_lines()
            .expect_err("a null byte should be reported as binary data");
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);

        let inner = err
            .get_ref()
            .expect("the io::Error should carry the binary-detection sentinel");
        assert!(inner.is::<FoundBinaryData>());

        let message = inner.to_string();
        assert!(
            !message.trim().is_empty(),
            "binary detection reason rendered blank: {message:?}"
        );
        assert!(
            message.contains("binary data not shown"),
            "unexpected binary detection reason: {message:?}"
        );
    }
}

#[cfg(test)]
mod read_lines_retry_f47b797e {
    use std::io::{self, Read};

    use super::BinaryGuard;

    /// One scripted response from the fake underlying reader.
    enum Step {
        /// The reader reports EINTR, as a real pipe can while a signal arrives.
        Interrupted,
        /// The reader hands back these bytes.
        Data(&'static [u8]),
        /// End of stream.
        Eof,
    }

    struct ScriptedReader {
        steps: Vec<Step>,
        calls: usize,
    }

    impl ScriptedReader {
        fn new(steps: Vec<Step>) -> Self {
            Self { steps, calls: 0 }
        }
    }

    impl Read for ScriptedReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.calls += 1;
            // Pop from the front; Vec::remove(0) keeps this dependency-free.
            let step = if self.steps.is_empty() {
                Step::Eof
            } else {
                self.steps.remove(0)
            };
            match step {
                Step::Interrupted => Err(io::Error::from(io::ErrorKind::Interrupted)),
                Step::Data(data) => {
                    assert!(buf.len() >= data.len(), "test buffer too small");
                    buf[..data.len()].copy_from_slice(data);
                    Ok(data.len())
                }
                Step::Eof => Ok(0),
            }
        }
    }

    /// Drain every complete line that `read_lines` yields.
    ///
    /// Returns the concatenated output, the first error (if any), and how many
    /// times the underlying reader was polled.
    fn drain(reader: &mut ScriptedReader, checked: bool) -> (Vec<u8>, Option<io::Error>, usize) {
        let mut collected = Vec::new();
        let mut error = None;
        {
            let mut guard = BinaryGuard::new(reader, checked);
            loop {
                match guard.read_lines() {
                    Ok(Some(line)) => collected.extend_from_slice(line),
                    Ok(None) => break,
                    Err(e) => {
                        error = Some(e);
                        break;
                    }
                }
            }
        }
        (collected, error, reader.calls)
    }

    #[test]
    fn interrupted_reads_are_retried_f47b797e() {
        let mut reader = ScriptedReader::new(vec![
            Step::Interrupted,
            Step::Interrupted,
            Step::Data(b"alpha\nbeta\n"),
            Step::Eof,
        ]);
        let (output, error, calls) = drain(&mut reader, false);

        // The interruptions must be transparent: full output, no error.
        assert!(
            error.is_none(),
            "an interrupted read must not surface as an error, got {:?}",
            error
        );
        assert_eq!(output, b"alpha\nbeta\n");
        // Two interruptions plus one data read plus one EOF read: the reader
        // must have been polled again after each interruption.
        assert_eq!(calls, 4);
    }

    #[test]
    fn interrupted_reads_between_lines_are_retried_f47b797e() {
        let mut reader = ScriptedReader::new(vec![
            Step::Interrupted,
            Step::Data(b"alpha\n"),
            Step::Interrupted,
            Step::Data(b"beta\n"),
            Step::Eof,
        ]);
        let (output, error, calls) = drain(&mut reader, true);

        assert!(
            error.is_none(),
            "an interrupted read must not surface as an error, got {:?}",
            error
        );
        assert_eq!(output, b"alpha\nbeta\n");
        assert_eq!(calls, 5);
    }

    #[test]
    fn uninterrupted_reads_are_unaffected_f47b797e() {
        // Control case: with no interruptions the output is identical and the
        // reader is polled exactly twice (data, then EOF).
        let mut reader = ScriptedReader::new(vec![Step::Data(b"alpha\nbeta\n"), Step::Eof]);
        let (output, error, calls) = drain(&mut reader, false);

        assert!(error.is_none(), "unexpected error: {:?}", error);
        assert_eq!(output, b"alpha\nbeta\n");
        assert_eq!(calls, 2);
    }
}

/// Tests for the retry policy of `BinaryGuard::read_lines`: only
/// `ErrorKind::Interrupted` may be retried, every other I/O error has to be
/// handed back to the caller.
#[cfg(test)]
mod binary_guard_cc76ff1c {
    use super::*;

    /// A reader with a scripted sequence of read results, returning EOF once the
    /// script runs out.
    ///
    /// The finite script matters: it guarantees that even a caller which
    /// wrongly retries *every* error (instead of only `Interrupted`) reaches
    /// EOF and terminates, so the test can assert on the returned value instead
    /// of having to rely on timeouts.
    struct ScriptedReader {
        script: Vec<io::Result<Vec<u8>>>,
        position: usize,
        reads: usize,
    }

    impl ScriptedReader {
        fn new(script: Vec<io::Result<Vec<u8>>>) -> Self {
            Self {
                script,
                position: 0,
                reads: 0,
            }
        }
    }

    impl Read for ScriptedReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.reads += 1;
            let step = self
                .script
                .get(self.position)
                .map(|step| match step {
                    Ok(data) => Ok(data.clone()),
                    Err(e) => Err(io::Error::new(e.kind(), e.to_string())),
                })
                .unwrap_or_else(|| Ok(Vec::new())); // EOF
            self.position += 1;
            let data = step?;
            let n = data.len().min(buf.len());
            buf[..n].copy_from_slice(&data[..n]);
            Ok(n)
        }
    }

    #[test]
    fn read_lines_propagates_permission_denied_cc76ff1c() {
        // The reader fails mid-line with a non-Interrupted error. That error is
        // not recoverable, so `read_lines` must return it immediately; if it is
        // wrongly treated as an interrupt the read is retried and the reader is
        // exhausted, so the caller sees EOF (and the partially read data) as if
        // the response had simply ended.
        let mut reader = ScriptedReader::new(vec![
            Ok(b"partial line".to_vec()),
            Err(io::Error::from(io::ErrorKind::PermissionDenied)),
            Err(io::Error::from(io::ErrorKind::PermissionDenied)),
        ]);
        let mut guard = BinaryGuard::new(&mut reader, false);
        let err = guard
            .read_lines()
            .expect_err("a non-Interrupted read error must be returned to the caller");
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(reader.reads, 2, "the failing read must not be retried");
    }

    #[test]
    fn read_lines_retries_after_interrupted_cc76ff1c() {
        // `Interrupted` is not a real failure: the read is retried and the line
        // is delivered once the reader makes progress again.
        let mut reader = ScriptedReader::new(vec![
            Err(io::Error::from(io::ErrorKind::Interrupted)),
            Err(io::Error::from(io::ErrorKind::Interrupted)),
            Ok(b"hello\nworld".to_vec()),
            Ok(b"!\n".to_vec()),
        ]);
        let mut guard = BinaryGuard::new(&mut reader, false);
        let line = guard.read_lines().unwrap().expect("a complete line");
        assert_eq!(line, b"hello\n");
        assert_eq!(reader.reads, 3);
    }
}

/// Tests for `BinaryGuard::read_lines`'s handling of interrupted reads: a
/// signal that interrupts the underlying read must not surface as an error to
/// the streaming caller, it must be retried so the stream keeps going.
#[cfg(test)]
mod binary_guard_6147a065 {
    use std::io::{self, Read};

    use super::BinaryGuard;

    /// A reader that replays a scripted sequence of results, then reports EOF.
    ///
    /// Only errors of kind `Interrupted` are scripted: any other error would
    /// leave the retry loop spinning if the retry condition were broken, which
    /// would hang the test instead of failing it.
    struct ScriptedReader {
        script: std::vec::IntoIter<io::Result<Vec<u8>>>,
    }

    impl ScriptedReader {
        fn new(script: Vec<io::Result<&'static [u8]>>) -> Self {
            let script = script
                .into_iter()
                .map(|item| item.map(<[u8]>::to_vec))
                .collect::<Vec<_>>();
            Self {
                script: script.into_iter(),
            }
        }
    }

    impl Read for ScriptedReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            match self.script.next() {
                Some(Ok(chunk)) => {
                    let n = chunk.len().min(buf.len());
                    buf[..n].copy_from_slice(&chunk[..n]);
                    Ok(n)
                }
                Some(Err(e)) => Err(e),
                None => Ok(0),
            }
        }
    }

    fn interrupted() -> io::Error {
        io::Error::from(io::ErrorKind::Interrupted)
    }

    /// A single line preceded by an interrupted read is still delivered as that
    /// line, not as an `Interrupted` error.
    #[test]
    fn interrupted_read_then_single_line_6147a065() {
        let mut reader = ScriptedReader::new(vec![Err(interrupted()), Ok(b"only\n")]);
        let mut guard = BinaryGuard::new(&mut reader, true);

        let lines = guard
            .read_lines()
            .expect("an interrupted read must be retried, not reported")
            .expect("the stream has content");
        assert_eq!(lines, b"only\n");
        assert_eq!(guard.read_lines().unwrap(), None);
    }

    /// Several complete lines come back whole and in order even when the read
    /// after the first line is interrupted, followed by clean end-of-stream.
    #[test]
    fn interrupted_read_then_multiple_lines_6147a065() {
        let mut reader = ScriptedReader::new(vec![
            Ok(b"first\n"),
            Err(interrupted()),
            Ok(b"second\nthird\n"),
        ]);
        let mut guard = BinaryGuard::new(&mut reader, true);

        let lines = guard
            .read_lines()
            .expect("the stream has content")
            .expect("the stream has content");
        assert_eq!(lines, b"first\n");

        let lines = guard
            .read_lines()
            .expect("an interrupted read must be retried, not reported")
            .expect("the stream has more content");
        assert_eq!(lines, b"second\nthird\n");
        assert_eq!(guard.read_lines().unwrap(), None);
    }

    /// An interrupted read in the middle of a line does not split or drop it.
    #[test]
    fn interrupted_read_splits_no_line_6147a065() {
        let mut reader =
            ScriptedReader::new(vec![Ok(b"fir"), Err(interrupted()), Ok(b"st\nsecond\n")]);
        let mut guard = BinaryGuard::new(&mut reader, true);

        let lines = guard
            .read_lines()
            .expect("an interrupted read must be retried, not reported")
            .expect("the stream has content");
        assert_eq!(lines, b"first\nsecond\n");
        assert_eq!(guard.read_lines().unwrap(), None);
    }

    /// Retrying past an interruption still reaches the binary guard: a NUL byte
    /// is reported as invalid data rather than shown as text.
    #[test]
    fn interrupted_read_then_binary_guard_fires_6147a065() {
        let mut reader = ScriptedReader::new(vec![Err(interrupted()), Ok(b"ok\n\x00bad\n")]);
        let mut guard = BinaryGuard::new(&mut reader, true);

        let err = guard
            .read_lines()
            .expect_err("a NUL byte must stop the stream instead of being shown");
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert!(err.to_string().contains("binary"));
    }
}

#[cfg(test)]
mod binary_guard_df31161d {
    use super::*;

    /// Drain a `BinaryGuard` the way `Printer::print_stream` and the other
    /// streaming printers do, but with a hard call budget: a guard that never
    /// reports EOF (or that keeps handing out the same bytes) makes the
    /// assertion fail instead of hanging the test suite.
    fn drain(guard: &mut BinaryGuard<'_, impl Read>, max_calls: usize) -> (Vec<u8>, bool) {
        let mut out = Vec::new();
        for _ in 0..max_calls {
            match guard
                .read_lines()
                .expect("read_lines must not fail on text")
            {
                Some(lines) => out.extend_from_slice(lines),
                None => return (out, true),
            }
        }
        (out, false)
    }

    #[test]
    fn multiline_text_body_is_streamed_exactly_once_df31161d() {
        let input: &[u8] = b"alpha\nbeta\n\ngamma\n";
        let mut reader = input;
        let mut guard = BinaryGuard::new(&mut reader, true);

        let (out, saw_eof) = drain(&mut guard, 32);

        assert!(
            saw_eof,
            "read_lines must report EOF once the whole body has been consumed"
        );
        assert_eq!(
            out, input,
            "every line (including the blank one) must be streamed exactly once, in order"
        );
    }

    #[test]
    fn text_body_without_trailing_newline_is_streamed_exactly_once_df31161d() {
        let input: &[u8] = b"one\ntwo\nthree";
        let mut reader = input;
        let mut guard = BinaryGuard::new(&mut reader, true);

        let (out, saw_eof) = drain(&mut guard, 32);

        assert!(
            saw_eof,
            "read_lines must report EOF after the final partial line"
        );
        assert_eq!(out, input, "the final line must be streamed exactly once");
    }
}

/// Tests for line splitting and cursor advancement in `BinaryGuard::read_lines`.
#[cfg(test)]
mod binary_guard_2a49960d {
    use super::*;

    /// Read at most `max` lines (and stop at the first end-of-input), so a broken
    /// cursor that makes `read_lines` repeat a line forever fails an assertion
    /// instead of hanging the test.
    fn read_at_most<T: Read>(guard: &mut BinaryGuard<'_, T>, max: usize) -> Vec<Vec<u8>> {
        let mut lines = Vec::new();
        for _ in 0..max {
            match guard.read_lines().expect("read_lines failed") {
                Some(line) => lines.push(line.to_vec()),
                None => break,
            }
        }
        lines
    }

    #[test]
    fn read_lines_returns_each_line_once_2a49960d() {
        let mut data: &[u8] = b"alpha\nbeta\ngamma\n";
        let mut guard = BinaryGuard::new(&mut data, false);

        // A single call returns everything up to the last newline it saw, and
        // unchanged.
        assert_eq!(
            read_at_most(&mut guard, 8),
            vec![b"alpha\nbeta\ngamma\n".to_vec()]
        );
        // The next read reports end-of-input instead of repeating a line.
        assert!(guard.read_lines().unwrap().is_none());
    }

    #[test]
    fn read_lines_advances_cursor_past_consumed_bytes_2a49960d() {
        let mut data: &[u8] = b"one\ntwo\n";
        let mut guard = BinaryGuard::new(&mut data, false);

        assert_eq!(read_at_most(&mut guard, 8), vec![b"one\ntwo\n".to_vec()]);
        // Every byte of the input was consumed from the underlying reader, and the
        // cursor stays at the end instead of regressing into already-read bytes.
        assert!(
            guard.reader.get_ref().is_empty(),
            "reader should be fully consumed after reading all lines"
        );
        assert!(guard.read_lines().unwrap().is_none());
        assert!(guard.read_lines().unwrap().is_none());
    }

    #[test]
    fn read_lines_single_byte_line_2a49960d() {
        let mut data: &[u8] = b"x\n";
        let mut guard = BinaryGuard::new(&mut data, false);

        assert_eq!(read_at_most(&mut guard, 8), vec![b"x\n".to_vec()]);
        assert!(guard.read_lines().unwrap().is_none());
    }

    #[test]
    fn read_lines_without_trailing_newline_2a49960d() {
        let mut data: &[u8] = b"only";
        let mut guard = BinaryGuard::new(&mut data, false);

        assert_eq!(read_at_most(&mut guard, 8), vec![b"only".to_vec()]);
        assert!(guard.read_lines().unwrap().is_none());
    }

    #[test]
    fn read_lines_empty_input_2a49960d() {
        let mut data: &[u8] = b"";
        let mut guard = BinaryGuard::new(&mut data, false);

        assert!(read_at_most(&mut guard, 8).is_empty());
        assert!(guard.read_lines().unwrap().is_none());
    }

    #[test]
    fn read_lines_long_line_is_returned_whole_2a49960d() {
        let long_line = vec![b'a'; 96];
        let mut input = long_line;
        input.push(b'\n');
        let mut data: &[u8] = &input;
        let mut guard = BinaryGuard::new(&mut data, false);

        assert_eq!(read_at_most(&mut guard, 8), vec![input.clone()]);
        assert!(guard.read_lines().unwrap().is_none());
    }

    #[test]
    fn read_lines_final_line_without_newline_2a49960d() {
        let mut data: &[u8] = b"line1\nlast";
        let mut guard = BinaryGuard::new(&mut data, false);

        assert_eq!(
            read_at_most(&mut guard, 8),
            vec![b"line1\n".to_vec(), b"last".to_vec()]
        );
        assert!(guard.read_lines().unwrap().is_none());
    }

    /// A reader that hands out its data in chunks, the way a slow network stream
    /// delivers an HTTP body.
    struct ChunkedReader<'a> {
        chunks: &'a [&'a [u8]],
        next: usize,
    }

    impl Read for ChunkedReader<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            match self.chunks.get(self.next) {
                Some(chunk) => {
                    assert!(chunk.len() <= buf.len());
                    self.next += 1;
                    buf[..chunk.len()].copy_from_slice(chunk);
                    Ok(chunk.len())
                }
                None => Ok(0),
            }
        }
    }

    #[test]
    fn read_lines_streams_chunks_without_repeating_data_2a49960d() {
        let input: &[u8] = b"alpha\nbeta\ngamma\n";
        let chunks: [&[u8]; 3] = [&input[..3], &input[3..8], &input[8..]];
        let mut reader = ChunkedReader {
            chunks: &chunks,
            next: 0,
        };
        let mut guard = BinaryGuard::new(&mut reader, false);

        // Concatenating the returned chunks must reproduce the input exactly: no
        // bytes dropped, duplicated or reordered, even across read boundaries.
        let mut received = Vec::new();
        for _ in 0..8 {
            match guard.read_lines().unwrap() {
                Some(line) => received.extend_from_slice(line),
                None => break,
            }
        }
        assert_eq!(received, input);
        assert!(guard.read_lines().unwrap().is_none());
    }
}

/// Tests for the `ContentType::Html` arm of `Printer::print_body_text`.
///
/// With coloring enabled, an HTML body goes through the syntax highlighter,
/// so the printed bytes carry ANSI escape sequences (and, once stripped, the
/// body verbatim). Without the `Html` arm the body would instead take the
/// generic `self.buffer.print(body)` path and come out completely unstyled,
/// byte for byte identical to what the plain-text path emits.
#[cfg(test)]
mod print_body_text_306b8b52 {
    use std::fs;

    use super::*;

    /// Strip SGR escape sequences ("\x1b[...m") from `s`.
    fn strip_ansi(s: &str) -> String {
        let mut out = String::new();
        let mut chars = s.chars();
        while let Some(c) = chars.next() {
            if c == '\u{1b}' {
                for c in chars.by_ref() {
                    if c == 'm' {
                        break;
                    }
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    /// Run `f` on a color-enabled `Printer` that writes to a scratch file, and
    /// return everything it printed.
    fn colored_output(f: impl FnOnce(&mut Printer)) -> String {
        let mut path = std::env::temp_dir();
        path.push(crate::utils::random_string());

        let buffer = Buffer::new(false, Some(path.as_path()), false).unwrap();
        let mut printer = Printer::new(
            Pretty::All,
            Theme::Auto,
            None,
            buffer,
            FormatOptions::default(),
        );
        assert!(printer.color, "this test needs the colorful printer path");

        f(&mut printer);
        printer.buffer.flush().unwrap();
        drop(printer);

        let output = fs::read(&path).unwrap();
        fs::remove_file(&path).unwrap();
        String::from_utf8(output).unwrap()
    }

    fn print_as(content_type: ContentType, body: &'static str) -> String {
        colored_output(|printer| printer.print_body_text(content_type, body).unwrap())
    }

    #[test]
    fn html_body_is_rendered_differently_from_plain_text_306b8b52() {
        let body = "<p>Hello <b>world</b></p>";
        let html = print_as(ContentType::Html, body);
        let text = print_as(ContentType::Text, body);

        assert!(
            html.contains('\u{1b}'),
            "HTML body should be syntax highlighted, got {html:?}"
        );
        assert_ne!(
            html, text,
            "an HTML body must not be printed the same way as plain text"
        );
    }

    #[test]
    fn html_body_text_is_preserved_verbatim_306b8b52() {
        let body = "<p>Hello <b>world</b></p>";
        let html = print_as(ContentType::Html, body);
        let rendered = strip_ansi(&html);

        assert_eq!(rendered, body, "the rendered text itself must not change");
        assert!(
            rendered.contains("Hello world") || rendered.contains("Hello <b>world</b>"),
            "the body content must be present in the output, got {rendered:?}"
        );
    }

    #[test]
    fn html_body_with_entities_and_attributes_306b8b52() {
        let body = "<div class=\"x\">a &amp; b</div>";
        let html = print_as(ContentType::Html, body);
        let text = print_as(ContentType::Text, body);

        assert_eq!(strip_ansi(&html), body);
        assert!(
            html.contains('\u{1b}'),
            "HTML body should be syntax highlighted, got {html:?}"
        );
        assert_ne!(html, text);
    }

    #[test]
    fn plain_text_body_is_printed_verbatim_306b8b52() {
        let body = "<p>Hello <b>world</b></p>";
        let text = print_as(ContentType::Text, body);

        assert_eq!(text, body, "plain text must be printed verbatim");
    }
}

#[cfg(test)]
mod printer_colorized_stream_80472147 {
    use super::*;
    use crate::buffer::Buffer;
    use crate::utils::random_string;

    /// A fresh path inside the temp directory for capturing Printer output.
    fn capture_path() -> std::path::PathBuf {
        let mut path = std::env::temp_dir();
        path.push(format!("xh_colorized_stream_{}", random_string()));
        path
    }

    /// A Printer whose buffer writes to `path` and whose color mode is enabled,
    /// which is the configuration that exercises the colorized code path.
    fn colorized_printer(path: &std::path::Path) -> Printer {
        let buffer = Buffer::new(false, Some(path), true).unwrap();
        let printer = Printer::new(
            Pretty::All,
            Theme::default(),
            Option::<bool>::None,
            buffer,
            FormatOptions::default(),
        );
        assert!(printer.color, "this test requires the colorized code path");
        printer
    }

    /// Strip ANSI CSI escape sequences so the visible text of a capture can be
    /// compared without depending on the exact color codes that were used.
    fn visible_text(written: &[u8]) -> String {
        let mut visible = Vec::new();
        let mut bytes = written.iter().copied();
        while let Some(byte) = bytes.next() {
            if byte == 0x1b {
                match bytes.next() {
                    Some(b'[') => {
                        for code in bytes.by_ref() {
                            if code.is_ascii_alphabetic() {
                                break;
                            }
                        }
                    }
                    Some(next) => visible.extend_from_slice(&[0x1b, next]),
                    None => visible.push(0x1b),
                }
            } else {
                visible.push(byte);
            }
        }
        String::from_utf8_lossy(&visible).into_owned()
    }

    #[test]
    fn print_colorized_stream_writes_colored_output_80472147() {
        let path = capture_path();
        let input = "{\"name\": \"xh\"}\n";
        {
            let mut printer = colorized_printer(&path);
            let mut stream = input.as_bytes();
            printer
                .print_colorized_stream(&mut stream, "json")
                .expect("colorized streaming should succeed");
            printer.buffer.flush().unwrap();
        }

        let written = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let text = String::from_utf8_lossy(&written);

        assert!(
            !written.is_empty(),
            "print_colorized_stream wrote nothing to the stream"
        );
        assert_eq!(
            visible_text(&written),
            input,
            "streamed output does not contain the input text: {text:?}"
        );
        assert!(
            written.windows(2).any(|bytes| bytes == b"\x1b["),
            "streamed output contains no ANSI color escape: {text:?}"
        );
    }

    #[test]
    fn print_colorized_stream_writes_nothing_for_empty_input_80472147() {
        let path = capture_path();
        {
            let mut printer = colorized_printer(&path);
            let mut stream: &[u8] = b"";
            printer
                .print_colorized_stream(&mut stream, "json")
                .expect("colorized streaming of empty input should succeed");
            printer.buffer.flush().unwrap();
        }

        let written = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(
            visible_text(&written).is_empty(),
            "empty input should produce no visible output, got: {written:?}"
        );
    }
}

/// Streaming bodies that get syntax highlighted must be tokenized one line at a
/// time: feeding the highlighter a fragment per byte throws away every color.
#[cfg(test)]
mod stream_colors_7e0f7ad1 {
    use crate::cli::{FormatOptions, Pretty, Theme};

    use super::*;

    /// Run `payload` through `Printer::print_colorized_stream` and return the
    /// exact bytes it wrote out.
    fn highlight_stream(payload: &str, syntax: &'static str) -> String {
        let mut path = std::env::temp_dir();
        path.push(crate::utils::random_string());
        let path = path.to_str().unwrap().to_owned();
        let file = std::fs::File::create(&path).unwrap();
        let mut printer = Printer::new(
            Pretty::Colors,
            Theme::default(),
            false,
            Buffer::file(file),
            FormatOptions::default(),
        );
        let mut reader = payload.as_bytes();
        printer.print_colorized_stream(&mut reader, syntax).unwrap();
        printer.buffer.flush().unwrap();
        drop(printer);
        let output = String::from_utf8(std::fs::read(&path).unwrap()).unwrap();
        std::fs::remove_file(&path).ok();
        output
    }

    /// Drop every ANSI escape sequence to get back the plain text.
    fn strip_ansi(text: &str) -> String {
        let mut stripped = String::new();
        let mut rest = text;
        while let Some(start) = rest.find('\x1b') {
            stripped.push_str(&rest[..start]);
            match rest[start..].find('m') {
                Some(end) => rest = &rest[start + end + 1..],
                None => return stripped,
            }
        }
        stripped.push_str(rest);
        stripped
    }

    #[test]
    fn colorized_stream_keeps_tokens_whole_7e0f7ad1() {
        // Each tag name is one highlighted token, not a sequence of single-byte ones.
        let html = "<html><body>hi</body></html>\n";
        let output = highlight_stream(html, "html");
        assert!(
            output.contains("\x1b[38;5;12mhtml\x1b[0m"),
            "tag name was not highlighted as a single token: {output:?}"
        );
        assert!(
            output.contains("\x1b[38;5;12mbody\x1b[0m"),
            "tag name was not highlighted as a single token: {output:?}"
        );
        // Highlighting styles the text but must not alter it.
        assert_eq!(strip_ansi(&output), html);

        // The JSON constant `true` is likewise colored as a whole.
        let json = "{\"key\": true}\n";
        let output = highlight_stream(json, "json");
        assert!(
            output.contains("\x1b[34mtrue\x1b[0m"),
            "`true` was not highlighted as a single token: {output:?}"
        );
        assert_eq!(strip_ansi(&output), json);
    }
}

/// Tests that an `Interrupted` read on a JSON response body is retried by
/// `Printer::print_json_stream` instead of being surfaced to the user as an I/O
/// failure.
///
/// A redirected/pretty-printed body goes through the plain formatting read loop.
/// A signal arriving during a read makes that read report `ErrorKind::Interrupted`,
/// which is not a real failure: the printer has to read again and still emit the
/// whole, formatted JSON document.
#[cfg(test)]
mod print_json_stream_97d5f1d6 {
    use std::fs;
    use std::io::{self, Read};

    use super::*;

    /// One scripted result from the response body reader.
    enum Step {
        /// The body read is interrupted by a signal (EINTR).
        Interrupted,
        /// The body delivers these bytes.
        Data(&'static [u8]),
        /// End of the response body.
        Eof,
    }

    /// A response body that replays a scripted sequence of read results.
    struct ScriptedReader {
        steps: Vec<Step>,
        calls: usize,
    }

    impl ScriptedReader {
        fn new(steps: Vec<Step>) -> Self {
            Self { steps, calls: 0 }
        }
    }

    impl Read for ScriptedReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.calls += 1;
            // Pop from the front; Vec::remove(0) keeps this dependency-free.
            let step = if self.steps.is_empty() {
                Step::Eof
            } else {
                self.steps.remove(0)
            };
            match step {
                Step::Interrupted => Err(io::Error::from(io::ErrorKind::Interrupted)),
                Step::Data(data) => {
                    assert!(buf.len() >= data.len(), "test buffer too small");
                    buf[..data.len()].copy_from_slice(data);
                    Ok(data.len())
                }
                Step::Eof => Ok(0),
            }
        }
    }

    /// Stream `steps` through a printer that pretty-prints JSON into a file (the
    /// non-terminal, non-color configuration that uses the formatting read loop).
    ///
    /// Returns the kind of the error handed back to the caller (if any), the bytes
    /// that actually reached the output file, and how often the body was read.
    fn stream(steps: Vec<Step>) -> (Option<io::ErrorKind>, Vec<u8>, usize) {
        let mut path = std::env::temp_dir();
        path.push(crate::utils::random_string());
        let file = fs::File::create(&path).unwrap();
        let mut printer = Printer::new(
            Pretty::Format,
            Theme::default(),
            false,
            Buffer::file(file),
            FormatOptions::default(),
        );
        // This test is only meaningful for the plain JSON formatting loop.
        assert!(printer.format_json, "this test requires JSON formatting");
        assert!(!printer.color, "this test requires the non-color path");
        assert!(!printer.buffer.is_terminal());

        let mut reader = ScriptedReader::new(steps);
        let result = printer.print_json_stream(&mut reader);
        printer.buffer.flush().unwrap();
        drop(printer);

        let written = fs::read(&path).unwrap();
        let _ = fs::remove_file(&path);
        (result.err().map(|e| e.kind()), written, reader.calls)
    }

    /// An interruption before any body byte must be invisible to the user: the
    /// command succeeds and the complete formatted JSON is printed, byte for byte
    /// identical to an uninterrupted run.
    #[test]
    fn interrupted_body_read_is_retried_97d5f1d6() {
        let (control_error, control, _) = stream(vec![Step::Data(b"{\"a\":1}"), Step::Eof]);
        assert!(control_error.is_none(), "control run failed: {control_error:?}");
        let control_text = String::from_utf8(control.clone()).unwrap();
        assert!(
            control_text.contains("\"a\": 1"),
            "the JSON body should be pretty-printed, got {control_text:?}"
        );

        let (error, written, calls) = stream(vec![
            Step::Interrupted,
            Step::Data(b"{\"a\":1}"),
            Step::Eof,
        ]);
        assert!(
            error.is_none(),
            "an interrupted body read must be retried, not reported as a failure: {error:?}"
        );
        assert_eq!(
            calls, 3,
            "the body must be read again after the interruption (interrupt, data, eof)"
        );
        assert_eq!(
            written, control,
            "an interrupted read must not change or truncate the printed JSON"
        );
    }

    /// An interruption in the middle of a multi-record body must not truncate the
    /// output: every record after it is still printed.
    #[test]
    fn interruption_between_records_keeps_full_output_97d5f1d6() {
        let (control_error, control, _) = stream(vec![
            Step::Data(b"{\"a\":1}\n"),
            Step::Data(b"{\"b\":2}\n"),
            Step::Eof,
        ]);
        assert!(control_error.is_none(), "control run failed: {control_error:?}");
        let control_text = String::from_utf8(control.clone()).unwrap();
        assert!(
            control_text.contains("\"b\": 2"),
            "the whole body should be printed, got {control_text:?}"
        );

        let (error, written, _calls) = stream(vec![
            Step::Data(b"{\"a\":1}\n"),
            Step::Interrupted,
            Step::Data(b"{\"b\":2}\n"),
            Step::Eof,
        ]);
        assert!(
            error.is_none(),
            "an interruption between records must not abort the stream: {error:?}"
        );
        let text = String::from_utf8(written.clone()).unwrap();
        assert!(
            text.contains("\"a\": 1"),
            "the first record must be printed, got {text:?}"
        );
        assert!(
            text.contains("\"b\": 2"),
            "the record after the interruption must still be printed, got {text:?}"
        );
        assert_eq!(
            written, control,
            "an interrupted read must leave the printed JSON identical to an uninterrupted run"
        );
    }
}

/// A streamed JSON body that hits a real I/O failure must report that failure to
/// the caller instead of mistaking it for an interrupt: only
/// `ErrorKind::Interrupted` is worth retrying, everything else (a broken pipe,
/// for instance) has to come back as an error right away.
#[cfg(test)]
mod print_json_stream_20a29d71 {
    use std::cell::RefCell;
    use std::io::{self, Read};
    use std::path::PathBuf;
    use std::rc::Rc;

    use super::*;

    /// One step of what a scripted body reader hands out, in order.
    enum Step {
        Data(Vec<u8>),
        Error(io::ErrorKind),
        Eof,
    }

    /// A body reader that plays back a fixed script of chunks, errors and EOF.
    ///
    /// Once the script is exhausted any further read panics, so code that keeps
    /// polling a reader after it has returned a hard error fails the test
    /// immediately instead of looping forever.
    struct ScriptedReader {
        steps: std::collections::VecDeque<Step>,
        reads: Rc<RefCell<usize>>,
    }

    impl ScriptedReader {
        fn new(steps: Vec<Step>, reads: Rc<RefCell<usize>>) -> Self {
            Self {
                steps: steps.into(),
                reads,
            }
        }
    }

    impl Read for ScriptedReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            *self.reads.borrow_mut() += 1;
            match self.steps.pop_front() {
                Some(Step::Data(data)) => {
                    assert!(data.len() <= buf.len(), "test chunk exceeds the read buffer");
                    buf[..data.len()].copy_from_slice(&data);
                    Ok(data.len())
                }
                Some(Step::Error(kind)) => Err(io::Error::new(kind, "simulated I/O failure")),
                Some(Step::Eof) => Ok(0),
                None => {
                    let reads = *self.reads.borrow();
                    panic!("the reader was polled {reads} times: it was retried after a hard error")
                }
            }
        }
    }

    /// A `Printer` in the configuration that streams a JSON body through the
    /// formatting (rather than the colorizing) path into a non-terminal buffer.
    fn json_stream_printer() -> (Printer, PathBuf) {
        let mut path = std::env::temp_dir();
        path.push(format!("xh_json_stream_{}", crate::utils::random_string()));
        let file = std::fs::File::create(&path).unwrap();
        let printer = Printer::new(
            Pretty::Format,
            Theme::default(),
            Option::<bool>::None,
            Buffer::file(file),
            FormatOptions::default(),
        );
        assert!(
            printer.format_json && !printer.color && !printer.buffer.is_terminal(),
            "this test needs the plain JSON formatting path for a non-terminal buffer"
        );
        (printer, path)
    }

    #[test]
    fn non_interrupted_error_is_returned_to_the_caller_20a29d71() {
        let reads = Rc::new(RefCell::new(0));
        let mut reader = ScriptedReader::new(
            vec![
                Step::Data(b"{\"name\": \"xh\"}\n".to_vec()),
                Step::Error(io::ErrorKind::BrokenPipe),
            ],
            Rc::clone(&reads),
        );

        let (mut printer, path) = json_stream_printer();
        let result = printer.print_body_stream(ContentType::Json, &mut reader);
        printer.buffer.flush().unwrap();
        drop(printer);
        std::fs::remove_file(&path).ok();

        let err = result.expect_err("a broken output stream must surface as an error, not be retried");
        assert_eq!(
            err.kind(),
            io::ErrorKind::BrokenPipe,
            "the caller must see the original failure, got {err:?}"
        );
        assert_eq!(
            *reads.borrow(),
            2,
            "the body must not be read again after a non-interrupt I/O error"
        );
    }

    #[test]
    fn interrupted_error_is_retried_and_streaming_completes_20a29d71() {
        let reads = Rc::new(RefCell::new(0));
        let mut reader = ScriptedReader::new(
            vec![
                Step::Data(b"{\"name\": ".to_vec()),
                Step::Error(io::ErrorKind::Interrupted),
                Step::Data(b"\"xh\"}\n".to_vec()),
                Step::Eof,
            ],
            Rc::clone(&reads),
        );

        let (mut printer, path) = json_stream_printer();
        let result = printer.print_body_stream(ContentType::Json, &mut reader);
        printer.buffer.flush().unwrap();
        drop(printer);

        let output = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).ok();

        result.expect("an interrupt should be retried and the stream should complete");
        let output = String::from_utf8(output).unwrap();
        assert!(
            output.contains("\"name\"") && output.contains("xh"),
            "the retried stream should still be printed, got {output:?}"
        );
    }
}

/// Streaming a JSON body to a non-terminal output must treat a transiently
/// interrupted read (`io::ErrorKind::Interrupted`) as a retry rather than a
/// fatal error, while still reporting genuine read errors to the caller.
#[cfg(test)]
mod json_stream_errors_98535280 {
    use std::io::{self, Read};

    use crate::cli::{FormatOptions, Pretty, Theme};

    use super::*;

    /// One scripted result for a single `read()` call.
    enum Step {
        Bytes(&'static [u8]),
        Fail(io::ErrorKind),
    }

    /// A reader that replays a fixed sequence of results and then hits EOF.
    struct ScriptedReader {
        steps: Vec<Step>,
        pos: usize,
    }

    impl Read for ScriptedReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            match self.steps.get(self.pos) {
                None => Ok(0),
                Some(Step::Bytes(bytes)) => {
                    self.pos += 1;
                    let n = bytes.len().min(buf.len());
                    buf[..n].copy_from_slice(&bytes[..n]);
                    Ok(n)
                }
                Some(Step::Fail(kind)) => {
                    let kind = *kind;
                    self.pos += 1;
                    Err(io::Error::new(kind, "scripted read error"))
                }
            }
        }
    }

    /// Stream `steps` through `Printer::print_json_stream` into a scratch file
    /// and return both the result and everything that was written.
    fn print_scripted(steps: Vec<Step>) -> (io::Result<()>, String) {
        let mut path = std::env::temp_dir();
        path.push(crate::utils::random_string());
        let path = path.to_str().unwrap().to_owned();
        let file = std::fs::File::create(&path).unwrap();

        let mut printer = Printer::new(
            Pretty::Format,
            Theme::default(),
            false,
            Buffer::file(file),
            FormatOptions::default(),
        );
        // This is the formatting-only, non-terminal path of the stream printer.
        assert!(printer.format_json && !printer.color);
        assert!(!printer.buffer.is_terminal());

        let mut reader = ScriptedReader { steps, pos: 0 };
        let result = printer.print_json_stream(&mut reader);
        printer.buffer.flush().unwrap();
        drop(printer);

        let output = String::from_utf8(std::fs::read(&path).unwrap()).unwrap();
        std::fs::remove_file(&path).ok();
        (result, output)
    }

    /// A stream whose first read fails with `Interrupted` must still be printed
    /// in full, exactly as if the interruption had never happened.
    #[test]
    fn interrupted_read_is_retried_98535280() {
        let payload = b"{\"a\":1}\n";

        let (clean, expected) = print_scripted(vec![Step::Bytes(payload)]);
        clean.expect("an uninterrupted read must succeed");
        assert!(!expected.is_empty());

        let (interrupted, got) = print_scripted(vec![
            Step::Fail(io::ErrorKind::Interrupted),
            Step::Bytes(payload),
        ]);
        interrupted.expect("a transiently interrupted read must be retried, not fail");
        assert_eq!(
            got, expected,
            "a retried read must print exactly the same body as an uninterrupted read"
        );
        assert_eq!(got, "{\n    \"a\": 1\n}\n\n");
    }

    /// Several values streamed after an interruption must all be printed, with
    /// no value dropped or duplicated.
    #[test]
    fn interrupted_read_keeps_whole_stream_98535280() {
        let payload = b"{\"a\":1}\n[1,2]\n";

        let (_, expected) = print_scripted(vec![Step::Bytes(payload)]);
        let (interrupted, got) = print_scripted(vec![
            Step::Fail(io::ErrorKind::Interrupted),
            Step::Fail(io::ErrorKind::Interrupted),
            Step::Bytes(payload),
        ]);
        interrupted.expect("repeated transient interruptions must be retried, not fail");
        assert_eq!(
            got, expected,
            "repeated interruptions must not change the printed stream"
        );
        assert_eq!(got, "{\n    \"a\": 1\n}\n\n[\n    1,\n    2\n]\n\n");
    }

    /// A genuine read error must be reported to the caller instead of being
    /// silently skipped, which would hide a truncated body.
    #[test]
    fn genuine_read_error_is_reported_98535280() {
        let (result, _output) = print_scripted(vec![Step::Fail(io::ErrorKind::ConnectionReset)]);
        let err = result.expect_err("a genuine read error must be reported, not swallowed");
        assert_eq!(err.kind(), io::ErrorKind::ConnectionReset);
    }

    /// An empty stream prints nothing and succeeds.
    #[test]
    fn empty_stream_prints_nothing_98535280() {
        let (result, output) = print_scripted(vec![]);
        result.expect("streaming an empty body must succeed");
        assert_eq!(output, "", "an empty stream must produce no output");
    }
}

/// Tests for the `ContentType::Xml` arm of `Printer::print_body_stream`.
///
/// A streamed body cannot be pretty-printed (it arrives in chunks), so the XML
/// arm's job is to send it through the syntax highlighter for XML. With
/// coloring enabled that leaves ANSI escape sequences around the XML tokens.
/// Without the arm the body falls into the catch-all `self.print_stream(body)`
/// arm, which emits it completely unstyled -- byte for byte what a plain-text
/// response prints.
#[cfg(test)]
mod print_body_stream_3aff9b95 {
    use std::fs;

    use super::*;

    /// Strip SGR escape sequences ("\x1b[...m") from `s`.
    fn strip_ansi(s: &str) -> String {
        let mut out = String::new();
        let mut chars = s.chars();
        while let Some(c) = chars.next() {
            if c == '\u{1b}' {
                for c in chars.by_ref() {
                    if c == 'm' {
                        break;
                    }
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    /// Run `f` on a color-enabled `Printer` that writes to a scratch file, and
    /// return everything it printed.
    fn colored_output(f: impl FnOnce(&mut Printer)) -> String {
        let mut path = std::env::temp_dir();
        path.push(crate::utils::random_string());

        let buffer = Buffer::new(false, Some(path.as_path()), false).unwrap();
        let mut printer = Printer::new(
            Pretty::All,
            Theme::Auto,
            Some(true),
            buffer,
            FormatOptions::default(),
        );
        assert!(printer.color, "this test needs the colorful printer path");

        f(&mut printer);
        printer.buffer.flush().unwrap();
        drop(printer);

        let output = fs::read(&path).unwrap();
        fs::remove_file(&path).unwrap();
        String::from_utf8(output).unwrap()
    }

    /// Stream `body` through `Printer::print_body_stream` for `content_type`
    /// and return the printed bytes.
    fn stream_as(content_type: ContentType, body: &str) -> String {
        colored_output(|printer| {
            let mut stream = body.as_bytes();
            printer.print_body_stream(content_type, &mut stream).unwrap()
        })
    }

    #[test]
    fn xml_stream_is_highlighted_not_printed_raw_3aff9b95() {
        let body = "<catalog><book id=\"1\"><title>XML Guide</title></book></catalog>\n";

        let xml = stream_as(ContentType::Xml, body);
        let text = stream_as(ContentType::Text, body);

        assert!(
            xml.contains('\u{1b}'),
            "an XML body should be syntax highlighted, got {xml:?}"
        );
        assert_eq!(
            strip_ansi(&xml),
            body,
            "highlighting must not alter the XML text itself"
        );
        assert_eq!(
            text, body,
            "the non-XML fallback path must print the body verbatim"
        );
        assert_ne!(
            xml, text,
            "a streamed XML body must not be printed like a plain-text body"
        );
    }

    #[test]
    fn xml_stream_keeps_markup_readable_3aff9b95() {
        let body = "<root attr=\"value\">\n  <item>a &amp; b</item>\n</root>\n";

        let xml = stream_as(ContentType::Xml, body);

        assert!(
            xml.contains('\u{1b}'),
            "an XML body should be syntax highlighted, got {xml:?}"
        );
        let rendered = strip_ansi(&xml);
        assert_eq!(rendered, body, "the XML markup must survive highlighting");
        assert!(
            rendered.contains("<item>a &amp; b</item>"),
            "the element content must be visible in the output, got {rendered:?}"
        );
        assert_ne!(
            xml,
            stream_as(ContentType::Text, body),
            "XML and plain-text streams must not produce identical output"
        );
    }
}

/// Streamed `text/javascript` bodies must be routed through the JavaScript
/// syntax highlighter rather than the generic fallback that prints bytes
/// verbatim, just like streamed CSS or HTML bodies.
#[cfg(test)]
mod body_stream_javascript_25baadf8 {
    use super::*;
    use crate::buffer::Buffer;
    use crate::cli::{FormatOptions, Pretty, Theme};
    use crate::utils::random_string;

    /// Feed `payload` to `Printer::print_body_stream` tagged with `content_type`
    /// (the path used by `--stream`) and return the exact bytes written out.
    fn stream_output(content_type: ContentType, payload: &str) -> Vec<u8> {
        let mut path = std::env::temp_dir();
        path.push(format!("xh_js_body_stream_{}", random_string()));

        let buffer = Buffer::new(false, Some(path.as_path()), false).unwrap();
        let mut printer = Printer::new(
            Pretty::All,
            Theme::Auto,
            Option::<bool>::None,
            buffer,
            FormatOptions::default(),
        );
        assert!(printer.color, "this test needs the colorful printer path");

        printer
            .print_body_stream(content_type, &mut payload.as_bytes())
            .expect("streaming a JavaScript body should succeed");
        printer.buffer.flush().unwrap();
        drop(printer);

        let output = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        output
    }

    /// Drop every ANSI escape sequence to get back the plain text.
    fn strip_ansi(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut chars = text.chars();
        while let Some(c) = chars.next() {
            if c == '\x1b' {
                for c in chars.by_ref() {
                    if c == 'm' {
                        break;
                    }
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    #[test]
    fn javascript_body_stream_is_syntax_highlighted_25baadf8() {
        let payload = "const message = 'hello';\nfunction add(a, b) {\n  return a + b;\n}\n";
        let output = stream_output(ContentType::JavaScript, payload);
        let text = String::from_utf8(output).unwrap();

        // The body was passed through the highlighter, which adds color escapes.
        assert!(
            text.contains('\x1b'),
            "expected colored output for a JavaScript body, got {text:?}"
        );
        // ...and the visible text is still the JavaScript source, unmodified.
        assert_eq!(
            strip_ansi(&text),
            payload,
            "highlighting must not alter the JavaScript source"
        );
    }

    #[test]
    fn javascript_body_stream_is_not_printed_as_plain_text_25baadf8() {
        // The very same bytes tagged as plain text take the generic fallback,
        // which prints them verbatim with no highlighting at all.
        let payload = "let total = 0;\nfor (const n of [1, 2, 3]) total += n;\n";
        let js = stream_output(ContentType::JavaScript, payload);
        let plain = stream_output(ContentType::Text, payload);

        assert_eq!(
            String::from_utf8(plain).unwrap(),
            payload,
            "a plain text body must be printed verbatim"
        );
        assert_ne!(
            js,
            payload.as_bytes(),
            "a JavaScript body must not be printed verbatim"
        );
        assert_eq!(
            strip_ansi(&String::from_utf8(js.clone()).unwrap()),
            payload,
            "the printed JavaScript must still be the original source"
        );
    }
}

#[cfg(test)]
mod response_meta_b2ff17b0 {
    #[cfg(unix)]
    use std::io::{Read, Write};
    #[cfg(unix)]
    use std::net::TcpListener;
    #[cfg(unix)]
    use std::os::unix::io::{FromRawFd, IntoRawFd};
    #[cfg(unix)]
    use std::os::unix::net::UnixStream;
    #[cfg(unix)]
    use std::time::Duration;

    #[cfg(unix)]
    use super::*;
    #[cfg(unix)]
    use crate::middleware::ResponseMeta;

    /// The elapsed time shown in the response metadata is the request duration
    /// plus the content download duration, formatted to five decimal places.
    #[cfg(unix)]
    #[test]
    fn response_meta_elapsed_time_adds_download_duration_b2ff17b0() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request);
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .unwrap();
            stream.flush().unwrap();
        });
        let client = reqwest::blocking::Client::builder()
            .no_proxy()
            .build()
            .unwrap();
        let mut response = client.get(format!("http://{addr}/")).send().unwrap();
        server.join().unwrap();

        // Two non-trivial durations whose sum (5s) differs from their product (6s).
        response.extensions_mut().insert(ResponseMeta {
            request_duration: Duration::from_secs(2),
            content_download_duration: Some(Duration::from_secs(3)),
        });
        let remote_addr = response.remote_addr();

        let (writer, mut reader) = UnixStream::pair().unwrap();
        let file = unsafe { std::fs::File::from_raw_fd(writer.into_raw_fd()) };
        let mut printer = Printer::new(
            Pretty::Colors,
            Theme::default(),
            false,
            Buffer::file(file),
            FormatOptions::default(),
        );
        printer.print_response_meta(&response).unwrap();
        printer.buffer.flush().unwrap();
        drop(printer);

        let mut output = String::new();
        reader.read_to_string(&mut output).unwrap();

        let mut expected = String::from("Elapsed time: 5.00000s\n");
        if let Some(remote_addr) = remote_addr {
            expected.push_str(&format!("Remote address: {remote_addr:?}\n"));
        }
        expected.push('\n');
        assert_eq!(output, expected);
    }
}

/// The elapsed time reported after a response has to account for the whole
/// exchange: the time until the response headers arrived *plus* the time spent
/// downloading the body. Reporting the difference instead makes the printed
/// duration smaller than one of its own components - and negative when the
/// download takes longer than the request - so the number a user reads cannot
/// be reconciled with the request they just made.
#[cfg(test)]
mod print_response_meta_12e1b2cf {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::Duration;

    use reqwest::blocking::{Client, Response};

    use super::Printer;
    use crate::buffer::Buffer;
    use crate::cli::{FormatOptions, Pretty, Theme};
    use crate::middleware::ResponseMeta;
    use crate::utils::random_string;

    const CANNED_RESPONSE: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 2\r\nConnection: close\r\n\r\nhi";

    /// Serve `CANNED_RESPONSE` to the first request that arrives on a loopback
    /// port and return the base URL. The response asks the peer to close the
    /// connection, and each test makes exactly one request.
    fn spawn_canned_server() -> String {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("failed to bind the test server");
        let addr = listener.local_addr().expect("test server has no address");
        std::thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let mut request = Vec::new();
            let mut chunk = [0u8; 512];
            while !request.windows(4).any(|window| window == b"\r\n\r\n") {
                match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => return,
                    Ok(read) => request.extend_from_slice(&chunk[..read]),
                }
            }
            let _ = stream.write_all(CANNED_RESPONSE);
            let _ = stream.flush();
        });
        format!("http://{addr}")
    }

    /// A real response fetched from the loopback server, with its metadata
    /// replaced by the given durations so the printed elapsed time is fully
    /// determined by the test instead of by how fast the machine happens to be.
    fn response_with_durations(
        request_duration: Duration,
        content_download_duration: Option<Duration>,
    ) -> Response {
        let url = spawn_canned_server();
        let client = Client::builder()
            .no_proxy()
            .build()
            .expect("failed to build a client");
        let mut response = client.get(url).send().expect("local request failed");
        assert_eq!(response.status().as_u16(), 200);
        response.extensions_mut().insert(ResponseMeta {
            request_duration,
            content_download_duration,
        });
        response
    }

    /// The `Elapsed time:` line that `print_response_meta` prints for `response`.
    fn elapsed_line(response: &Response) -> String {
        let path = std::env::temp_dir().join(format!("xh_meta_{}", random_string()));
        {
            let buffer = Buffer::new(false, Some(path.as_path()), false)
                .expect("failed to create the output buffer");
            let mut printer = Printer::new(
                Pretty::None,
                Theme::default(),
                Option::<bool>::None,
                buffer,
                FormatOptions::default(),
            );
            printer
                .print_response_meta(response)
                .expect("printing response metadata should succeed");
            printer
                .buffer
                .flush()
                .expect("failed to flush the printer output");
        }
        let written = std::fs::read_to_string(&path).expect("failed to read the printer output");
        let _ = std::fs::remove_file(&path);
        written
            .lines()
            .find(|line| line.starts_with("Elapsed time:"))
            .map(str::to_owned)
            .unwrap_or_else(|| panic!("no elapsed time line in the printed metadata: {written:?}"))
    }

    /// The duration in seconds shown on the `Elapsed time:` line.
    fn reported_elapsed(response: &Response) -> f64 {
        let line = elapsed_line(response);
        let value = line
            .strip_prefix("Elapsed time: ")
            .and_then(|rest| rest.strip_suffix('s'))
            .unwrap_or_else(|| panic!("unexpected elapsed time line: {line:?}"));
        value
            .parse()
            .unwrap_or_else(|_| panic!("unparsable elapsed time line: {line:?}"))
    }

    #[test]
    fn elapsed_time_adds_body_download_to_request_duration_12e1b2cf() {
        // 250ms until the headers arrived, another 25ms for the body.
        let response = response_with_durations(
            Duration::from_millis(250),
            Some(Duration::from_millis(25)),
        );
        assert_eq!(elapsed_line(&response), "Elapsed time: 0.27500s");
    }

    #[test]
    fn elapsed_time_is_never_negative_12e1b2cf() {
        // A body that takes longer to download than the headers took to arrive.
        // Summed, the two form 109ms; subtracted, the result is negative.
        let response = response_with_durations(
            Duration::from_millis(31),
            Some(Duration::from_millis(78)),
        );
        let reported = reported_elapsed(&response);
        assert!(
            (reported - 0.109).abs() < 1e-9,
            "expected 31ms + 78ms = 0.109s, but the printed elapsed time was {reported}s"
        );
        assert!(
            reported >= 0.078,
            "the printed elapsed time {reported}s is smaller than the body download alone (0.078s)"
        );
    }

    #[test]
    fn elapsed_time_without_a_body_download_is_the_request_duration_12e1b2cf() {
        let response = response_with_durations(Duration::from_millis(120), None);
        assert_eq!(elapsed_line(&response), "Elapsed time: 0.12000s");
    }
}

/// A `text/event-stream` response has to be forwarded to the user as it arrives
/// instead of being buffered until the body has been read to the end: that is
/// what makes the automatic stream mode (no explicit `--stream`) useful for
/// server-sent events, and it is why events received before a connection breaks
/// are still shown. Ordinary text responses keep the buffer-then-print behavior.
#[cfg(test)]
mod event_stream_215d81de {
    use std::time::Duration;

    use reqwest::blocking::Response;

    use super::*;
    use crate::cli::{FormatOptions, Pretty, Theme};
    use crate::middleware::ResponseMeta;

    const EVENT_BODY: &str = "data: one\ndata: two\n";

    /// The event body, gzip-compressed and then cut in half, i.e. a body the
    /// decompressor can only partly decode before it hits an error.
    fn truncated_gzip() -> Vec<u8> {
        let mut encoder =
            flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(EVENT_BODY.as_bytes()).unwrap();
        let gz = encoder.finish().unwrap();
        assert!(gz.len() > 16, "the gzip payload is too small for this test");
        gz[..gz.len() / 2].to_vec()
    }

    /// Print that broken body as a response with `content_type` and return what
    /// the user got to see of it, together with the error printing failed with.
    fn print_broken_body(content_type: &'static str) -> (String, anyhow::Error) {
        let mut capture = std::env::temp_dir();
        capture.push(format!("xh_event_stream_{}", crate::utils::random_string()));

        let http_response = hyper::Response::builder()
            .header("content-type", content_type)
            .header("content-encoding", "gzip")
            .body(truncated_gzip())
            .unwrap();
        let mut response: Response = http_response.into();
        response.extensions_mut().insert(ResponseMeta {
            request_duration: Duration::ZERO,
            content_download_duration: None,
        });

        let file = std::fs::File::create(&capture).unwrap();
        let buffer = Buffer::file(file);
        let mut printer = Printer::new(
            Pretty::None,
            Theme::default(),
            Option::<bool>::None,
            buffer,
            FormatOptions::default(),
        );
        let err = printer
            .print_response_body(&mut response, None, None)
            .expect_err("a broken body should not print successfully");
        printer.buffer.flush().unwrap();
        drop(printer);

        let printed = std::fs::read(&capture).unwrap();
        std::fs::remove_file(&capture).ok();
        (String::from_utf8_lossy(&printed).into_owned(), err)
    }

    // An event stream is written out as it comes in, so whatever arrived before
    // the body broke is on screen instead of being dropped with the error.
    #[test]
    fn broken_event_stream_still_shows_the_events_it_received_215d81de() {
        let (printed, err) = print_broken_body("text/event-stream");

        assert!(
            !printed.is_empty(),
            "a text/event-stream body was buffered instead of printed as it arrived, \
             so the events received before the body broke were lost (error: {err})"
        );
        assert!(
            EVENT_BODY.starts_with(&printed),
            "the streamed output is not a prefix of the event stream: {printed:?} (error: {err})"
        );
    }

    // The same broken body with an ordinary text content type is buffered until
    // it has been read to the end, so the failed read leaves nothing on screen:
    // that is exactly what the event stream above must not look like.
    #[test]
    fn broken_plain_text_body_is_buffered_and_prints_nothing_215d81de() {
        let (printed, err) = print_broken_body("text/plain");

        assert_eq!(
            printed, "",
            "a plain text body should not be partially printed when it breaks \
             (error: {err})"
        );
    }
}

/// A streaming body's encoding is guessed from the first buffer the decoder
/// reads, so that buffer must cover enough of the body to tell a legacy
/// multi-byte encoding apart from the ASCII that precedes it. A Shift_JIS body
/// that opens with a page of ASCII has to come out as the server's Japanese
/// text, not as lossy UTF-8 full of replacement characters.
#[cfg(test)]
mod decode_stream_legacy_encoding_6ba087b1 {
    use super::*;

    const ASCII_LINE: &str =
        "The quick brown fox jumps over the lazy dog. 0123456789abcdef\n";
    const JAPANESE_LINE: &str = "\u{3053}\u{3093}\u{306b}\u{3061}\u{306f}\u{4e16}\u{754c}\u{3002}\u{65e5}\u{672c}\u{8a9e}\u{306e}\u{30c6}\u{30ad}\u{30b9}\u{30c8}\u{3067}\u{3059}\u{3002}\n";

    /// Build a body of whole ASCII lines (at least `ascii_bytes`, when nonzero)
    /// followed by whole Japanese lines until the text's UTF-8 length reaches
    /// `text_bytes`. Returns that text already encoded as Shift_JIS, which is
    /// what a server would send, together with the text the decoder must give
    /// back.
    fn shift_jis_body_6ba087b1(ascii_bytes: usize, text_bytes: usize) -> (Vec<u8>, String) {
        let mut text = String::new();
        while text.len() < ascii_bytes {
            text.push_str(ASCII_LINE);
        }
        while text.len() < text_bytes {
            text.push_str(JAPANESE_LINE);
        }
        let (encoded, _, had_errors) = encoding_rs::SHIFT_JIS.encode(&text);
        assert!(!had_errors, "test payload must be representable in Shift_JIS");
        (encoded.into_owned(), text)
    }

    /// Run a body through `decode_stream` with no declared encoding -- the path
    /// that has to guess -- and collect everything the caller would read out.
    fn decode_body_6ba087b1(body: &[u8]) -> String {
        let url = Url::parse("http://example.com/").unwrap();
        let mut stream = body;
        let mut decoded = String::new();
        decode_stream(&mut stream, None, &url)
            .expect("decode_stream should not fail")
            .read_to_string(&mut decoded)
            .expect("the decoded stream must be valid UTF-8");
        decoded
    }

    /// The decoded text must be exactly the server's text: same characters in
    /// the same order, so nothing is dropped, duplicated or mis-decoded.
    fn assert_decoded_6ba087b1(decoded: &str, expected: &str, label: &str) {
        if decoded == expected {
            return;
        }
        let first_diff = decoded.chars().zip(expected.chars()).position(|(a, b)| a != b);
        panic!(
            "{label}: body did not decode to the text the server sent: {} chars decoded, \
             {} expected, first difference at char {:?}; decoded ends with {:?}, \
             expected ends with {:?}",
            decoded.chars().count(),
            expected.chars().count(),
            first_diff,
            decoded.chars().rev().take(12).collect::<String>(),
            expected.chars().rev().take(12).collect::<String>(),
        );
    }

    /// A body larger than the decoder's initial read: the guess has to look
    /// past the ASCII preamble on its own, and the whole body must arrive.
    #[test]
    fn large_shift_jis_body_decodes_completely_6ba087b1() {
        let (body, expected) = shift_jis_body_6ba087b1(1200, 36_000);
        assert!(
            body.len() > 16 * 1024,
            "payload is only {} bytes, too small to exercise the initial read",
            body.len()
        );
        let decoded = decode_body_6ba087b1(&body);
        assert_decoded_6ba087b1(&decoded, &expected, "large Shift_JIS body");
        assert!(
            decoded.ends_with(JAPANESE_LINE),
            "the tail of the body is missing or wrong: {:?}",
            decoded.chars().rev().take(40).collect::<String>()
        );
        assert_eq!(
            decoded.lines().count(),
            expected.lines().count(),
            "lines were dropped or duplicated while streaming"
        );
    }

    /// A mid-sized body: still longer than a bare ASCII preamble, but short
    /// enough that the guess sees all of it.
    #[test]
    fn mid_sized_shift_jis_body_decodes_completely_6ba087b1() {
        let (body, expected) = shift_jis_body_6ba087b1(1200, 6_000);
        assert!(
            body.len() > 2_000 && body.len() < 16 * 1024,
            "payload is {} bytes, not the intended mid-size body",
            body.len()
        );
        let decoded = decode_body_6ba087b1(&body);
        assert_decoded_6ba087b1(&decoded, &expected, "mid-sized Shift_JIS body");
        assert!(decoded.ends_with(JAPANESE_LINE));
    }

    /// A short body with no ASCII preamble: it fits in any initial read, so it
    /// decodes correctly either way. This pins the surrounding behaviour down.
    #[test]
    fn small_shift_jis_body_decodes_completely_6ba087b1() {
        let (body, expected) = shift_jis_body_6ba087b1(0, 900);
        assert!(
            body.len() < 1_000,
            "payload is {} bytes, not the intended short body",
            body.len()
        );
        let decoded = decode_body_6ba087b1(&body);
        assert_decoded_6ba087b1(&decoded, &expected, "small Shift_JIS body");
    }
}

#[cfg(test)]
mod detect_encoding_peek_size_5b495f5f {
    use std::io::Read;

    use super::*;

    /// A Shift_JIS document whose Japanese text starts only after a large block
    /// of ASCII preamble, the way a logged API response or a text file with a
    /// long plain header looks.
    fn shift_jis_document() -> String {
        let mut doc = String::new();
        while doc.len() < 1600 {
            doc.push_str("request log: shifting sand brings new shores.\n");
        }
        for _ in 0..40 {
            doc.push_str("本文は日本語で書かれています。改行や句読点も含みます。\n");
        }
        doc
    }

    fn shift_jis_bytes(doc: &str) -> Vec<u8> {
        let (bytes, _, had_errors) = encoding_rs::SHIFT_JIS.encode(doc);
        assert!(!had_errors, "the test document must be encodable as Shift_JIS");
        bytes.into_owned()
    }

    /// The last few characters of a decoded body, for assertion messages.
    fn tail(text: &str) -> String {
        let mut chars: Vec<char> = text.chars().collect();
        let keep = chars.len().saturating_sub(80);
        chars.drain(..keep);
        chars.into_iter().collect()
    }

    // The body is encoded in Shift_JIS, and its Japanese text only begins after
    // more than a kilobyte of ASCII. Detecting the encoding therefore requires
    // looking at the whole body, not just the first kilobyte: if detection only
    // sees the ASCII preamble it reports UTF-8 and the Japanese text comes out
    // as replacement characters (mojibake) instead of readable text.
    #[test]
    fn shift_jis_body_after_ascii_preamble_streams_readable_text_5b495f5f() {
        let doc = shift_jis_document();
        let encoded = shift_jis_bytes(&doc);
        let url = Url::parse("https://example.com/feed").unwrap();

        let mut input: &[u8] = &encoded;
        let mut reader = decode_stream(&mut input, None, &url).unwrap();
        let mut decoded = String::new();
        reader
            .read_to_string(&mut decoded)
            .expect("the decoded stream should be valid UTF-8");

        assert!(
            !decoded.contains('\u{FFFD}'),
            "the Shift_JIS body was decoded with replacement characters, so the \
             encoding was guessed from too little of the document: {:?}",
            tail(&decoded)
        );
        assert_eq!(decoded, doc, "the Shift_JIS body was not decoded faithfully");
    }

    // Same behaviour through the detection function itself, using the
    // `complete = false` argument that the streaming path passes.
    #[test]
    fn detect_encoding_considers_japanese_text_late_in_body_5b495f5f() {
        let doc = shift_jis_document();
        let encoded = shift_jis_bytes(&doc);
        let url = Url::parse("https://example.com/feed").unwrap();

        let encoding = detect_encoding(&encoded, false, &url);
        let decoded = encoding.decode(&encoded).0;

        assert!(
            !decoded.contains('\u{FFFD}'),
            "detected encoding {:?} cannot represent the body: the guess was \
             based on too little of the document",
            encoding.name()
        );
        assert_eq!(
            decoded, doc,
            "detected encoding {:?} does not round-trip the body",
            encoding.name()
        );
    }
}

#[cfg(test)]
mod detect_encoding_boundary_8b3fc286 {
    use std::fs;

    use super::*;

    /// The peek size inside `detect_encoding`: bodies at most this long are fed
    /// to chardetng as a complete document, longer ones are cut down to this
    /// size and marked incomplete.
    const PEEK: usize = 64 * 1024;

    fn url() -> Url {
        Url::parse("http://example.com/").unwrap()
    }

    /// A Latin-1 body of exactly `len` bytes: plain ASCII text that ends in
    /// `café`, with the `é` encoded as the single byte 0xE9.
    fn latin1_body(len: usize) -> Vec<u8> {
        assert!(len >= 4);
        let mut body = vec![b'a'; len - 4];
        body.extend_from_slice(b"caf\xe9");
        body
    }

    /// Render a response body the way the non-stream terminal path of
    /// `Printer::print_response_body` does: detect the encoding of the whole
    /// buffer, decode it, print it as text, then print the trailing newline.
    fn render_body(body: &[u8]) -> String {
        let mut path = std::env::temp_dir();
        path.push(crate::utils::random_string());

        let buffer = Buffer::new(false, Some(path.as_path()), false).unwrap();
        let mut printer = Printer::new(
            Pretty::All,
            Theme::Auto,
            false,
            buffer,
            FormatOptions::default(),
        );

        let text = decode_blob(body, None, &url()).expect("body should not look binary");
        printer
            .print_body_text(ContentType::Text, &text)
            .expect("printing a text body should succeed");
        printer.buffer.print("\n").unwrap();
        printer.buffer.flush().unwrap();
        drop(printer);

        let output = fs::read(&path).unwrap();
        fs::remove_file(&path).unwrap();
        String::from_utf8(output).unwrap()
    }

    // A body of exactly the peek size is inspected as a complete document, so a
    // trailing Latin-1 byte is recognised instead of being thrown away. Bodies
    // just under the peek size behave identically, bodies just over it are cut
    // down and marked incomplete, so the same byte turns into a replacement
    // character there. This is what the `>` in detect_encoding decides.
    #[test]
    fn latin1_body_at_peek_size_decodes_cleanly_8b3fc286() {
        let at_peek = render_body(&latin1_body(PEEK));
        let mut expected = "a".repeat(PEEK - 4);
        expected.push_str("caf\u{e9}\n");
        assert_eq!(at_peek, expected, "a body of exactly {PEEK} bytes must be decoded as one complete document, so its trailing Latin-1 byte still renders as e-acute");
        assert!(
            !at_peek.contains('\u{fffd}'),
            "no replacement character may appear for a complete body: {:?}",
            &at_peek[PEEK - 16..]
        );

        let under_peek = render_body(&latin1_body(PEEK - 1));
        assert!(
            !under_peek.contains('\u{fffd}'),
            "a body just under the peek size must decode cleanly too: {:?}",
            &under_peek[PEEK - 16..]
        );
        assert!(
            under_peek.ends_with("caf\u{e9}\n"),
            "a body just under the peek size keeps its Latin-1 tail: {:?}",
            &under_peek[PEEK - 16..]
        );

        let over_peek = render_body(&latin1_body(PEEK + 1));
        assert!(
            over_peek.ends_with("caf\u{fffd}\n"),
            "a body over the peek size is only sampled up to {PEEK} bytes and treated as incomplete, so its Latin-1 tail is lost: {:?}",
            &over_peek[PEEK - 16..]
        );
        assert_ne!(
            over_peek, at_peek,
            "the peek size is where whole-document detection stops"
        );
    }

    // A BOM is honoured before the length check, so a body of exactly the peek
    // size that starts with one must still render as the BOM's encoding, without
    // the BOM in the output and without replacement characters.
    #[test]
    fn bom_body_at_peek_size_renders_as_its_encoding_8b3fc286() {
        let head = "\u{3053}\u{3093}\u{306b}\u{3061}\u{306f}\u{4e16}\u{754c}";
        for len in [PEEK - 1, PEEK, PEEK + 1] {
            let mut body = b"\xEF\xBB\xBF".to_vec();
            body.extend_from_slice(head.as_bytes());
            body.resize(len, b'a');

            let expected = format!("{head}{}\n", "a".repeat(len - 3 - head.len()));
            let rendered = render_body(&body);
            assert_eq!(rendered, expected, "a UTF-8 BOM body of {len} bytes must render as UTF-8 without the BOM");
            assert!(!rendered.contains('\u{fffd}'));
        }

        // Same for a UTF-16LE BOM: the body is text, not binary, at the boundary.
        let mut body = vec![0xFF, 0xFE];
        for unit in "hello world\n".encode_utf16() {
            body.extend_from_slice(&unit.to_le_bytes());
        }
        while body.len() < PEEK {
            body.push(b'a');
            body.push(0);
        }
        body.resize(PEEK, 0);
        let expected = format!("hello world\n{}\n", "a".repeat((PEEK - 26) / 2));
        assert_eq!(render_body(&body), expected, "a UTF-16LE BOM body of exactly {PEEK} bytes must render as text");
    }

    // Small bodies are far below the peek size and always take the same clean
    // path, including the degenerate zero- and one-byte cases.
    #[test]
    fn small_bodies_render_cleanly_8b3fc286() {
        assert_eq!(render_body(b""), "\n", "an empty body prints just the newline");
        assert_eq!(render_body(b"a"), "a\n");
        assert_eq!(render_body(b"<p>hi</p>"), "<p>hi</p>\n");

        let short = render_body(b"caf\xe9");
        assert_eq!(short, "caf\u{e9}\n");
        assert!(!short.contains('\u{fffd}'));
    }
}

#[cfg(test)]
mod tld_7ae9f28a {
    use super::*;

    fn url_7ae9f28a(raw: &str) -> Url {
        Url::parse(raw).unwrap()
    }

    // `{"name": "\xc4\xe3\xba\xc3"}`: the GBK bytes for 你好.
    const GBK_JSON_BODY: &[u8] = b"{\"name\": \"\xc4\xe3\xba\xc3\"}";

    #[test]
    fn get_tld_returns_the_rightmost_label_7ae9f28a() {
        assert_eq!(get_tld("example.com"), Some("com"));
        assert_eq!(get_tld("example.co.uk"), Some("uk"));
        assert_eq!(get_tld("api.example.org"), Some("org"));
        // Fully qualified domain names end with a dot.
        assert_eq!(get_tld("example.co.uk."), Some("uk"));
    }

    // A response with no declared charset is decoded using the TLD as a hint.
    // For a `.cn` host the hint says GBK, which turns the GBK bytes in the body
    // into real Chinese text that the printer can show.
    #[test]
    fn cn_host_body_is_decoded_as_gbk_7ae9f28a() {
        let url = url_7ae9f28a("https://example.cn/");
        assert_eq!(detect_encoding(GBK_JSON_BODY, true, &url).name(), "GBK");

        let text = decode_blob(GBK_JSON_BODY, None, &url).expect("body is not binary");
        assert_eq!(text.as_ref(), "{\"name\": \"\u{4f60}\u{597d}\"}");

        // The streaming path (incomplete peek, as used for streamed bodies)
        // must reach the same conclusion.
        let mut raw = GBK_JSON_BODY;
        let mut reader = decode_stream(&mut raw, None, &url).unwrap();
        let mut streamed = String::new();
        reader.read_to_string(&mut streamed).unwrap();
        assert_eq!(streamed, "{\"name\": \"\u{4f60}\u{597d}\"}");
    }

    // Same idea for a `.th` host: the body is Thai text in windows-874.
    #[test]
    fn th_host_body_is_decoded_as_windows_874_7ae9f28a() {
        // `{"name": "\xaa\xc7\xd1\xca\xb4\xd5"}`: Thai bytes for ชวัสดี.
        const BODY: &[u8] = b"{\"name\": \"\xaa\xc7\xd1\xca\xb4\xd5\"}";
        let url = url_7ae9f28a("https://example.th/");
        assert_eq!(detect_encoding(BODY, true, &url).name(), "windows-874");

        let text = decode_blob(BODY, None, &url).expect("body is not binary");
        assert_eq!(
            text.as_ref(),
            "{\"name\": \"\u{e0a}\u{e27}\u{e31}\u{e2a}\u{e14}\u{e35}\"}"
        );
    }

    // Control: a host with no TLD (an IP address) has no hint to give, but its
    // body must still be decoded into text rather than dropped.
    #[test]
    fn ip_host_without_tld_still_decodes_the_body_7ae9f28a() {
        let url = url_7ae9f28a("http://192.0.2.1/");
        assert_eq!(url.domain(), None);

        let text = decode_blob(GBK_JSON_BODY, None, &url).expect("body is not binary");
        assert!(text.starts_with("{\"name\": \""), "unexpected body: {text:?}");
        assert!(text.ends_with("\"}"), "unexpected body: {text:?}");
        assert!(
            !text.contains('\u{fffd}'),
            "body decoded with replacement characters: {text:?}"
        );
    }
}

#[cfg(test)]
mod tld_encoding_cacf9937 {
    use std::io::Read;

    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    /// Decode a whole response body the way the printer does when the server
    /// sends no `charset` parameter: sniff the encoding, then decode.
    fn printed_text(raw: &[u8], url: &Url) -> String {
        decode_blob_unconditional(raw, None, url).into_owned()
    }

    /// The same sniffing path for a streaming body, which is what a plain
    /// `xh URL` run goes through.
    fn printed_stream(raw: &[u8], url: &Url) -> String {
        let mut cursor = std::io::Cursor::new(raw.to_vec());
        let mut reader = decode_stream(&mut cursor, None, url).unwrap();
        let mut out = String::new();
        reader.read_to_string(&mut out).unwrap();
        out
    }

    /// Traditional Chinese pages served from a `.tw` host are Big5-encoded and
    /// have to reach the user as Chinese text. These strings are deliberately
    /// short: their bytes are also plausible Thai/Japanese sequences, so only
    /// the host's top-level domain tips the guess toward Big5.
    const BIG5_PAGES: &[&str] = &["中文", "轉文試", "中文網頁", "你好世界", "臺灣伺服器"];

    #[test]
    fn big5_body_from_tw_host_prints_chinese_cacf9937() {
        let url = url("https://www.example.tw/news");
        for expected in BIG5_PAGES {
            let (raw, _, had_errors) = encoding_rs::BIG5.encode(expected);
            assert!(!had_errors, "fixture could not be encoded as Big5");
            let text = printed_text(&raw, &url);
            assert_eq!(
                text, *expected,
                "a Big5 body from a .tw host was not displayed as Chinese text"
            );
            assert!(
                !text.contains('\u{FFFD}'),
                "decoding produced replacement characters: {text:?}"
            );
            assert!(
                !text.contains("xyzzy"),
                "displayed text contains a placeholder TLD: {text:?}"
            );
        }
    }

    #[test]
    fn streamed_big5_body_from_tw_host_prints_chinese_cacf9937() {
        let url = url("https://www.example.tw/news");
        for expected in BIG5_PAGES {
            let (raw, _, _) = encoding_rs::BIG5.encode(expected);
            assert_eq!(
                printed_stream(&raw, &url),
                *expected,
                "a streamed Big5 body from a .tw host was not displayed as Chinese text"
            );
        }
    }

    // The sniffed encoding is a function of the host's TLD, so two hosts with
    // different TLDs must not be handed the same guess -- and a host whose TLD
    // carries no regional meaning must not be guessed as a `.tw` host would be.
    #[test]
    fn detected_encoding_follows_the_host_tld_cacf9937() {
        let (raw, _, _) = encoding_rs::BIG5.encode("中文");
        let tw = url("https://www.example.tw/news");
        let jp = url("https://www.example.jp/news");
        let meaningless = url("https://www.example.invalid/news");

        let tw_guess = detect_encoding(&raw, true, &tw).name();
        let jp_guess = detect_encoding(&raw, true, &jp).name();
        let meaningless_guess = detect_encoding(&raw, true, &meaningless).name();

        assert_eq!(tw_guess, "Big5", "a .tw host should be guessed as Big5");
        assert_ne!(
            jp_guess, tw_guess,
            "both hosts got the same guess ({tw_guess}), so the TLD was ignored"
        );
        assert_ne!(
            meaningless_guess, tw_guess,
            "the TLD was ignored, both hosts were guessed as {tw_guess}"
        );
    }

    #[test]
    fn top_level_domain_comes_from_the_host_cacf9937() {
        assert_eq!(get_tld("example.com"), Some("com"));
        assert_eq!(get_tld("www.example.co.uk"), Some("uk"));
        assert_eq!(get_tld("example.com."), Some("com"));
        assert_eq!(get_tld("example.jp"), Some("jp"));
        assert_eq!(get_tld("localhost"), Some("localhost"));
    }

    #[test]
    fn bodies_from_hosts_without_a_tld_print_unchanged_cacf9937() {
        let body = "hello, world\nplain ascii text\n";
        for host in [
            "http://localhost:8000/feed",
            "http://127.0.0.1:8000/feed",
            "http://intranet/feed",
        ] {
            let url = url(host);
            assert_eq!(
                printed_text(body.as_bytes(), &url),
                body,
                "body from {host} was altered while being displayed"
            );
            assert_eq!(
                printed_stream(body.as_bytes(), &url),
                body,
                "streamed body from {host} was altered while being displayed"
            );
        }
    }

}
