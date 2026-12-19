use std::{
    fs::{self, OpenOptions},
    io::Write,
};

use predicates::str::contains;
use tempfile::tempdir;

use crate::prelude::*;

#[test]
fn download() {
    let dir = tempdir().unwrap();
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            .body("file contents\n".into())
            .unwrap()
    });

    let outfile = dir.path().join("outfile");
    get_command()
        .arg("--download")
        .arg("--output")
        .arg(&outfile)
        .arg(server.base_url())
        .assert()
        .success();
    assert_eq!(fs::read_to_string(&outfile).unwrap(), "file contents\n");
}

#[test]
fn accept_encoding_not_modifiable_in_download_mode() {
    let server = server::http(|req| async move {
        assert_eq!(req.headers()["accept-encoding"], "identity");
        hyper::Response::builder()
            .body(r#"{"ids":[1,2,3]}"#.into())
            .unwrap()
    });

    let dir = tempdir().unwrap();
    get_command()
        .current_dir(&dir)
        .args([&server.base_url(), "--download", "accept-encoding:gzip"])
        .assert()
        .success();
}

#[test]
fn download_generated_filename() {
    let dir = tempdir().unwrap();
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            .header("Content-Type", "application/json")
            .body("file".into())
            .unwrap()
    });

    get_command()
        .args(["--download", &server.url("/foo/bar/")])
        .current_dir(&dir)
        .assert()
        .success();

    get_command()
        .args(["--download", &server.url("/foo/bar/")])
        .current_dir(&dir)
        .assert()
        .success();

    assert_eq!(
        fs::read_to_string(dir.path().join("bar.json")).unwrap(),
        "file"
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("bar.json-1")).unwrap(),
        "file"
    );
}

#[test]
fn download_supplied_filename() {
    let dir = tempdir().unwrap();
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            .header("Content-Disposition", r#"attachment; filename="foo.bar""#)
            .body("file".into())
            .unwrap()
    });

    get_command()
        .args(["--download", &server.base_url()])
        .current_dir(&dir)
        .assert()
        .success();
    assert_eq!(
        fs::read_to_string(dir.path().join("foo.bar")).unwrap(),
        "file"
    );
}

#[test]
fn download_supplied_unicode_filename() {
    let dir = tempdir().unwrap();
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            .header("Content-Disposition", r#"attachment; filename="😀.bar""#)
            .body("file".into())
            .unwrap()
    });

    get_command()
        .args(["--download", &server.base_url()])
        .current_dir(&dir)
        .assert()
        .success();
    assert_eq!(
        fs::read_to_string(dir.path().join("😀.bar")).unwrap(),
        "file"
    );
}

#[test]
fn download_support_filename_rfc_5987() {
    let dir = tempdir().unwrap();
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            .header(
                "Content-Disposition",
                r#"attachment; filename*=UTF-8''abcd1234.txt"#,
            )
            .body("file".into())
            .unwrap()
    });

    get_command()
        .args(["--download", &server.base_url()])
        .current_dir(&dir)
        .assert()
        .success();
    assert_eq!(
        fs::read_to_string(dir.path().join("abcd1234.txt")).unwrap(),
        "file"
    );
}
#[test]
fn download_support_filename_rfc_5987_percent_encoded() {
    let dir = tempdir().unwrap();
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            .header(
                "Content-Disposition",
                r#"attachment; filename*=UTF-8''%E6%B5%8B%E8%AF%95.txt"#,
            )
            .body("file".into())
            .unwrap()
    });

    get_command()
        .args(["--download", &server.base_url()])
        .current_dir(&dir)
        .assert()
        .success();
    assert_eq!(
        fs::read_to_string(dir.path().join("测试.txt")).unwrap(),
        "file"
    );
}

#[test]
fn download_support_filename_rfc_5987_percent_encoded_with_iso_8859_1() {
    let dir = tempdir().unwrap();
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            .header(
                "Content-Disposition",
                r#"attachment; filename*=iso-8859-1'en'%A3%20rates.txt"#,
            )
            .body("file".into())
            .unwrap()
    });

    get_command()
        .args(["--download", &server.base_url()])
        .current_dir(&dir)
        .assert()
        .success();
    assert_eq!(
        fs::read_to_string(dir.path().join("£ rates.txt")).unwrap(),
        "file"
    );
}

#[test]
fn download_filename_star_with_high_priority() {
    let dir = tempdir().unwrap();
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            .header(
                "Content-Disposition",
                r#"attachment; filename="fallback.txt"; filename*=UTF-8''%E6%B5%8B%E8%AF%95.txt"#,
            )
            .body("file".into())
            .unwrap()
    });

    get_command()
        .args(["--download", &server.base_url()])
        .current_dir(&dir)
        .assert()
        .success();
    assert_eq!(
        fs::read_to_string(dir.path().join("测试.txt")).unwrap(),
        "file"
    );
}

#[test]
fn download_supplied_unquoted_filename() {
    let dir = tempdir().unwrap();
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            .header("Content-Disposition", r#"attachment; filename=foo bar baz"#)
            .body("file".into())
            .unwrap()
    });

    get_command()
        .args(["--download", &server.base_url()])
        .current_dir(&dir)
        .assert()
        .success();
    assert_eq!(
        fs::read_to_string(dir.path().join("foo bar baz")).unwrap(),
        "file"
    );
}

#[test]
fn download_filename_with_directory_traversal() {
    let dir = tempdir().unwrap();
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            .header(
                "Content-Disposition",
                r#"attachment; filename="foo/baz/bar""#,
            )
            .body("file".into())
            .unwrap()
    });

    get_command()
        .args(["--download", &server.base_url()])
        .current_dir(&dir)
        .assert()
        .success();
    assert_eq!(
        fs::read_to_string(dir.path().join("foo_baz_bar")).unwrap(),
        "file"
    );
}

#[cfg(windows)]
#[test]
fn download_filename_with_windows_directory_traversal() {
    let dir = tempdir().unwrap();
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            .header(
                "Content-Disposition",
                r#"attachment; filename="foo\baz\bar""#,
            )
            .body("file".into())
            .unwrap()
    });

    get_command()
        .args(["--download", &server.base_url()])
        .current_dir(&dir)
        .assert()
        .success();
    assert_eq!(
        fs::read_to_string(dir.path().join("foo_baz_bar")).unwrap(),
        "file"
    );
}

// TODO: test implicit download filenames
// For this we have to pretend the output is a tty
// This intersects with both #41 and #59

#[test]
fn it_can_resume_a_download() {
    let server = server::http(|req| async move {
        assert_eq!(req.headers()[hyper::header::RANGE], "bytes=5-");

        hyper::Response::builder()
            .status(206)
            .header(hyper::header::CONTENT_RANGE, "bytes 5-11/12")
            .body(" world\n".into())
            .unwrap()
    });

    let dir = tempfile::tempdir().unwrap();
    let filename = dir.path().join("input.txt");
    OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&filename)
        .unwrap()
        .write_all(b"Hello")
        .unwrap();

    get_command()
        .arg("--download")
        .arg("--continue")
        .arg("--output")
        .arg(&filename)
        .arg(server.base_url())
        .assert()
        .success();

    assert_eq!(fs::read_to_string(&filename).unwrap(), "Hello world\n");
}

// `download_file` reports the size of the part it transferred in this run, not the
// size of the whole file: for a resume that means the bytes in this response only.
#[test]
fn it_reports_only_the_resumed_bytes_eee2d027() {
    let server = server::http(|req| async move {
        assert_eq!(req.headers()[hyper::header::RANGE], "bytes=5-");

        hyper::Response::builder()
            .status(206)
            .header(hyper::header::CONTENT_RANGE, "bytes 5-11/12")
            .body(" world\n".into())
            .unwrap()
    });

    let dir = tempfile::tempdir().unwrap();
    let filename = dir.path().join("input.txt");
    OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&filename)
        .unwrap()
        .write_all(b"Hello")
        .unwrap();

    // The response carries 7 of the file's 12 bytes; only those 7 were downloaded now.
    get_command()
        .arg("--download")
        .arg("--continue")
        .args(["--output", filename.to_str().unwrap()])
        .arg(server.base_url())
        .assert()
        .success()
        .stderr(contains("Downloading 7 B to"))
        .stderr(contains("Done. 7 B"));

    assert_eq!(fs::read_to_string(&filename).unwrap(), "Hello world\n");
}

// Same accounting with a non-trivial offset and payload, so an off-by-sign in the
// subtrahend shows up as a wildly different reported size.
#[test]
fn it_reports_only_the_resumed_bytes_with_larger_offset_eee2d027() {
    let body = "x".repeat(900);
    let payload = body.clone();
    let server = server::http(move |req| {
        let body = payload.clone();
        async move {
            assert_eq!(req.headers()[hyper::header::RANGE], "bytes=5-");

            hyper::Response::builder()
                .status(206)
                .header(hyper::header::CONTENT_RANGE, "bytes 5-904/905")
                .body(body.into())
                .unwrap()
        }
    });

    let dir = tempfile::tempdir().unwrap();
    let filename = dir.path().join("big.txt");
    OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&filename)
        .unwrap()
        .write_all(b"Hello")
        .unwrap();

    get_command()
        .arg("--download")
        .arg("--continue")
        .args(["--output", filename.to_str().unwrap()])
        .arg(server.base_url())
        .assert()
        .success()
        .stderr(contains("Done. 900 B"));

    let written = fs::read_to_string(&filename).unwrap();
    assert_eq!(written.len(), 905);
    assert!(written.starts_with("Hello"));
    assert_eq!(&written[5..], body);
}

#[test]
fn it_can_resume_a_download_with_one_byte() {
    let server = server::http(|req| async move {
        assert_eq!(req.headers()[hyper::header::RANGE], "bytes=5-");

        hyper::Response::builder()
            .status(206)
            .header(hyper::header::CONTENT_RANGE, "bytes 5-5/6")
            .body("!".into())
            .unwrap()
    });

    let dir = tempfile::tempdir().unwrap();
    let filename = dir.path().join("input.txt");
    OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&filename)
        .unwrap()
        .write_all(b"Hello")
        .unwrap();

    get_command()
        .arg("--download")
        .arg("--continue")
        .arg("--output")
        .arg(&filename)
        .arg(server.base_url())
        .assert()
        .success();

    assert_eq!(fs::read_to_string(&filename).unwrap(), "Hello!");
}

#[test]
fn it_rejects_incorrect_content_range_headers() {
    let server = server::http(|req| async move {
        assert_eq!(req.headers()[hyper::header::RANGE], "bytes=5-");

        hyper::Response::builder()
            .status(206)
            .header(hyper::header::CONTENT_RANGE, "bytes 6-10/11")
            .body("world\n".into())
            .unwrap()
    });

    let dir = tempfile::tempdir().unwrap();
    let filename = dir.path().join("input.txt");
    OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&filename)
        .unwrap()
        .write_all(b"Hello")
        .unwrap();

    get_command()
        .arg("--download")
        .arg("--continue")
        .arg("--output")
        .arg(&filename)
        .arg(server.base_url())
        .assert()
        .failure()
        .stderr(contains("Content-Range has wrong start"));
}

#[test]
fn it_refuses_to_combine_continue_and_range() {
    let server = server::http(|req| async move {
        assert_eq!(req.headers()[hyper::header::RANGE], "bytes=20-30");

        hyper::Response::builder()
            .status(206)
            .header(hyper::header::CONTENT_RANGE, "bytes 20-30/100")
            .body("lorem ipsum".into())
            .unwrap()
    });

    let dir = tempfile::tempdir().unwrap();
    let filename = dir.path().join("input.txt");
    OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&filename)
        .unwrap()
        .write_all(b"Hello")
        .unwrap();

    get_command()
        .arg("--download")
        .arg("--continue")
        .arg("--output")
        .arg(&filename)
        .arg(server.base_url())
        .arg("Range:bytes=20-30")
        .assert()
        .success()
        .stderr(contains("warning: --continue can't be used with"));

    assert_eq!(fs::read_to_string(&filename).unwrap(), "lorem ipsum");
}

#[test]
fn error_code_416_is_ignored_when_resuming_download() {
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            .status(416)
            .header(hyper::header::CONTENT_TYPE, "image/png")
            .body("".into())
            .unwrap()
    });

    let tempdir = tempfile::tempdir().unwrap();
    let filename = tempdir.path().join("downloaded_file.png");
    OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&filename)
        .unwrap()
        .write_all(b"Hello")
        .unwrap();

    let download_complete_message = format!(
        "Download {:?} is already complete",
        filename.to_str().unwrap()
    );

    get_command()
        .arg(server.base_url())
        .arg("--download")
        .arg("--continue")
        .args(["--output", filename.to_str().unwrap()])
        .assert()
        .success()
        .code(0)
        .stderr(contains("416"))
        .stderr(contains(download_complete_message));
}

#[test]
fn error_code_416_is_not_ignored_when_not_resuming_download() {
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            .status(416)
            .header(hyper::header::CONTENT_TYPE, "image/png")
            .body("".into())
            .unwrap()
    });

    let filename = "downloaded_file.png";
    get_command()
        .arg(server.base_url())
        .arg("--download")
        .args(["--output", filename])
        .assert()
        .failure()
        .code(4)
        .stderr(contains("416"));

    assert_eq!(fs::exists(filename).unwrap(), false);
}

// Only the resume path is testable: hyper won't serve a body shorter than its own
// Content-Length, and the client would reject it before we compare lengths.
#[test]
fn it_errors_on_incomplete_download_when_resuming() {
    let server = server::http(|req| async move {
        assert_eq!(req.headers()[hyper::header::RANGE], "bytes=5-");

        // Promises 7 more bytes but only sends 4 of them.
        hyper::Response::builder()
            .status(206)
            .header(hyper::header::CONTENT_RANGE, "bytes 5-11/12")
            .body(" wor".into())
            .unwrap()
    });

    let dir = tempfile::tempdir().unwrap();
    let filename = dir.path().join("input.txt");
    OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&filename)
        .unwrap()
        .write_all(b"Hello")
        .unwrap();

    get_command()
        .arg("--download")
        .arg("--continue")
        .arg("--output")
        .arg(&filename)
        .arg(server.base_url())
        .assert()
        .failure()
        .code(1)
        .stderr(contains("Interrupted."))
        .stderr(contains(
            "\n\nxh: error: Incomplete download: size=12; downloaded=9",
        ));

    assert_eq!(fs::read_to_string(&filename).unwrap(), "Hello wor");
}

#[test]
fn it_errors_on_incomplete_download_when_resuming_quietly() {
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            .status(206)
            .header(hyper::header::CONTENT_RANGE, "bytes 5-11/12")
            .body(" wor".into())
            .unwrap()
    });

    let dir = tempfile::tempdir().unwrap();
    let filename = dir.path().join("input.txt");
    OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&filename)
        .unwrap()
        .write_all(b"Hello")
        .unwrap();

    get_command()
        .arg("--download")
        .arg("--continue")
        .arg("--quiet")
        .arg("--output")
        .arg(&filename)
        .arg(server.base_url())
        .assert()
        .failure()
        .code(1)
        .stderr(contains("Incomplete download: size=12; downloaded=9"));
}

// In download mode the buffer writes to stderr, which xh always treats as a
// terminal, so the display mode (and with it, whether the printed headers are
// colorized) is decided by `Buffer::guess_pretty`. `NO_COLOR` only takes effect
// when it holds a non-empty value; an empty `NO_COLOR` is treated as unset and
// `TERM` decides instead. Both sides of that check are user-visible: with
// `NO_COLOR=1` the date and header names must come out plain, with an empty
// `NO_COLOR` and a color-capable `TERM` they must carry ANSI escapes.
#[test]
fn download_output_coloring_follows_no_color_6a653a78() {
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            .header(hyper::header::CONTENT_TYPE, "application/octet-stream")
            .body("file contents\n".into())
            .unwrap()
    });

    let dir = tempfile::tempdir().unwrap();

    // Neither pretend-terminal nor pretend-color, so the display mode comes from
    // the real environment variables and the terminal-ness of the buffer.
    let run = |no_color: &str, outfile: &std::path::Path| {
        let stderr = redirecting_command()
            .env_remove("NO_COLOR")
            .env_remove("TERM")
            .env_remove("XH_TEST_MODE_COLOR")
            .env_remove("XH_TEST_MODE_TERM")
            .env("NO_COLOR", no_color)
            .env("TERM", "xterm-256color")
            .arg("--download")
            .arg("--output")
            .arg(outfile)
            .arg(server.base_url())
            .assert()
            .success()
            .get_output()
            .stderr
            .clone();
        assert_eq!(fs::read_to_string(outfile).unwrap(), "file contents\n");
        String::from_utf8(stderr).unwrap()
    };

    let no_color_set = run("1", &dir.path().join("no_color_set"));
    assert!(
        no_color_set.contains("Content-Length"),
        "expected the response headers on stderr, got {no_color_set:?}"
    );
    assert!(
        !no_color_set.contains('\u{1b}'),
        "NO_COLOR is set to a non-empty value, so the output must be plain, \
         but it contains ANSI escapes: {no_color_set:?}"
    );

    let no_color_empty = run("", &dir.path().join("no_color_empty"));
    assert!(
        no_color_empty.contains("Content-Length"),
        "expected the response headers on stderr, got {no_color_empty:?}"
    );
    assert!(
        no_color_empty.contains('\u{1b}'),
        "an empty NO_COLOR counts as unset and TERM is color-capable, so the \
         output must be colorized: {no_color_empty:?}"
    );
}

// The server advertises the exact size of the body, so the download is not of
// unknown length: the size is announced up front instead of a bare spinner.
#[test]
fn download_reports_known_size_b7586034() {
    let dir = tempdir().unwrap();
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            .header(hyper::header::CONTENT_LENGTH, "12")
            .body("Hello world\n".into())
            .unwrap()
    });

    let outfile = dir.path().join("outfile");
    get_command()
        .arg("--download")
        .arg("--output")
        .arg(&outfile)
        .arg(server.base_url())
        .assert()
        .success()
        .stderr(contains("Downloading 12 B to"))
        .stderr(contains("Done. 12 B"));

    assert_eq!(fs::read_to_string(&outfile).unwrap(), "Hello world\n");
}

// When the generated file name can't be created for a reason other than "this path
// already exists" (here the server supplies an empty file name, so the OS answers
// "No such file or directory"), xh must surface that real error instead of treating
// it as a name collision and silently inventing an alternate name like "-1".
#[test]
fn download_uncreatable_file_reports_real_error_a8084048() {
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            // An empty filename* parameter yields an empty file name.
            .header(
                hyper::header::CONTENT_DISPOSITION,
                "attachment; filename*=UTF-8''",
            )
            .body("file contents\n".into())
            .unwrap()
    });

    let dir = tempdir().unwrap();

    get_command()
        .arg("--download")
        .arg(server.base_url())
        .current_dir(&dir)
        .assert()
        .failure()
        .stderr(contains("No such file or directory"));

    // No alternate name ("-1", "-2", ...) may be invented and written instead.
    let names: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, Vec::<std::ffi::OsString>::new());
}

// Control for the test above: a genuinely pre-existing file name still falls back to
// an alternate name, so the already-exists branch itself is exercised.
#[test]
fn download_into_taken_filename_uses_alternate_name_a8084048() {
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            .header(
                hyper::header::CONTENT_DISPOSITION,
                r#"attachment; filename="taken.txt""#,
            )
            .body("new contents\n".into())
            .unwrap()
    });

    let dir = tempdir().unwrap();
    fs::write(dir.path().join("taken.txt"), "old contents\n").unwrap();

    get_command()
        .arg("--download")
        .arg(server.base_url())
        .current_dir(&dir)
        .assert()
        .success();

    assert_eq!(
        fs::read_to_string(dir.path().join("taken.txt")).unwrap(),
        "old contents\n"
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("taken.txt-1")).unwrap(),
        "new contents\n"
    );
}

/// A completed download must summarize itself with the elapsed time and the
/// resulting rate, e.g. `Done. 14 B in 0.00042s (33.34 MB/s)`. A download that
/// actually transferred bytes always took some (non-zero) amount of time, so the
/// timing form of the summary is the one that must be printed.
#[test]
fn download_summary_reports_elapsed_time_23d2b374() {
    let dir = tempdir().unwrap();
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            .header("Content-Disposition", r#"attachment; filename="timed.bin""#)
            .header(hyper::header::CONTENT_LENGTH, "14")
            .body("file contents\n".into())
            .unwrap()
    });

    get_command()
        .args(["--download", &server.base_url()])
        .current_dir(&dir)
        .assert()
        .success()
        // Announcement and summary are separate lines; the summary carries the timing.
        .stderr(contains("Downloading 14 B to \"timed.bin\""))
        .stderr(contains("Done. 14 B in "))
        .stderr(contains("/s)"));

    assert_eq!(
        fs::read_to_string(dir.path().join("timed.bin")).unwrap(),
        "file contents\n"
    );
}
