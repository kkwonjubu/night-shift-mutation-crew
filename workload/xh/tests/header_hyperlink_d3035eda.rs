use std::process::Command;

fn run_utf8_header_request(color: bool, force_hyperlink: &str) -> String {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_xh"));
    cmd.env("HOME", "")
        .env("NETRC", "")
        .env("XH_CONFIG_DIR", "")
        .env("RUST_BACKTRACE", "0")
        .env("XH_TEST_MODE", "1")
        .env("XH_TEST_MODE_TERM", "1")
        .env("FORCE_HYPERLINK", force_hyperlink)
        .env_remove("XH_TEST_MODE_COLOR");
    if color {
        cmd.env("XH_TEST_MODE_COLOR", "1");
    }
    let output = cmd
        .args(["--offline", "--print=H", ":", "hello:é"])
        .output()
        .expect("failed to run xh");
    assert!(
        output.status.success(),
        "xh failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("stdout should be valid UTF-8")
}

// A color palette exists, but the terminal does not support hyperlinks.
// Both predicates must hold for the hyperlink branch to be taken, so the
// UTF-8 hint must use the plain fallback.
#[test]
fn utf8_header_plain_fallback_with_color_but_no_hyperlink_support_d3035eda() {
    let stdout = run_utf8_header_request(true, "0");
    assert_eq!(
        stdout,
        concat!(
            "\x1b[0m\x1b[32mGET\x1b[0m \x1b[0m\x1b[4m\x1b[36m/\x1b[0m \x1b[0m\x1b[34mHTTP\x1b[0m/\x1b[0m\x1b[34m1.1\x1b[0m\n",
            "\x1b[0m\x1b[36mAccept\x1b[0m:\x1b[0m \x1b[0m*/*\x1b[0m\n",
            "\x1b[0m\x1b[36mAccept-Encoding\x1b[0m:\x1b[0m \x1b[0mgzip, deflate, br, zstd\x1b[0m\n",
            "\x1b[0m\x1b[36mConnection\x1b[0m:\x1b[0m \x1b[0mkeep-alive\x1b[0m\n",
            "\x1b[0m\x1b[36mHello\x1b[0m:\x1b[0m \x1b[0m\x1b[31m\u{00c3}\u{00a9}\x1b[0m (UTF-8: \x1b[0m\u{00e9}\x1b[0m)\x1b[0m\n",
            "\x1b[0m\x1b[36mHost\x1b[0m:\x1b[0m \x1b[0mhttp.mock\x1b[0m\n",
            "\x1b[0m\x1b[36mUser-Agent\x1b[0m:\x1b[0m \x1b[0mxh/0.0.0 (test mode)\x1b[0m\n",
            "\x1b[0m\n",
        )
    );
}

// The terminal supports hyperlinks, but color (and thus the palette) is
// disabled. Both predicates must hold for the hyperlink branch to be taken,
// so the UTF-8 hint must use the plain fallback exactly once.
#[test]
fn utf8_header_plain_fallback_with_hyperlink_support_but_no_color_d3035eda() {
    let stdout = run_utf8_header_request(false, "1");
    assert_eq!(
        stdout,
        concat!(
            "GET / HTTP/1.1\n",
            "Accept: */*\n",
            "Accept-Encoding: gzip, deflate, br, zstd\n",
            "Connection: keep-alive\n",
            "Hello: \u{00c3}\u{00a9} (UTF-8: \u{00e9})\n",
            "Host: http.mock\n",
            "User-Agent: xh/0.0.0 (test mode)\n",
            "\n",
        )
    );
    assert_eq!(stdout.matches("Hello: ").count(), 1);
    assert_eq!(stdout.matches("(UTF-8: ").count(), 1);
    assert!(!stdout.contains('\u{1b}'));
}

// Both predicates hold, so the UTF-8 hint must contain the OSC 8 hyperlink.
#[test]
fn utf8_header_hyperlink_with_color_and_hyperlink_support_d3035eda() {
    let stdout = run_utf8_header_request(true, "1");
    assert_eq!(
        stdout,
        concat!(
            "\x1b[0m\x1b[32mGET\x1b[0m \x1b[0m\x1b[4m\x1b[36m/\x1b[0m \x1b[0m\x1b[34mHTTP\x1b[0m/\x1b[0m\x1b[34m1.1\x1b[0m\n",
            "\x1b[0m\x1b[36mAccept\x1b[0m:\x1b[0m \x1b[0m*/*\x1b[0m\n",
            "\x1b[0m\x1b[36mAccept-Encoding\x1b[0m:\x1b[0m \x1b[0mgzip, deflate, br, zstd\x1b[0m\n",
            "\x1b[0m\x1b[36mConnection\x1b[0m:\x1b[0m \x1b[0mkeep-alive\x1b[0m\n",
            "\x1b[0m\x1b[36mHello\x1b[0m:\x1b[0m \x1b[0m\x1b[31m\u{00c3}\u{00a9}\x1b[0m (\x1b]8;;https://github.com/ducaale/xh/blob/master/FAQ.md#header-value-encoding\x1b\\UTF-8\x1b]8;;\x1b\\: \x1b[0m\u{00e9}\x1b[0m)\x1b[0m\n",
            "\x1b[0m\x1b[36mHost\x1b[0m:\x1b[0m \x1b[0mhttp.mock\x1b[0m\n",
            "\x1b[0m\x1b[36mUser-Agent\x1b[0m:\x1b[0m \x1b[0mxh/0.0.0 (test mode)\x1b[0m\n",
            "\x1b[0m\n",
        )
    );
}
