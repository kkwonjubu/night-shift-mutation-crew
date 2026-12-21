//! The [`Buffer`] type is responsible for writing the program output, be it
//! to a terminal or a pipe or a file. It supports colored output using
//! `termcolor`'s `WriteColor` trait.
//!
//! It's always buffered, so `.flush()` should be called whenever no new
//! output is immediately available. That's inconvenient, but improves
//! throughput.
//!
//! We want slightly different implementations depending on the platform and
//! the runtime conditions. Ansi<BufWriter> is fast, so we go through that
//! when possible, but on Windows we often need a BufferedStandardStream
//! instead to use the terminal APIs.
//!
//! Most of this code is boilerplate.

use std::{
    env::var_os,
    io::{self, Write},
    path::Path,
};

use crate::{
    cli::Pretty,
    utils::{test_default_color, test_pretend_term},
};

pub use imp::Buffer;

#[cfg(not(windows))]
mod imp {
    use std::io::{BufWriter, Write};

    use termcolor::{Ansi, WriteColor};

    pub struct Buffer {
        inner: Ansi<BufWriter<Inner>>,
        terminal: bool,
        redirect: bool,
    }

    enum Inner {
        File(std::fs::File),
        Stdout(std::io::Stdout),
        Stderr(std::io::Stderr),
    }

    impl Buffer {
        pub fn stdout() -> Self {
            Self {
                inner: Ansi::new(BufWriter::new(Inner::Stdout(std::io::stdout()))),
                terminal: true,
                redirect: false,
            }
        }

        pub fn stderr() -> Self {
            Self {
                inner: Ansi::new(BufWriter::new(Inner::Stderr(std::io::stderr()))),
                terminal: true,
                redirect: false,
            }
        }

        pub fn redirect() -> Self {
            Self {
                inner: Ansi::new(BufWriter::new(Inner::Stdout(std::io::stdout()))),
                terminal: crate::test_pretend_term(),
                redirect: true,
            }
        }

        pub fn file(file: std::fs::File) -> Self {
            Self {
                inner: Ansi::new(BufWriter::new(Inner::File(file))),
                terminal: false,
                redirect: false,
            }
        }

        pub fn is_terminal(&self) -> bool {
            self.terminal
        }

        pub fn is_redirect(&self) -> bool {
            self.redirect
        }

        #[cfg(test)]
        pub fn is_stdout(&self) -> bool {
            matches!(self.inner.get_ref().get_ref(), Inner::Stdout(_))
        }

        #[cfg(test)]
        pub fn is_stderr(&self) -> bool {
            matches!(self.inner.get_ref().get_ref(), Inner::Stderr(_))
        }

        #[cfg(test)]
        pub fn is_file(&self) -> bool {
            matches!(self.inner.get_ref().get_ref(), Inner::File(_))
        }
    }

    impl Write for Inner {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            match self {
                Inner::File(w) => w.write(buf),
                Inner::Stdout(w) => w.write(buf),
                Inner::Stderr(w) => w.write(buf),
            }
        }

        fn write_all(&mut self, buf: &[u8]) -> std::io::Result<()> {
            match self {
                Inner::File(w) => w.write_all(buf),
                Inner::Stdout(w) => w.write_all(buf),
                Inner::Stderr(w) => w.write_all(buf),
            }
        }

        fn flush(&mut self) -> std::io::Result<()> {
            match self {
                Inner::File(w) => w.flush(),
                Inner::Stdout(w) => w.flush(),
                Inner::Stderr(w) => w.flush(),
            }
        }
    }

    impl Write for Buffer {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.inner.write(buf)
        }

        fn write_all(&mut self, buf: &[u8]) -> std::io::Result<()> {
            // get_mut() to directly write into the BufWriter is significantly faster
            // https://github.com/BurntSushi/termcolor/pull/56
            self.inner.get_mut().write_all(buf)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            self.inner.flush()
        }
    }

    impl WriteColor for Buffer {
        fn supports_color(&self) -> bool {
            true
        }

        fn set_color(&mut self, spec: &termcolor::ColorSpec) -> std::io::Result<()> {
            self.inner.set_color(spec)
        }

        fn reset(&mut self) -> std::io::Result<()> {
            self.inner.reset()
        }
    }

    /// `imp`'s `Write for Inner::flush` has to push whatever it buffered to the
    /// wrapped stream: a `flush` that just returns `Ok(())` leaves short payloads
    /// invisible to whatever reads the destination (a pipe, a log file being
    /// tailed, a peer). Nothing above `Inner` can notice that difference, so the
    /// test drives `Inner` directly, in a child process whose stdout and stdin are
    /// the two ends of a single socket pair: the child reads back exactly the
    /// bytes that reached the wrapped `Stdout`.
    #[cfg(test)]
    mod buffer_flush_eae62dec {
        use std::{
            io::{Read, Write},
            os::fd::{FromRawFd, OwnedFd},
            os::unix::net::UnixStream,
            process::{Command, Stdio},
        };

        use super::Inner;

        /// Set only in the child process that does the observing.
        const CHILD_ENV: &str = "XH_BUFFER_FLUSH_OBSERVER_eae62dec";
        /// Selects this test in the child's copy of the test binary.
        const TEST_FILTER: &str = "flush_forwards_to_writer_eae62dec";
        /// Written to stderr once the child has checked every payload.
        const OBSERVED: &str = "buffer-flush-observed_eae62dec";

        #[test]
        fn flush_forwards_to_writer_eae62dec() {
            if std::env::var_os(CHILD_ENV).is_some() {
                return observe_flush();
            }

            let exe = std::env::current_exe().expect("locate the test binary");
            // One socket pair: the child writes to fd 1 and reads the very same
            // bytes back from fd 0.
            let (sink, observer) = UnixStream::pair().expect("create a socket pair");
            let output = Command::new(exe)
                .args(["--nocapture", "--test-threads=1", TEST_FILTER])
                .env(CHILD_ENV, "1")
                .stdin(Stdio::from(OwnedFd::from(observer)))
                .stdout(Stdio::from(OwnedFd::from(sink)))
                .stderr(Stdio::piped())
                .output()
                .expect("run the observing child process");
            let detail = String::from_utf8_lossy(&output.stderr).into_owned();
            let checked = output.status.success() && detail.contains(OBSERVED);
            assert!(checked, "flush() hid the payload; child said: {detail}");
        }

        /// Writes through `Inner::Stdout` and checks what really reached the
        /// stream behind it.
        fn observe_flush() {
            // fd 0 is the reading end of the socket that is also our stdout, so
            // anything readable here is what the wrapped writer has written.
            let sink = unsafe { UnixStream::from_raw_fd(0) };
            sink.set_nonblocking(true).expect("poll the sink");
            let mut writer = Inner::Stdout(std::io::stdout());

            // Finish the line the test harness may have left in stdout's line
            // buffer and throw it away, so the checks below start out empty.
            writer.write_all(b"\n").expect("clear the stdout buffer");
            let _ = readable_now(&sink);

            // A short payload stays in the buffer until it is flushed...
            writer.write_all(b"ping").expect("write the payload");
            assert_eq!(readable_now(&sink), Vec::<u8>::new(), "forwarded too early");
            writer.flush().expect("flush failed on a healthy sink");
            assert_eq!(readable_now(&sink), b"ping".to_vec(), "flush() dropped it");

            // ...and a flush empties the buffer, so the next payload only shows
            // up after its own flush instead of riding along with the first.
            writer.write_all(b"pong").expect("write the second payload");
            assert_eq!(readable_now(&sink), Vec::<u8>::new(), "forwarded too early");
            writer.flush().expect("flush failed on a healthy sink");
            assert_eq!(readable_now(&sink), b"pong".to_vec(), "2nd flush dropped it");

            std::io::stderr()
                .write_all(OBSERVED.as_bytes())
                .expect("report the result");

            // Keep fd 0 open: it is the other end of the socket that is our
            // stdout, and closing it would make the harness's own report fail.
            std::mem::forget(sink);
        }

        /// Everything the wrapped writer has pushed to the stream so far. The
        /// socket is non-blocking, so this returns once it is empty instead of
        /// waiting for more output.
        fn readable_now(mut sink: &UnixStream) -> Vec<u8> {
            let mut seen = Vec::new();
            let mut buf = [0u8; 64];
            loop {
                match sink.read(&mut buf) {
                    Ok(0) => return seen,
                    Ok(n) => seen.extend_from_slice(&buf[..n]),
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => return seen,
                    Err(err) => panic!("could not read back the sink: {err}"),
                }
            }
        }
    }
}

#[cfg(windows)]
mod imp {
    use std::io::{BufWriter, Write};

    use termcolor::{Ansi, BufferedStandardStream, ColorChoice, WriteColor};

    use crate::utils::test_default_color;

    pub enum Buffer {
        // Only escape codes make sense when the output isn't going directly
        // to a terminal, so we use Ansi for some cases.
        File(Ansi<BufWriter<std::fs::File>>),
        Redirect(Ansi<BufWriter<std::io::Stdout>>),
        Stdout(BufferedStandardStream),
        Stderr(BufferedStandardStream),
    }

    impl Buffer {
        pub fn stdout() -> Self {
            Buffer::Stdout(BufferedStandardStream::stdout(if test_default_color() {
                ColorChoice::AlwaysAnsi
            } else {
                ColorChoice::Always
            }))
        }

        pub fn stderr() -> Self {
            Buffer::Stderr(BufferedStandardStream::stderr(if test_default_color() {
                ColorChoice::AlwaysAnsi
            } else {
                ColorChoice::Always
            }))
        }

        pub fn redirect() -> Self {
            Buffer::Redirect(Ansi::new(BufWriter::new(std::io::stdout())))
        }

        pub fn file(file: std::fs::File) -> Self {
            Buffer::File(Ansi::new(BufWriter::new(file)))
        }

        pub fn is_terminal(&self) -> bool {
            matches!(self, Buffer::Stdout(_) | Buffer::Stderr(_))
        }

        pub fn is_redirect(&self) -> bool {
            matches!(self, Buffer::Redirect(_))
        }

        #[cfg(test)]
        pub fn is_stdout(&self) -> bool {
            matches!(self, Buffer::Stdout(_))
        }

        #[cfg(test)]
        pub fn is_stderr(&self) -> bool {
            matches!(self, Buffer::Stderr(_))
        }

        #[cfg(test)]
        pub fn is_file(&self) -> bool {
            matches!(self, Buffer::File(_))
        }
    }

    impl Write for Buffer {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            match self {
                Buffer::File(w) => w.write(buf),
                Buffer::Redirect(w) => w.write(buf),
                Buffer::Stdout(w) | Buffer::Stderr(w) => w.write(buf),
            }
        }

        fn write_all(&mut self, buf: &[u8]) -> std::io::Result<()> {
            match self {
                Buffer::File(w) => w.get_mut().write_all(buf),
                Buffer::Redirect(w) => w.get_mut().write_all(buf),
                Buffer::Stdout(w) | Buffer::Stderr(w) => w.write_all(buf),
            }
        }

        fn flush(&mut self) -> std::io::Result<()> {
            match self {
                Buffer::File(w) => w.flush(),
                Buffer::Redirect(w) => w.flush(),
                Buffer::Stdout(w) | Buffer::Stderr(w) => w.flush(),
            }
        }
    }

    impl WriteColor for Buffer {
        fn supports_color(&self) -> bool {
            match self {
                Buffer::File(w) => w.supports_color(),
                Buffer::Redirect(w) => w.supports_color(),
                Buffer::Stdout(w) | Buffer::Stderr(w) => w.supports_color(),
            }
        }

        fn set_color(&mut self, spec: &termcolor::ColorSpec) -> std::io::Result<()> {
            match self {
                Buffer::File(w) => w.set_color(spec),
                Buffer::Redirect(w) => w.set_color(spec),
                Buffer::Stdout(w) | Buffer::Stderr(w) => w.set_color(spec),
            }
        }

        fn reset(&mut self) -> std::io::Result<()> {
            match self {
                Buffer::File(w) => w.reset(),
                Buffer::Redirect(w) => w.reset(),
                Buffer::Stdout(w) | Buffer::Stderr(w) => w.reset(),
            }
        }

        fn is_synchronous(&self) -> bool {
            match self {
                Buffer::File(w) => w.is_synchronous(),
                Buffer::Redirect(w) => w.is_synchronous(),
                Buffer::Stdout(w) | Buffer::Stderr(w) => w.is_synchronous(),
            }
        }
    }
}

impl Buffer {
    pub fn new(download: bool, output: Option<&Path>, is_stdout_tty: bool) -> io::Result<Self> {
        log::trace!("is_stdout_tty: {is_stdout_tty}");
        Ok(if download {
            Buffer::stderr()
        } else if let Some(output) = output {
            log::trace!("creating file {output:?}");
            let file = std::fs::File::create(output)?;
            Buffer::file(file)
        } else if is_stdout_tty {
            Buffer::stdout()
        } else {
            Buffer::redirect()
        })
    }

    pub fn print(&mut self, s: &str) -> io::Result<()> {
        self.write_all(s.as_bytes())
    }

    pub fn guess_pretty(&self) -> Pretty {
        if test_default_color() {
            Pretty::All
        } else if test_pretend_term() {
            Pretty::Format
        } else if self.is_terminal() {
            // Based on termcolor's logic for ColorChoice::Auto
            if cfg!(test) {
                Pretty::All
            } else if var_os("NO_COLOR").is_some_and(|val| !val.is_empty()) {
                Pretty::Format
            } else {
                match var_os("TERM") {
                    Some(term) if term == "dumb" => Pretty::Format,
                    Some(_) => Pretty::All,
                    None if cfg!(windows) => Pretty::All,
                    None => Pretty::Format,
                }
            }
        } else {
            Pretty::None
        }
    }
}

#[cfg(test)]
mod buffer_write_34765559 {
    use std::{io::Write, path::Path};

    use super::Buffer;

    /// Read back everything the buffer flushed into the file at `path`.
    fn read_file(path: &Path) -> Vec<u8> {
        std::fs::read(path).unwrap()
    }

    /// `Write::write` must accept the bytes handed to it, report the full length
    /// (never `Ok(0)`, which means "no progress") and pass the bytes on to the
    /// underlying destination when the buffer is flushed.
    #[test]
    fn write_accepts_bytes_and_flush_delivers_them_34765559() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("output.txt");
        let mut buffer = Buffer::file(std::fs::File::create(&path).unwrap());

        let payload = b"hello, buffer";
        let written = buffer.write(payload).unwrap();
        assert_eq!(written, payload.len(), "write must report every byte it took");
        buffer.flush().unwrap();
        drop(buffer);

        assert_eq!(read_file(&path), &payload[..]);
    }

    /// Several `write` calls with distinct chunks must all be counted and must
    /// end up in the output file in the order they were written.
    #[test]
    fn chunked_writes_are_concatenated_in_order_34765559() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("output.txt");
        let mut buffer = Buffer::file(std::fs::File::create(&path).unwrap());

        let chunks: [&[u8]; 3] = [b"first chunk\n", b"second chunk\n", b"third chunk\n"];
        for chunk in chunks {
            let written = buffer.write(chunk).unwrap();
            assert_eq!(written, chunk.len(), "each write must report its full length");
        }
        buffer.flush().unwrap();
        drop(buffer);

        assert_eq!(read_file(&path), &b"first chunk\nsecond chunk\nthird chunk\n"[..]);
    }
}

#[cfg(test)]
mod write_a75724fa {
    use std::fs::File;
    use std::io::{Read, Write as _};
    use std::path::Path;

    use super::Buffer;

    /// A file-backed `Buffer` whose output we can inspect from the outside.
    fn file_buffer(path: &Path) -> Buffer {
        Buffer::file(File::create(path).unwrap())
    }

    fn contents(path: &Path) -> Vec<u8> {
        let mut bytes = Vec::new();
        File::open(path).unwrap().read_to_end(&mut bytes).unwrap();
        bytes
    }

    /// `write` must both store every byte it was handed and report that exact
    /// count. The mutant stores nothing and always claims a single byte.
    #[test]
    fn write_stores_payload_and_reports_its_length_a75724fa() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.bin");
        let mut buffer = file_buffer(&path);

        let payload = b"hello world\n";
        let written = buffer.write(payload).unwrap();
        buffer.flush().unwrap();

        assert_eq!(
            written,
            payload.len(),
            "write returned a count that does not match the payload"
        );
        assert_eq!(contents(&path).as_slice(), &payload[..]);
    }

    /// Even a single-byte payload must actually reach the destination: the
    /// mutant's `Ok(1)` is coincidentally the right count but writes nothing.
    #[test]
    fn write_stores_single_byte_payload_a75724fa() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.bin");
        let mut buffer = file_buffer(&path);

        let written = buffer.write(b"x").unwrap();
        buffer.flush().unwrap();

        assert_eq!(written, 1);
        assert_eq!(contents(&path), b"x".to_vec());
    }

    /// Sequential `write` calls must append, so the output is the
    /// concatenation rather than just the last (or no) chunk.
    #[test]
    fn sequential_writes_append_a75724fa() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.bin");
        let mut buffer = file_buffer(&path);

        let first = b"first chunk";
        let second = b"second chunk";
        assert_eq!(buffer.write(first).unwrap(), first.len());
        assert_eq!(buffer.write(second).unwrap(), second.len());
        buffer.flush().unwrap();

        let mut expected = first.to_vec();
        expected.extend_from_slice(second);
        assert_eq!(contents(&path), expected);
    }

    /// The user-facing `write_all`/`print` path must deliver the whole body,
    /// not a truncated or empty result.
    #[test]
    fn write_all_stores_full_payload_a75724fa() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.bin");
        let mut buffer = file_buffer(&path);

        let mut payload = b"full payload delivered".to_vec();
        payload.extend_from_slice(b" across the whole buffer");
        buffer.write_all(&payload).unwrap();
        buffer.print("!\n").unwrap();
        buffer.flush().unwrap();

        payload.extend_from_slice(b"!\n");
        assert_eq!(contents(&path), payload);
    }
}

#[cfg(test)]
mod buffer_flush_1f2a7776 {
    use std::{
        io::Write,
        path::{Path, PathBuf},
        sync::atomic::{AtomicUsize, Ordering},
    };

    use super::Buffer;

    const PAYLOAD: &[u8] = b"buffered output\n";

    /// A uniquely named scratch file that is deleted when it is dropped.
    struct ScratchFile(PathBuf);

    impl ScratchFile {
        fn new(tag: &str) -> Self {
            static COUNTER: AtomicUsize = AtomicUsize::new(0);
            let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "xh_buffer_{tag}_{}_{unique}.tmp",
                std::process::id()
            ));
            std::fs::File::create(&path).unwrap();
            ScratchFile(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }

        /// A handle that appends to the same file.
        fn writer(&self) -> std::fs::File {
            std::fs::File::create(self.path()).unwrap()
        }

        fn contents(&self) -> Vec<u8> {
            std::fs::read(self.path()).unwrap()
        }
    }

    impl Drop for ScratchFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    /// `flush` must push everything already written into the underlying writer.
    #[test]
    fn flush_writes_buffered_bytes_to_the_output_file_1f2a7776() {
        let scratch = ScratchFile::new("flush");
        let mut buffer = Buffer::file(scratch.writer());

        assert_eq!(buffer.write(PAYLOAD).unwrap(), PAYLOAD.len());

        // `Buffer` is always buffered, so the output cannot have reached the
        // file yet; otherwise this test could not tell `flush` apart from a
        // no-op.
        assert!(
            scratch.contents().is_empty(),
            "output must still be buffered before flush"
        );

        buffer.flush().unwrap();

        assert_eq!(
            scratch.contents(),
            PAYLOAD,
            "flush must hand the buffered output to the underlying writer"
        );
    }

    /// `flush` must report a failure of the underlying writer instead of
    /// swallowing it.
    #[test]
    fn flush_reports_errors_from_the_underlying_writer_1f2a7776() {
        let scratch = ScratchFile::new("error");
        // A read-only handle accepts the buffered write but rejects it once the
        // bytes are actually handed to the OS.
        let mut buffer = Buffer::file(std::fs::File::open(scratch.path()).unwrap());

        assert_eq!(buffer.write(PAYLOAD).unwrap(), PAYLOAD.len());

        let result = buffer.flush();
        assert!(
            result.is_err(),
            "flush must surface the writer's error, got {result:?}"
        );
    }

    /// Flushing an empty buffer is a successful no-op.
    #[test]
    fn flushing_an_empty_buffer_succeeds_1f2a7776() {
        let scratch = ScratchFile::new("empty");
        let mut buffer = Buffer::file(scratch.writer());

        buffer.flush().unwrap();

        assert!(scratch.contents().is_empty());
    }
}

#[cfg(test)]
mod supports_color_91a591f6 {
    use std::io::Write;

    use termcolor::{Color, ColorSpec, WriteColor};

    use super::Buffer;

    /// What a color-aware consumer does: consult [`WriteColor::supports_color`]
    /// and only send SGR escape sequences when the writer claims to support
    /// color. Asking for color on a sink that reports no support would be
    /// pointless, so real consumers (e.g. ripgrep, bat, xh itself) downgrade to
    /// plain text instead.
    fn write_highlighted(writer: &mut impl WriteColor) -> std::io::Result<()> {
        if writer.supports_color() {
            let mut spec = ColorSpec::new();
            spec.set_fg(Some(Color::Red)).set_bold(true);
            writer.set_color(&spec)?;
            writer.write_all(b"foo")?;
            writer.reset()?;
        } else {
            writer.write_all(b"foo")?;
        }
        Ok(())
    }

    #[test]
    fn file_buffer_reports_and_emits_color_91a591f6() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        let mut buffer = Buffer::file(tmp.reopen().unwrap());

        // A Buffer is a color-capable ANSI sink, so it has to answer the
        // capability query the same way its inner writer does. A hard-coded
        // `false` turns it into a sink that lies about what it can do.
        assert!(
            buffer.supports_color(),
            "a Buffer wrapping a color-capable sink must report color support"
        );

        write_highlighted(&mut buffer).unwrap();
        buffer.print("\n").unwrap();
        buffer.flush().unwrap();

        let output = std::fs::read(tmp.path()).unwrap();
        let output = std::str::from_utf8(&output).unwrap();
        assert!(output.contains("foo"), "missing text: {output:?}");
        assert!(
            output.contains("\x1b["),
            "expected ANSI escape sequences, got plain text: {output:?}"
        );
    }
}

#[cfg(test)]
mod buffer_reset_387280b0 {
    use std::io::Write;

    use termcolor::{Color, ColorSpec, WriteColor};

    use super::Buffer;

    /// Runs `write` against a `Buffer` backed by a file and returns the bytes
    /// the buffer emitted, i.e. what would end up in a terminal, pipe or log.
    fn rendered(write: impl FnOnce(&mut Buffer)) -> String {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("output");
        let mut buffer = Buffer::file(std::fs::File::create(&path).unwrap());
        write(&mut buffer);
        buffer.flush().unwrap();
        drop(buffer);
        String::from_utf8(std::fs::read(&path).unwrap()).unwrap()
    }

    #[test]
    fn reset_closes_the_colored_region_387280b0() {
        let output = rendered(|buffer| {
            buffer
                .set_color(ColorSpec::new().set_fg(Some(Color::Red)))
                .unwrap();
            buffer.write_all(b"hello").unwrap();
            buffer.reset().unwrap();
        });

        // The text is colored ...
        assert!(output.starts_with('\u{1b}'), "{output:?}");
        // ... and the colored region is closed by a reset, so anything written
        // afterwards doesn't inherit the foreground color.
        assert!(output.ends_with("\u{1b}[0m"), "{output:?}");
        let body = output.strip_suffix("\u{1b}[0m").unwrap();
        assert!(body.ends_with("hello"), "{output:?}");
    }

    #[test]
    fn reset_separates_two_colored_regions_387280b0() {
        let output = rendered(|buffer| {
            buffer
                .set_color(ColorSpec::new().set_fg(Some(Color::Red)))
                .unwrap();
            buffer.write_all(b"one").unwrap();
            buffer.reset().unwrap();
            buffer
                .set_color(ColorSpec::new().set_fg(Some(Color::Blue)))
                .unwrap();
            buffer.write_all(b"two").unwrap();
            buffer.reset().unwrap();
        });

        assert!(
            output.contains("one") && output.contains("two"),
            "{output:?}"
        );
        // The second colored region is closed too: the reset follows its text,
        // rather than being dropped as a duplicate of the first one.
        assert!(output.ends_with("\u{1b}[0m"), "{output:?}");
        let body = output.strip_suffix("\u{1b}[0m").unwrap();
        assert!(body.ends_with("two"), "{output:?}");
    }
}
