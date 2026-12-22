//! `--follow` must keep a `HEAD` request a `HEAD` request across 301/302/303
//! redirects.
//!
//! A `HEAD` request carries no body, so a redirect has to keep the method as-is
//! and must not turn the request into a body-carrying `GET`. These tests are
//! fully black-box: the local server reports the method it was actually asked
//! for, and the final response echoes it back, so a client that rewrites the
//! method is visible both on the wire and in what the user is shown.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// What the "target" endpoint returns for a request that carries a body.
const TARGET_BODY: &str = "target-body\n";

/// A tiny HTTP/1.1 server that logs `(method, path)` for every request and
/// answers `/start302`, `/start303` and `/start307` with a redirect to
/// `/target`. `/target` echoes the observed method in `X-Received-Method` and
/// sends a body only when the request method can have one.
struct RedirectServer {
    addr: SocketAddr,
    seen: Arc<Mutex<Vec<(String, String)>>>,
    handle: Option<JoinHandle<()>>,
}

impl RedirectServer {
    /// Start a server that serves `expected_requests` requests (2 per run).
    fn start(expected_requests: usize) -> Self {
        let listener =
            TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0))).expect("bind to loopback");
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen_thread = Arc::clone(&seen);
        let handle = thread::spawn(move || {
            let mut served = 0;
            while served < expected_requests {
                let (mut stream, _) = match listener.accept() {
                    Ok(conn) => conn,
                    Err(_) => break,
                };
                let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                // A connection that sends no request is the wake-up ping used
                // by `finish()` when xh never made all its requests.
                let Some(request_line) = read_request_line(&mut stream) else {
                    break;
                };
                let mut parts = request_line.split(' ');
                let method = parts.next().unwrap_or_default().to_string();
                let path = parts.next().unwrap_or_default().to_string();
                seen_thread
                    .lock()
                    .unwrap()
                    .push((method.clone(), path.clone()));
                let _ = respond(&mut stream, &method, &path);
                served += 1;
            }
        });
        Self {
            addr,
            seen,
            handle: Some(handle),
        }
    }

    fn start_url(&self, path: &str) -> String {
        format!("http://{}{}", self.addr, path)
    }

    /// Wait for the server thread and report every request it received.
    fn finish(mut self) -> Vec<(String, String)> {
        // If xh made fewer requests than expected, wake the accept loop with a
        // connection that sends nothing so the thread exits instead of hanging.
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_millis(200));
        if let Some(handle) = self.handle.take() {
            handle.join().expect("redirect server panicked");
        }
        self.seen.lock().unwrap().clone()
    }
}

fn read_request_line(stream: &mut TcpStream) -> Option<String> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
    let request = String::from_utf8_lossy(&buf).into_owned();
    request.lines().next().map(|line| line.to_string())
}

fn respond(stream: &mut TcpStream, method: &str, path: &str) -> std::io::Result<()> {
    let response = match path {
        "/start301" => redirect_response("301 Moved Permanently", "/target"),
        "/start302" => redirect_response("302 Found", "/target"),
        "/start303" => redirect_response("303 See Other", "/target"),
        "/start307" => redirect_response("307 Temporary Redirect", "/target"),
        "/target" => target_response(method),
        _ => redirect_response("302 Found", "/target"),
    };
    stream.write_all(response.as_bytes())?;
    stream.flush()
}

fn redirect_response(status: &str, location: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nlocation: {location}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
    )
}

fn target_response(method: &str) -> String {
    let headers = format!(
        "HTTP/1.1 200 OK\r\nx-received-method: {method}\r\ncontent-type: text/plain\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        TARGET_BODY.len()
    );
    // HEAD responses describe the GET body without sending it.
    if method.eq_ignore_ascii_case("HEAD") {
        headers
    } else {
        format!("{headers}{TARGET_BODY}")
    }
}

fn run_xh_3e6e2997(method: &str, url: &str) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_xh"));
    cmd.env("HOME", "")
        .env("NETRC", "")
        .env("XH_CONFIG_DIR", "")
        .env("RUST_BACKTRACE", "0")
        .env("XH_TEST_MODE", "1")
        .env("XH_TEST_MODE_TERM", "1");
    for proxy_var in [
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "NO_PROXY",
        "http_proxy",
        "https_proxy",
        "all_proxy",
        "no_proxy",
    ] {
        cmd.env_remove(proxy_var);
    }
    cmd.args(["--follow", "--timeout=2", "--print=hb", method, url])
        .stdin(Stdio::null())
        .output()
        .expect("failed to run xh")
}

mod redirect_head_3e6e2997 {
    use super::*;

    /// A `HEAD` request redirected with 302 must still be a `HEAD` request at
    /// the destination: the server sees HEAD and the response has no body.
    #[test]
    fn head_follows_302_as_head_3e6e2997() {
        let server = RedirectServer::start(2);
        let url = server.start_url("/start302");
        let output = run_xh_3e6e2997("head", &url);
        let seen = server.finish();

        let stdout = String::from_utf8_lossy(&output.stdout).to_lowercase();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(
            output.status.code(),
            Some(0),
            "stdout: {stdout:?}, stderr: {stderr:?}"
        );
        assert_eq!(
            seen,
            vec![
                ("HEAD".to_string(), "/start302".to_string()),
                ("HEAD".to_string(), "/target".to_string()),
            ],
            "the redirect must keep the HEAD method; stderr: {stderr:?}"
        );
        assert!(
            stdout.contains("x-received-method: head"),
            "final response should report the method the server saw: {stdout:?}"
        );
        assert!(
            !stdout.contains("x-received-method: get"),
            "HEAD was rewritten to GET: {stdout:?}"
        );
        assert!(
            !stdout.contains("target-body"),
            "a HEAD response must not print a body: {stdout:?}"
        );
    }

    /// The same holds for 301/302/303 alike, so use 301 here as well to make
    /// sure no single status arm was special-cased.
    #[test]
    fn head_follows_301_as_head_3e6e2997() {
        let server = RedirectServer::start(2);
        let url = server.start_url("/start301");
        let output = run_xh_3e6e2997("HEAD", &url);
        let seen = server.finish();

        let stdout = String::from_utf8_lossy(&output.stdout).to_lowercase();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(
            output.status.code(),
            Some(0),
            "stdout: {stdout:?}, stderr: {stderr:?}"
        );
        assert_eq!(
            seen,
            vec![
                ("HEAD".to_string(), "/start301".to_string()),
                ("HEAD".to_string(), "/target".to_string()),
            ],
            "the redirect must keep the HEAD method; stderr: {stderr:?}"
        );
        assert!(
            stdout.contains("x-received-method: head"),
            "final response should report the method the server saw: {stdout:?}"
        );
        assert!(
            !stdout.contains("target-body"),
            "a HEAD response must not print a body: {stdout:?}"
        );
    }

    /// A `HEAD` request redirected with 303 must also stay HEAD: the 303 arm
    /// rewrites the method for other verbs, which must not include HEAD.
    #[test]
    fn head_follows_303_as_head_3e6e2997() {
        let server = RedirectServer::start(2);
        let url = server.start_url("/start303");
        let output = run_xh_3e6e2997("head", &url);
        let seen = server.finish();

        let stdout = String::from_utf8_lossy(&output.stdout).to_lowercase();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(
            output.status.code(),
            Some(0),
            "stdout: {stdout:?}, stderr: {stderr:?}"
        );
        assert_eq!(
            seen,
            vec![
                ("HEAD".to_string(), "/start303".to_string()),
                ("HEAD".to_string(), "/target".to_string()),
            ],
            "a 303 redirect must keep the HEAD method; stderr: {stderr:?}"
        );
        assert!(
            stdout.contains("x-received-method: head"),
            "final response should report the method the server saw: {stdout:?}"
        );
        assert!(
            !stdout.contains("target-body"),
            "a HEAD response must not print a body: {stdout:?}"
        );
    }

    /// Baseline: a `GET` is still followed as `GET` and its body is printed.
    #[test]
    fn get_follows_302_as_get_3e6e2997() {
        let server = RedirectServer::start(2);
        let url = server.start_url("/start302");
        let output = run_xh_3e6e2997("get", &url);
        let seen = server.finish();

        let stdout = String::from_utf8_lossy(&output.stdout).to_lowercase();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(
            output.status.code(),
            Some(0),
            "stdout: {stdout:?}, stderr: {stderr:?}"
        );
        assert_eq!(
            seen,
            vec![
                ("GET".to_string(), "/start302".to_string()),
                ("GET".to_string(), "/target".to_string()),
            ],
            "stderr: {stderr:?}"
        );
        assert!(
            stdout.contains("x-received-method: get"),
            "final response should report the method the server saw: {stdout:?}"
        );
        assert!(
            stdout.contains("target-body"),
            "a GET response body must be printed: {stdout:?}"
        );
    }

    /// Baseline: `POST` is downgraded to `GET` by a 303, independently of HEAD.
    #[test]
    fn post_follows_303_as_get_3e6e2997() {
        let server = RedirectServer::start(2);
        let url = server.start_url("/start303");
        let output = run_xh_3e6e2997("post", &url);
        let seen = server.finish();

        let stdout = String::from_utf8_lossy(&output.stdout).to_lowercase();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(
            output.status.code(),
            Some(0),
            "stdout: {stdout:?}, stderr: {stderr:?}"
        );
        assert_eq!(
            seen,
            vec![
                ("POST".to_string(), "/start303".to_string()),
                ("GET".to_string(), "/target".to_string()),
            ],
            "303 must rewrite POST to GET; stderr: {stderr:?}"
        );
        assert!(
            stdout.contains("x-received-method: get"),
            "final response should report the method the server saw: {stdout:?}"
        );
    }

    /// Control: a 307 keeps the method through the other match arm, so HEAD
    /// survives there in both the original and the mutated code.
    #[test]
    fn head_follows_307_as_head_3e6e2997() {
        let server = RedirectServer::start(2);
        let url = server.start_url("/start307");
        let output = run_xh_3e6e2997("head", &url);
        let seen = server.finish();

        let stdout = String::from_utf8_lossy(&output.stdout).to_lowercase();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(
            output.status.code(),
            Some(0),
            "stdout: {stdout:?}, stderr: {stderr:?}"
        );
        assert_eq!(
            seen,
            vec![
                ("HEAD".to_string(), "/start307".to_string()),
                ("HEAD".to_string(), "/target".to_string()),
            ],
            "a 307 redirect must keep the HEAD method; stderr: {stderr:?}"
        );
        assert!(
            stdout.contains("x-received-method: head"),
            "final response should report the method the server saw: {stdout:?}"
        );
    }
}
