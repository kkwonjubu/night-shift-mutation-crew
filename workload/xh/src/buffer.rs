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

#[cfg(all(test, unix))]
mod flush_delivery_eae62dec {
    //! Checks that `Buffer::flush()` actually pushes buffered bytes to the
    //! wrapped writer instead of silently dropping them.

    use std::io::Write as _;
    use std::process::Command;

    use super::Buffer;

    /// Set only in the child process spawned by the test below.
    const CHILD_ENV: &str = "XH_BUFFER_FLUSH_CHILD_EAE62DEC";
    const MARKER: &str = "buffered-payload-eae62dec";

    unsafe extern "C" {
        /// `_exit(2)` from libc: unlike `std::process::exit`, it does not run
        /// `std`'s exit-time stdout flush, so anything still stuck in `stdout`'s
        /// line buffer at that point is lost.
        fn _exit(status: i32) -> !;
    }

    /// Child half of `flush_reaches_stdout_eae62dec`. Written as a plain test so
    /// the harness can run it on its own; it does nothing during a normal run.
    #[test]
    fn write_then_flush_child_eae62dec() {
        if std::env::var_os(CHILD_ENV).is_none() {
            return;
        }

        let mut buffer = Buffer::stdout();
        // Short enough to stay in the internal buffer, so no automatic spill
        // happens before the explicit flush.
        buffer.write_all(MARKER.as_bytes()).unwrap();
        assert!(buffer.flush().is_ok());

        // Leave the process without letting `std` flush stdout's line buffer, so
        // the marker is only visible if `flush()` delivered it itself.
        unsafe { _exit(0) }
    }

    #[test]
    fn flush_reaches_stdout_eae62dec() {
        let output = Command::new(std::env::current_exe().unwrap())
            .arg("write_then_flush_child_eae62dec")
            .arg("--nocapture")
            .env(CHILD_ENV, "1")
            .output()
            .expect("failed to spawn the child test process");

        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains(MARKER),
            "flushing the buffered writer should have delivered the pending payload to stdout, \
             but the child process's stdout was: {stdout:?}"
        );
    }
}

#[cfg(test)]
mod buffer_write_34765559 {
    use std::io::Write;

    use tempfile::tempdir;

    use super::Buffer;

    /// `Buffer::write` must report the number of bytes it accepted *and* keep
    /// those bytes, so that writing to a file (e.g. via `-o`) actually stores
    /// the output instead of silently discarding it.
    #[test]
    fn buffer_write_retains_bytes_34765559() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("output.txt");

        let mut buffer = Buffer::new(false, Some(path.as_path()), false).unwrap();
        let written = buffer.write(b"hello").unwrap();
        buffer.flush().unwrap();

        // A non-empty write must be fully accepted...
        assert_eq!(written, b"hello".len(), "write() reported the wrong length");
        // ...and the written bytes must reach the destination.
        assert_eq!(
            std::fs::read(&path).unwrap(),
            b"hello",
            "write() did not store the bytes it claimed to accept"
        );
    }

    /// Several `write` calls must all be accepted and appended in order.
    #[test]
    fn buffer_write_appends_all_chunks_34765559() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("output.txt");

        let mut buffer = Buffer::new(false, Some(path.as_path()), false).unwrap();
        for chunk in [&b"hello"[..], &b" "[..], &b"world"[..]] {
            assert_eq!(buffer.write(chunk).unwrap(), chunk.len());
        }
        buffer.flush().unwrap();

        assert_eq!(std::fs::read(&path).unwrap(), b"hello world");
    }
}

#[cfg(test)]
mod buffer_write_a75724fa {
    use std::{
        fs::{self, File},
        io::Write,
        path::PathBuf,
    };

    use tempfile::{TempDir, tempdir};

    use super::Buffer;

    /// A file-backed `Buffer` plus the directory that stores its output. The
    /// directory is kept alive by the caller so the file can be read back.
    fn temp_buffer() -> (Buffer, TempDir, PathBuf) {
        let dir = tempdir().unwrap();
        let path = dir.path().join("output.txt");
        let buffer = Buffer::file(File::create(&path).unwrap());
        (buffer, dir, path)
    }

    /// `write` must report how many bytes it accepted, and those bytes must
    /// actually end up in the output.
    #[test]
    fn write_reports_bytes_accepted_a75724fa() {
        let (mut buffer, _dir, path) = temp_buffer();

        assert_eq!(buffer.write(b"hello").unwrap(), 5);

        buffer.flush().unwrap();
        drop(buffer);
        assert_eq!(fs::read(&path).unwrap(), b"hello");
    }

    /// A slice bigger than the internal buffer must also be reported (and
    /// stored) in full.
    #[test]
    fn write_large_slice_reports_full_length_a75724fa() {
        let (mut buffer, _dir, path) = temp_buffer();
        let data = vec![b'x'; 100_000];

        assert_eq!(buffer.write(&data).unwrap(), data.len());

        buffer.flush().unwrap();
        drop(buffer);
        assert_eq!(fs::read(&path).unwrap(), data);
    }

    /// Repeated writes accumulate; no byte is skipped or duplicated.
    #[test]
    fn successive_writes_append_a75724fa() {
        let (mut buffer, _dir, path) = temp_buffer();

        assert_eq!(buffer.write(b"abc").unwrap(), 3);
        assert_eq!(buffer.write(b"defg").unwrap(), 4);

        buffer.flush().unwrap();
        drop(buffer);
        assert_eq!(fs::read(&path).unwrap(), b"abcdefg");
    }

    /// `write_all` with a multi-byte slice terminates and stores every byte.
    #[test]
    fn write_all_multibyte_a75724fa() {
        let (mut buffer, _dir, path) = temp_buffer();

        buffer.write_all(b"abcdef").unwrap();

        buffer.flush().unwrap();
        drop(buffer);
        assert_eq!(fs::read(&path).unwrap(), b"abcdef");
    }
}

#[cfg(test)]
mod flush_1f2a7776 {
    use std::io::Write;

    use super::*;

    // `Buffer` is always buffered: `write_all` only stashes bytes in the
    // writer's buffer, and `flush` is the caller's only way to force them out
    // to the underlying destination before returning.
    #[test]
    fn flush_writes_buffered_bytes_to_the_destination_file_1f2a7776() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.txt");

        let mut buffer = Buffer::file(std::fs::File::create(&path).unwrap());

        let payload = b"buffered, not yet written\n";
        buffer.write_all(payload).unwrap();

        // The payload is shorter than the buffer capacity, so it is still
        // pending and nothing has reached the file yet.
        assert_eq!(std::fs::read(&path).unwrap(), Vec::<u8>::new());

        buffer.flush().unwrap();

        assert_eq!(std::fs::read(&path).unwrap(), payload.to_vec());
    }

    #[test]
    fn flush_empties_the_buffer_so_later_writes_append_in_order_1f2a7776() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.txt");

        let mut buffer = Buffer::file(std::fs::File::create(&path).unwrap());

        let first = b"first batch\n";
        let second = b"second batch\n";

        buffer.write_all(first).unwrap();
        buffer.flush().unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), first.to_vec());

        buffer.write_all(second).unwrap();
        // Only the first batch is visible: the second is still buffered.
        assert_eq!(std::fs::read(&path).unwrap(), first.to_vec());

        buffer.flush().unwrap();
        assert_eq!(
            std::fs::read(&path).unwrap(),
            [first.as_slice(), second.as_slice()].concat()
        );
    }
}

#[cfg(all(test, not(windows)))]
mod buffer_color_support_91a591f6 {
    use std::io::Write as _;

    use termcolor::{Color, ColorSpec, WriteColor};

    use super::Buffer;

    // On non-Windows platforms `Buffer` always wraps an `Ansi` sink, which emits SGR
    // escape sequences no matter where its bytes end up. Callers that probe color
    // support before styling output must therefore see `true` for every kind of buffer.
    #[test]
    fn buffer_streams_report_color_support_91a591f6() {
        for (name, buffer) in [
            ("stdout", Buffer::stdout()),
            ("stderr", Buffer::stderr()),
            ("redirect", Buffer::redirect()),
        ] {
            assert!(
                buffer.supports_color(),
                "a {name} buffer writes ANSI escapes, so it must report color support"
            );
        }
    }

    #[test]
    fn buffer_file_reports_the_color_support_it_actually_uses_91a591f6() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("output.txt");
        let mut buffer = Buffer::file(std::fs::File::create(&path).unwrap());

        assert!(
            buffer.supports_color(),
            "a file buffer emits ANSI escapes, so it must report color support"
        );

        // Writing plain output must not change the answer.
        buffer.print("plain\n").unwrap();
        assert!(
            buffer.supports_color(),
            "color support must be known before anything has been written"
        );

        let mut spec = ColorSpec::new();
        spec.set_fg(Some(Color::Red));
        buffer.set_color(&spec).unwrap();
        buffer.print("styled\n").unwrap();
        buffer.reset().unwrap();
        buffer.flush().unwrap();

        assert!(
            buffer.supports_color(),
            "writing colored output must not change the reported color support"
        );

        let written = std::fs::read_to_string(&path).unwrap();
        assert!(
            written.contains("\x1b[31m"),
            "expected a red SGR sequence in {written:?}"
        );
        assert!(
            written.contains("\x1b[0m"),
            "expected a reset sequence in {written:?}"
        );
        assert!(
            written.contains("styled"),
            "expected the styled text in {written:?}"
        );
    }
}

#[cfg(test)]
mod write_color_387280b0 {
    use std::{fs, io::Write as _, path::PathBuf};

    use termcolor::{Color, ColorSpec, WriteColor as _};

    use crate::utils::random_string;

    use super::Buffer;

    /// The SGR sequence that `WriteColor::reset` emits to stop coloring.
    const RESET: &str = "\x1b[0m";
    /// The SGR sequence that requests a red foreground.
    const RED: &str = "\x1b[31m";

    /// A per-test unique path under the session's temp directory.
    fn temp_path() -> PathBuf {
        let mut path = std::env::temp_dir();
        path.push(random_string());
        path
    }

    /// What a caller sees after `set_color(red)` + write + `reset()` + write.
    ///
    /// The second chunk must be plain: nothing may follow the reset sequence
    /// before it, and the reset sequence must actually be in the output.
    fn assert_before_and_after(out: &[u8]) {
        let text = String::from_utf8(out.to_vec()).expect("buffer output should be valid UTF-8");
        // `before` is red, then `reset()` closes the color, then `after` is plain.
        assert!(
            text.contains(&format!("{RED}before{RESET}after")),
            "output after reset() must be unstyled, got {text:?}"
        );

        let tail = text
            .rsplit_once(RESET)
            .map(|(_, tail)| tail)
            .unwrap_or_else(|| panic!("reset() emitted no {RESET:?} sequence, got {text:?}"));
        assert_eq!(tail, "after");
        assert!(
            !tail.contains('\x1b'),
            "a color escape leaked into the text written after reset(): {tail:?}"
        );
        assert!(
            text.contains(&format!("{RED}before")),
            "the text written before reset() should still be red, got {text:?}"
        );
    }

    #[test]
    fn reset_stops_coloring_a_file_buffer_387280b0() {
        let path = temp_path();
        let mut buffer =
            Buffer::file(fs::File::create(&path).expect("should create the temp output file"));

        buffer
            .set_color(ColorSpec::new().set_fg(Some(Color::Red)))
            .unwrap();
        buffer.write_all(b"before").unwrap();
        // The mutant returns `Ok(())` here without emitting anything, so do not
        // assert on the `Result` — assert on the bytes that reach the sink.
        let _ = buffer.reset();
        buffer.write_all(b"after").unwrap();
        buffer.flush().unwrap();
        drop(buffer);

        let out = fs::read(&path).expect("should read back the buffer output");
        let _ = fs::remove_file(&path);

        assert_before_and_after(&out);
    }

    #[test]
    fn reset_stops_coloring_through_buffer_print_387280b0() {
        let path = temp_path();
        // The higher-level entry point: `-o <file>` produces a file-backed
        // buffer and the payload goes out through `print`.
        let mut buffer =
            Buffer::new(false, Some(path.as_path()), false).expect("should open the output file");

        buffer
            .set_color(ColorSpec::new().set_fg(Some(Color::Red)))
            .unwrap();
        buffer.print("before").unwrap();
        buffer.reset().unwrap();
        buffer.print("after").unwrap();
        buffer.flush().unwrap();
        drop(buffer);

        let out = fs::read(&path).expect("should read back the buffer output");
        let _ = fs::remove_file(&path);

        assert_before_and_after(&out);
    }
}

#[cfg(test)]
mod write_all_large_6709eed1 {
    //! `Buffer::write_all` must actually store large payloads. A slice at least
    //! as big as the underlying `BufWriter`'s capacity is handed straight to the
    //! wrapped destination instead of being copied into the writer's own buffer,
    //! so these tests exercise the destination write path rather than the
    //! in-memory copy that small writes go through.

    use std::{
        fs::{self, File},
        io::Write,
    };

    use super::Buffer;

    /// Well past the 8 KiB default capacity of `BufWriter`, and mixed ASCII and
    /// multi-byte UTF-8 so a partial write is easy to notice.
    fn large_payload() -> Vec<u8> {
        let mut payload = String::new();
        while payload.len() < 32 * 1024 {
            payload.push_str("héllo wörld — 日本語 ");
        }
        payload.into_bytes()
    }

    /// Writing one large slice must put every byte in the output file, not merely
    /// report success. An empty `write_all` is a no-op that still succeeds.
    #[test]
    fn large_write_all_is_stored_in_the_output_file_6709eed1() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("output.txt");
        let payload = large_payload();

        {
            let mut buffer = Buffer::file(File::create(&path).unwrap());
            buffer.write_all(b"").unwrap();
            buffer.write_all(&payload).unwrap();
            buffer.flush().unwrap();
        }

        let out = fs::read(&path).unwrap();
        assert_eq!(
            out.len(),
            payload.len(),
            "write_all() claimed success but the output file holds {} of {} bytes",
            out.len(),
            payload.len()
        );
        assert_eq!(out, payload, "the stored bytes differ from the payload");
    }

    /// Several large `write_all` calls must all be observable, concatenated in
    /// call order and interleaved with a small (buffered) write.
    #[test]
    fn successive_large_write_all_calls_accumulate_6709eed1() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("output.txt");

        let first = vec![b'a'; 10_000];
        let second = "→ multibyte ✓ ".repeat(2_000).into_bytes();
        let third = b"tail".to_vec();

        let mut expected = Vec::new();
        {
            let mut buffer = Buffer::file(File::create(&path).unwrap());
            for chunk in [&first, &second, &third] {
                buffer.write_all(chunk).unwrap();
                expected.extend_from_slice(chunk);
            }
            buffer.flush().unwrap();
        }

        let out = fs::read(&path).unwrap();
        assert_eq!(
            out, expected,
            "sequential write_all() calls did not append their bytes in order"
        );
    }

    /// A large `write_all` goes straight to the destination, so a destination
    /// that rejects writes must surface an error instead of a false `Ok(())`.
    #[test]
    fn large_write_all_surfaces_destination_errors_6709eed1() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("readonly.txt");
        fs::write(&path, b"existing").unwrap();

        // Opened read-only: every write to it must fail.
        let file = File::open(&path).unwrap();
        let mut buffer = Buffer::file(file);
        let payload = large_payload();

        let result = buffer.write_all(&payload);
        assert!(
            result.is_err(),
            "write_all() to a read-only destination reported success"
        );
        drop(buffer);

        assert_eq!(fs::read(&path).unwrap(), b"existing");
        fs::remove_file(&path).unwrap();
    }
}
