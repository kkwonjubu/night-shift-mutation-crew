use std::{fs::OpenOptions, io::Read as _};

use hyper::header::HeaderValue;
use predicates::str::contains;

use crate::prelude::*;
use std::io::Write;

fn zlib_decode(bytes: Vec<u8>) -> std::io::Result<String> {
    let mut z = flate2::read::ZlibDecoder::new(&bytes[..]);
    let mut s = String::new();
    z.read_to_string(&mut s)?;
    Ok(s)
}

fn server() -> server::Server {
    server::http(|req| async move {
        match req.uri().path() {
            "/deflate" => {
                assert_eq!(
                    req.headers().get(hyper::header::CONTENT_ENCODING),
                    Some(HeaderValue::from_static("deflate")).as_ref()
                );

                let compressed_body = req.body().await;
                let body = zlib_decode(compressed_body).unwrap();
                hyper::Response::builder()
                    .header("date", "N/A")
                    .header("Content-Type", "text/plain")
                    .body(body.into())
                    .unwrap()
            }
            "/normal" => {
                assert_eq!(req.headers().get(hyper::header::CONTENT_ENCODING), None);

                let body = req.body_as_string().await;
                hyper::Response::builder()
                    .header("date", "N/A")
                    .header("Content-Type", "text/plain")
                    .body(body.into())
                    .unwrap()
            }
            _ => panic!("unknown path"),
        }
    })
}

#[test]
fn compress_request_body_json() {
    let server = server();

    get_command()
        .arg(format!("{}/deflate", server.base_url()))
        .args([
            &format!("key={}", "1".repeat(1000)),
            "-x",
            "-j",
            "--pretty=none",
        ])
        .assert()
        .stdout(indoc::formatdoc! {r#"
            HTTP/1.1 200 OK
            Date: N/A
            Content-Type: text/plain
            Content-Length: 1010

            {{"key":"{c}"}}
        "#, c = "1".repeat(1000),});
}

#[test]
fn compress_request_body_form() {
    let server = server();

    get_command()
        .arg(format!("{}/deflate", server.base_url()))
        .args([
            &format!("key={}", "1".repeat(1000)),
            "-x",
            "-x",
            "-f",
            "--pretty=none",
        ])
        .assert()
        .stdout(indoc::formatdoc! {r#"
            HTTP/1.1 200 OK
            Date: N/A
            Content-Type: text/plain
            Content-Length: 1004

            key={c}
        "#, c = "1".repeat(1000),});
}

#[test]
fn skip_compression_when_compression_ratio_is_negative() {
    let server = server();
    get_command()
        .arg(format!("{}/normal", server.base_url()))
        .args([&format!("key={}", "1"), "-x", "-f", "--pretty=none"])
        .assert()
        .stdout(indoc::formatdoc! {r#"
            HTTP/1.1 200 OK
            Date: N/A
            Content-Type: text/plain
            Content-Length: 5

            key={c}
        "#, c = "1"});
}

#[test]
fn test_compress_force_with_negative_ratio() {
    let server = server();
    get_command()
        .arg(format!("{}/deflate", server.base_url()))
        .args([&format!("key={}", "1"), "-xx", "-f", "--pretty=none"])
        .assert()
        .stdout(indoc::formatdoc! {r#"
            HTTP/1.1 200 OK
            Date: N/A
            Content-Type: text/plain
            Content-Length: 5

            key={c}
        "#, c = "1"});
}

#[test]
fn dont_compress_request_body_if_content_encoding_have_value() {
    let server = server::http(|req| async move {
        assert_eq!(
            req.headers().get(hyper::header::CONTENT_ENCODING),
            Some(HeaderValue::from_static("identity")).as_ref()
        );

        let body = req.body_as_string().await;
        hyper::Response::builder()
            .header("date", "N/A")
            .header("Content-Type", "text/plain")
            .body(body.into())
            .unwrap()
    });
    get_command()
        .arg(format!("{}/", server.base_url()))
        .args([
            &format!("key={}", "1".repeat(1000)),
            "content-encoding:identity",
            "-xx",
            "-f",
            "--pretty=none",
        ])
        .assert()
        .stdout(indoc::formatdoc! {r#"
            HTTP/1.1 200 OK
            Date: N/A
            Content-Type: text/plain
            Content-Length: 1004

            key={c}
        "#, c = "1".repeat(1000),})
        .stderr(contains( "warning: --compress can't be used with a 'Content-Encoding:' header. --compress will be disabled."))
        .success()
        ;
}

#[test]
fn compress_body_from_file() {
    let server = server::http(|req| async move {
        assert_eq!(
            req.headers().get(hyper::header::CONTENT_ENCODING),
            Some(HeaderValue::from_static("deflate")).as_ref()
        );
        assert_eq!("Hello world\n", zlib_decode(req.body().await).unwrap());
        hyper::Response::default()
    });

    let dir = tempfile::tempdir().unwrap();
    let filename = dir.path().join("input.txt");
    OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&filename)
        .unwrap()
        .write_all(b"Hello world\n")
        .unwrap();

    get_command()
        .arg(server.base_url())
        .arg("-xx")
        .arg(format!("@{}", filename.to_string_lossy()))
        .assert()
        .success();
}

#[test]
fn compress_body_from_file_unless_compress_rate_less_1() {
    let server = server::http(|req| async move {
        assert_eq!(req.headers().get(hyper::header::CONTENT_ENCODING), None);
        assert_eq!("Hello world\n", req.body_as_string().await);
        hyper::Response::default()
    });

    let dir = tempfile::tempdir().unwrap();
    let filename = dir.path().join("input.txt");
    OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&filename)
        .unwrap()
        .write_all(b"Hello world\n")
        .unwrap();

    get_command()
        .arg(server.base_url())
        .arg("-x")
        .arg(format!("@{}", filename.to_string_lossy()))
        .assert()
        .success();
}

/// Length of `bytes` once zlib-compressed the same way xh compresses request
/// bodies.
fn deflated_len(bytes: &[u8]) -> usize {
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), Default::default());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap().len()
}

/// A deterministic body whose zlib-compressed size is *exactly* its uncompressed
/// size, i.e. the exact boundary of the "only send the compressed body if it is
/// strictly smaller" rule.
fn equal_size_payload() -> Vec<u8> {
    for seed in 1..8u64 {
        let mut state = seed;
        let base: Vec<u8> = (0..32)
            .map(|_| {
                state = state
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                (state >> 33) as u8
            })
            .collect();
        for padding in 0..600usize {
            let mut candidate = base.clone();
            candidate.extend(std::iter::repeat(b'a').take(padding));
            if deflated_len(&candidate) == candidate.len() {
                return candidate;
            }
        }
    }
    panic!("could not find a body whose compressed size equals its uncompressed size");
}

#[test]
fn dont_compress_when_compressed_size_equals_body_size_b3b63d0f() {
    // Compression saves nothing here, so the body must be sent as-is, without a
    // Content-Encoding header, exactly as when compression makes the body bigger.
    let payload = equal_size_payload();
    assert_eq!(
        deflated_len(&payload),
        payload.len(),
        "payload must sit exactly on the boundary"
    );

    let expected_payload = payload.clone();
    let server = server::http(move |req| {
        let expected_payload = expected_payload.clone();
        async move {
            let encoding = match req.headers().get(hyper::header::CONTENT_ENCODING) {
                Some(value) => format!("content-encoding: {}", value.to_str().unwrap()),
                None => "content-encoding: none".to_string(),
            };
            let body = req.body().await;
            let unchanged = body == expected_payload;
            hyper::Response::builder()
                .header("date", "N/A")
                .header("Content-Type", "text/plain")
                .body(format!("{encoding} unchanged={unchanged} len={}", body.len()).into())
                .unwrap()
        }
    });

    let dir = tempfile::tempdir().unwrap();
    let filename = dir.path().join("input.bin");
    std::fs::write(&filename, &payload).unwrap();

    get_command()
        .arg(server.base_url())
        .args(["-x", "--pretty=none"])
        .arg(format!("@{}", filename.to_string_lossy()))
        .assert()
        .stdout(contains(format!(
            "content-encoding: none unchanged=true len={}",
            payload.len()
        )))
        .success();
}

#[test]
fn test_cannot_combine_compress_with_multipart() {
    get_command()
        .arg(format!("{}/deflate", ""))
        .args(["--multipart", "-x", "a=1"])
        .assert()
        .failure()
        .stderr(contains(
            "the argument '--multipart' cannot be used with '--compress...'",
        ));
}
