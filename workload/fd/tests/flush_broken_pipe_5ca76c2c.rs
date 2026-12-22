//! `fd` must not report success while dropping output it could not deliver.
//!
//! The receiver buffers the paths it prints in a `BufWriter` on top of stdout, so
//! a destination that fails only once the buffer is flushed (a reader that is
//! already gone) surfaces exactly at `ReceiverBuffer::flush`. If that flush
//! becomes a no-op, the error is swallowed, the buffered paths are silently
//! discarded when the `BufWriter` is dropped, and `fd` exits successfully even
//! though not a single path reached the user.

#![cfg(unix)]

mod flush_broken_pipe_5ca76c2c {
    use std::fs;
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixStream;
    use std::path::Path;
    use std::process::{Command, Output, Stdio};

    const FD_EXE: &str = env!("CARGO_BIN_EXE_fd");

    const EXPECTED: &[&str] = &["a.foo", "b.foo", "c.foo"];

    fn create_fixture() -> tempfile::TempDir {
        let temp_dir = tempfile::Builder::new()
            .prefix("fd-flush-tests")
            .tempdir()
            .expect("temporary directory");
        for name in EXPECTED {
            fs::File::create(temp_dir.path().join(name)).expect("create fixture file");
        }
        temp_dir
    }

    /// A search whose whole output comfortably fits into the output buffer.
    fn fd_search(dir: &Path, max_buffer_time: &str) -> Command {
        let mut cmd = Command::new(FD_EXE);
        cmd.current_dir(dir)
            // No user specific global ignore file and a predictable color setup
            .env("LS_COLORS", "")
            .args(["--no-global-ignore-file", "--color=never"])
            .args(["--max-buffer-time", max_buffer_time])
            .arg("foo");
        cmd
    }

    fn lines(output: &Output) -> Vec<String> {
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(|line| line.to_string())
            .collect()
    }

    /// Run the search with stdout connected to a socket whose peer is already
    /// closed, so that the very first write (the flush of the output buffer)
    /// fails. Nothing of the output can reach the user.
    fn run_with_dropped_destination(dir: &Path, max_buffer_time: &str) -> Output {
        let (destination, reader) = UnixStream::pair().expect("could not create a socket pair");
        drop(reader);

        fd_search(dir, max_buffer_time)
            .stdout(Stdio::from(OwnedFd::from(destination)))
            .stderr(Stdio::piped())
            .output()
            .expect("could not run fd")
    }

    #[test]
    fn undeliverable_output_is_reported_as_failure_5ca76c2c() {
        let fixture = create_fixture();

        // Baseline: the very same search delivers every path to a live destination.
        let delivered = fd_search(fixture.path(), "600000")
            .output()
            .expect("could not run fd with a live destination");
        assert!(
            delivered.status.success(),
            "fd failed on a working destination: {:?}",
            delivered.status
        );
        let expected: Vec<String> = EXPECTED.iter().map(|s| s.to_string()).collect();
        assert_eq!(
            lines(&delivered),
            expected,
            "fd did not deliver the complete result list to a working destination"
        );

        // Now the same search, but with a destination that is gone before fd
        // writes anything: the buffered paths cannot be delivered at all.
        let lost = run_with_dropped_destination(fixture.path(), "600000");
        assert!(
            !lost.status.success(),
            "fd claimed success (exit status {:?}) although none of its {} buffered paths \
             could be delivered to the output; a run must not silently report success while \
             dropping its output.\nstderr:\n{}",
            lost.status.code(),
            EXPECTED.len(),
            String::from_utf8_lossy(&lost.stderr)
        );
    }

    /// The same guarantee while streaming, i.e. when the receiver flushes to the
    /// output after each batch instead of only once at the end of the search.
    #[test]
    fn undeliverable_streamed_output_is_reported_as_failure_5ca76c2c() {
        let fixture = create_fixture();

        // `--max-buffer-time 0` puts the receiver into streaming mode immediately.
        let dropped = run_with_dropped_destination(fixture.path(), "0");
        assert!(
            !dropped.status.success(),
            "fd claimed success (exit status {:?}) although its streamed output could not be \
             delivered; a run must not silently report success while dropping its output.\n\
             stderr:\n{}",
            dropped.status.code(),
            String::from_utf8_lossy(&dropped.stderr)
        );
    }
}
