//! `--ipv6` alone is the `(false, true)` cell of the `(ipv4, ipv6)` match in
//! `run`: it binds the client's local address to `::`, so an IPv4-only
//! destination must fail before any request goes out. Deleting that match arm
//! makes xh fall through to the `_` arm (no explicit local address), after
//! which the default dual-stack client happily reaches the IPv4 server.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::process::{Command, Output, Stdio};
use std::thread::{self, JoinHandle};
use std::time::Duration;

struct OneShotIpv4Server {
    addr: SocketAddr,
    handle: Option<JoinHandle<bool>>,
}

impl OneShotIpv4Server {
    fn start() -> Self {
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
            .expect("bind IPv4 loopback");
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept on IPv4 loopback");
            let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
            let mut buf = [0u8; 2048];
            let n = stream.read(&mut buf).unwrap_or(0);
            if n == 0 {
                // Wake-up connection used by finish() when xh never connected.
                return false;
            }
            let request = String::from_utf8_lossy(&buf[..n]);
            if !request.starts_with("GET ") {
                return false;
            }
            let body = "ipv4-ok\n";
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
            true
        });
        Self {
            addr,
            handle: Some(handle),
        }
    }

    fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }

    fn finish(mut self) -> bool {
        // If xh never connected, wake the accept loop with a connection that
        // sends no request so the helper thread exits instead of hanging.
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_millis(200));
        self.handle
            .take()
            .unwrap()
            .join()
            .expect("IPv4 test server panicked")
    }
}

fn run_xh_fe20b292(flags: &[&str], url: &str) -> Output {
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
    cmd.args(flags)
        .args(["--print=b", "get", url])
        .stdin(Stdio::null())
        .output()
        .expect("failed to run xh")
}

#[test]
fn ipv6_flag_does_not_reach_ipv4_loopback_fe20b292() {
    // `--ipv6` alone is the (false, true) cell: it binds the client to `::`, so
    // an IPv4-only destination must fail before any request is sent. Removing
    // the (false, true) match arm makes xh fall through to `_` and succeed.
    let server = OneShotIpv4Server::start();
    let output = run_xh_fe20b292(&["--ipv6"], &server.base_url());
    let handled = server.finish();

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !handled,
        "xh --ipv6 unexpectedly contacted the IPv4 server; stdout: {stdout:?}"
    );
    assert_eq!(
        output.status.code(),
        Some(1),
        "stdout: {stdout:?}, stderr: {stderr:?}"
    );
    assert_eq!(stdout, "");
    assert!(!stderr.is_empty(), "expected a diagnostic on stderr");
    assert!(
        stderr.contains("xh: error:"),
        "unexpected stderr: {stderr:?}"
    );
    assert!(!stdout.contains("ipv4-ok"));
}

#[test]
fn no_ip_flags_reach_ipv4_loopback_fe20b292() {
    // (false, false) falls through to the `_` arm in both original and mutant;
    // it guards that the IPv4 fixture and the success baseline are valid.
    let server = OneShotIpv4Server::start();
    let output = run_xh_fe20b292(&[], &server.base_url());
    let handled = server.finish();

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(handled, "IPv4 server was not reached; stderr: {stderr:?}");
    assert_eq!(
        output.status.code(),
        Some(0),
        "stdout: {stdout:?}, stderr: {stderr:?}"
    );
    assert_eq!(stdout, "ipv4-ok\n\n");
    assert_eq!(stderr, "");
}
