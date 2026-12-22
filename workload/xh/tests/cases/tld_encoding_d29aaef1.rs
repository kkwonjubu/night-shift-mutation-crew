//! Check that the hostname's top-level domain is passed to encoding detection.
//!
//! A body consisting only of the byte `0xA2` is ambiguous: without a TLD hint
//! chardetng falls back to windows-1252 (`¢`), while a Hungarian `.hu` domain
//! makes it choose ISO-8859-2 (`˘`). If `get_tld` is replaced with `None`, the
//! `.hu` request renders as `¢` just like an IP-literal request.

use crate::prelude::*;

const AMBIGUOUS_BODY: &[u8] = b"\xA2";

#[test]
fn tld_hint_selects_response_encoding_d29aaef1() {
    let server = server::http(|_req| async move {
        hyper::Response::builder()
            .header("Content-Type", "text/plain")
            .body(AMBIGUOUS_BODY.into())
            .unwrap()
    });

    // Positive: `--resolve` uses the documented HOST:ADDRESS format and sends
    // the request to the local server with the multi-label `.hu` hostname.
    for stream in [false, true] {
        let mut cmd = get_command();
        cmd.arg("--print=b")
            .arg(format!("--resolve=www.example.hu:{}", server.host()))
            .arg(format!("http://www.example.hu:{}/", server.port()));
        if stream {
            cmd.arg("--stream");
        }
        cmd.assert().success().stdout("˘\n");
    }

    // Negative control: an IP-literal URL has no TLD, so it takes the generic
    // windows-1252 path in both the normal and streaming code paths.
    for stream in [false, true] {
        let mut cmd = get_command();
        cmd.arg("--print=b").arg(server.base_url());
        if stream {
            cmd.arg("--stream");
        }
        cmd.assert().success().stdout("¢\n");
    }

    server.assert_hits(4);
}
