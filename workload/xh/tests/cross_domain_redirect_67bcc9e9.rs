//! Redirect credential handling across origins, exercised end-to-end through xh.
//!
//! `is_cross_domain_redirect` decides whether sensitive headers (Authorization,
//! Cookie, ...) survive a redirect. These tests pin down both sides of that
//! decision:
//!
//! * a same-origin redirect (same host, same port) must keep credentials, and
//! * an off-origin redirect to a *different host on the same port* must strip
//!   them.
//!
//! Both cases matter: a predicate that compares hosts with `==` instead of `!=`
//! swaps the two outcomes, so asserting only one direction would not catch it.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// One HTTP request as received by the test server.
#[derive(Clone)]
struct RecordedRequest {
    path: String,
    head: String,
}

impl RecordedRequest {
    /// Case-insensitive header lookup on the raw request head.
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().skip(1).find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.trim().eq_ignore_ascii_case(name).then(|| value.trim())
        })
    }

    fn has_header(&self, name: &str) -> bool {
        self.header(name).is_some()
    }
}

type Handler = dyn Fn(u16, &RecordedRequest) -> String + Send + Sync;

/// A tiny HTTP/1.1 server that answers every request with a handler-produced
/// response and records request heads in arrival order. It always listens on a
/// loopback address.
struct XhServer {
    port: u16,
    connect_host: &'static str,
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
    handle: Option<JoinHandle<()>>,
}

impl XhServer {
    fn start(
        bind: &str,
        connect_host: &'static str,
        handler: impl Fn(u16, &RecordedRequest) -> String + Send + Sync + 'static,
    ) -> Self {
        let listener = TcpListener::bind(bind).expect("bind test server");
        Self::from_listener(listener, connect_host, handler)
    }

    fn from_listener(
        listener: TcpListener,
        connect_host: &'static str,
        handler: impl Fn(u16, &RecordedRequest) -> String + Send + Sync + 'static,
    ) -> Self {
        let port = listener.local_addr().unwrap().port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let handler: Arc<Handler> = Arc::new(handler);

        let thread_requests = requests.clone();
        let handle = thread::spawn(move || {
            while let Ok((stream, _)) = listener.accept() {
                if !serve_connection(stream, port, &handler, &thread_requests) {
                    // Wake-up connection from `finish`: no request was sent.
                    break;
                }
            }
        });

        Self {
            port,
            connect_host,
            requests,
            handle: Some(handle),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("http://{}:{}{}", self.connect_host, self.port, path)
    }

    /// Wake the accept loop and join it, then return every recorded request.
    fn finish(mut self) -> Vec<RecordedRequest> {
        let addr = format!("{}:{}", self.connect_host, self.port)
            .parse::<SocketAddr>()
            .expect("valid connect address");
        let _ = TcpStream::connect_timeout(&addr, Duration::from_millis(500));
        self.handle
            .take()
            .unwrap()
            .join()
            .expect("test server thread");
        let requests = Arc::clone(&self.requests);
        Arc::try_unwrap(requests)
            .map(|m| m.into_inner().unwrap())
            .unwrap_or_else(|arc| arc.lock().unwrap().clone())
    }
}

/// Two loopback servers that share one port but answer to different hosts
/// (`127.0.0.1` and `[::1]`), so a redirect between them changes the host only.
fn start_same_port_pair(
    first: impl Fn(u16, &RecordedRequest) -> String + Send + Sync + 'static,
    second: impl Fn(u16, &RecordedRequest) -> String + Send + Sync + 'static,
) -> (XhServer, XhServer) {
    for _ in 0..64 {
        let v4 = TcpListener::bind("127.0.0.1:0").expect("bind 127.0.0.1");
        let port = v4.local_addr().unwrap().port();
        // Ephemeral ports are allocated per address, so the same port is
        // normally still free on the IPv6 loopback.
        if let Ok(v6) = TcpListener::bind(("::1", port)) {
            // The first handler answers `[::1]:port`, the second `127.0.0.1:port`.
            return (
                XhServer::from_listener(v6, "[::1]", first),
                XhServer::from_listener(v4, "127.0.0.1", second),
            );
        }
    }
    panic!("could not bind 127.0.0.1 and [::1] on a shared port");
}

fn serve_connection(
    mut stream: TcpStream,
    port: u16,
    handler: &Arc<Handler>,
    requests: &Arc<Mutex<Vec<RecordedRequest>>>,
) -> bool {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("set read timeout");

    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(_) => break,
        }
    }
    if buf.is_empty() {
        return false;
    }

    let head = String::from_utf8_lossy(&buf).into_owned();
    let path = head
        .split_whitespace()
        .nth(1)
        .unwrap_or_default()
        .to_string();
    let request = RecordedRequest { path, head };

    let response = handler(port, &request);
    // Record before replying so a finished xh process implies the record exists.
    requests.lock().unwrap().push(request);

    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
    true
}

/// Build a raw response with a small text body.
fn text_response(status: u16, reason: &str, extra_headers: &[(&str, &str)], body: &str) -> String {
    let mut out = format!("HTTP/1.1 {status} {reason}\r\n");
    for (name, value) in extra_headers {
        out.push_str(&format!("{name}: {value}\r\n"));
    }
    out.push_str(&format!(
        "Content-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    ));
    out
}

fn run_xh_67bcc9e9(args: &[&str]) -> Output {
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
    cmd.args(args)
        .stdin(Stdio::null())
        .output()
        .expect("failed to run xh")
}

fn assert_success(output: &Output, what: &str) {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{what}: stdout: {stdout:?}, stderr: {stderr:?}"
    );
    assert!(
        stdout.contains("final destination"),
        "{what}: redirect was not followed, stdout: {stdout:?}, stderr: {stderr:?}"
    );
}

/// Same host, same port: credentials must be forwarded unchanged.
///
/// Under the inverted predicate this request counts as cross-domain and the
/// Authorization header is dropped before the second request.
#[test]
fn same_origin_redirect_keeps_authorization_67bcc9e9() {
    let server = XhServer::start("127.0.0.1:0", "127.0.0.1", |_port, req| {
        if req.path == "/start" {
            text_response(302, "Found", &[("Location", "/end")], "")
        } else {
            text_response(200, "OK", &[], "final destination\n")
        }
    });

    let output = run_xh_67bcc9e9(&["--follow", "--auth=user:pass", &server.url("/start")]);
    let requests = server.finish();

    assert_success(&output, "same-origin 302");
    assert_eq!(requests.len(), 2, "expected one followed redirect");
    assert_eq!(requests[0].path, "/start");
    assert_eq!(requests[1].path, "/end");
    assert!(
        requests[0].has_header("authorization"),
        "sanity check: credentials should be sent to the first request"
    );
    assert_eq!(
        requests[1].header("authorization"),
        Some("Basic dXNlcjpwYXNz"),
        "credentials must survive a redirect within the same origin"
    );
}

/// Different host, same port: the transition leaves the origin, so credentials
/// must be stripped.
///
/// Under the inverted predicate this counts as same-origin and the Authorization
/// header leaks to the other host.
#[test]
fn cross_host_same_port_redirect_strips_authorization_67bcc9e9() {
    // `127.0.0.1` and `[::1]` are two hosts serving the same port number.
    let (origin, target) = start_same_port_pair(
        |port, req| {
            if req.path == "/start" {
                let location = format!("http://127.0.0.1:{port}/end");
                text_response(302, "Found", &[("Location", &location)], "")
            } else {
                text_response(404, "Not Found", &[], "wrong host\n")
            }
        },
        |_port, _req| text_response(200, "OK", &[], "final destination\n"),
    );

    let output = run_xh_67bcc9e9(&["--follow", "--auth=user:pass", &origin.url("/start")]);
    let origin_requests = origin.finish();
    let target_requests = target.finish();

    assert_success(&output, "cross-host 302");
    assert_eq!(
        origin_requests.len(),
        1,
        "only the first hop hits the origin"
    );
    assert_eq!(origin_requests[0].path, "/start");
    assert!(
        origin_requests[0].has_header("authorization"),
        "sanity check: credentials should be sent to the first request"
    );
    assert_eq!(target_requests.len(), 1, "the redirect should be followed");
    assert_eq!(target_requests[0].path, "/end");
    assert!(
        !target_requests[0].has_header("authorization"),
        "credentials leaked to another host on the same port: {:?}",
        target_requests[0].header("authorization")
    );
}

/// Same host, same port, reached through a 307: credentials still survive.
/// This covers the second call site of the predicate.
#[test]
fn same_origin_temporary_redirect_keeps_authorization_67bcc9e9() {
    let server = XhServer::start("127.0.0.1:0", "127.0.0.1", |_port, req| {
        if req.path == "/start" {
            text_response(307, "Temporary Redirect", &[("Location", "/end")], "")
        } else {
            text_response(200, "OK", &[], "final destination\n")
        }
    });

    let output = run_xh_67bcc9e9(&["--follow", "--auth=user:pass", &server.url("/start")]);
    let requests = server.finish();

    assert_success(&output, "same-origin 307");
    assert_eq!(requests.len(), 2, "expected one followed redirect");
    assert_eq!(requests[1].path, "/end");
    assert_eq!(
        requests[1].header("authorization"),
        Some("Basic dXNlcjpwYXNz"),
        "credentials must survive a 307 redirect within the same origin"
    );
}

/// Different host, same port, through a 307: credentials must be stripped.
#[test]
fn cross_host_same_port_temporary_redirect_strips_authorization_67bcc9e9() {
    let (origin, target) = start_same_port_pair(
        |port, req| {
            if req.path == "/start" {
                let location = format!("http://127.0.0.1:{port}/end");
                text_response(307, "Temporary Redirect", &[("Location", &location)], "")
            } else {
                text_response(404, "Not Found", &[], "wrong host\n")
            }
        },
        |_port, _req| text_response(200, "OK", &[], "final destination\n"),
    );

    let output = run_xh_67bcc9e9(&["--follow", "--auth=user:pass", &origin.url("/start")]);
    let origin_requests = origin.finish();
    let target_requests = target.finish();

    assert_success(&output, "cross-host 307");
    assert_eq!(origin_requests.len(), 1);
    assert_eq!(origin_requests[0].path, "/start");
    assert_eq!(target_requests.len(), 1, "the redirect should be followed");
    assert_eq!(target_requests[0].path, "/end");
    assert!(
        !target_requests[0].has_header("authorization"),
        "credentials leaked to another host on the same port: {:?}",
        target_requests[0].header("authorization")
    );
}
