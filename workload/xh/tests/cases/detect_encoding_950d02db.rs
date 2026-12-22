//! `detect_encoding` caps the chardetng sample at 64 KiB.
//!
//! A body at or below that cap is fed to chardetng whole and marked complete,
//! so a trailing Latin-1 high byte is read as a finished windows-1252 character
//! instead of the start of a truncated UTF-8 sequence. A body above the cap is
//! sampled from its first 64 KiB only and marked incomplete.
//!
//! These tests assert the *printed body* of a local `text/plain` response, i.e.
//! the user-visible text, not the detector's internal state.

use crate::prelude::*;

/// The chardetng sample cap inside `detect_encoding`.
const PEEK_LIMIT: usize = 64 * 1024;

/// `é` in Latin-1 / windows-1252. Not a byte that starts a valid UTF-8
/// character, so it is only "readable" when the stream is known to be complete
/// and the fallback non-UTF-8 encoding is picked.
const LATIN1_E_ACUTE: u8 = 0xE9;

fn body_server(body: Vec<u8>) -> server::Server {
    server::http(move |_req| {
        let body = body.clone();
        async move {
            hyper::Response::builder()
                .header("Content-Type", "text/plain")
                .body(body.into())
                .unwrap()
        }
    })
}

/// Print only the body of a local `text/plain` response.
fn printed_body(body: Vec<u8>) -> String {
    let server = body_server(body);
    let output = get_command()
        .args(["--print=b", "--pretty=none"])
        .arg(server.base_url())
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    String::from_utf8(output).unwrap()
}

/// The last `n` characters of `text`, without splitting a character.
fn last_chars(text: &str, n: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    chars[chars.len().saturating_sub(n)..].iter().collect()
}

/// A body of exactly 64 KiB is sampled whole, so its final Latin-1 `é` is a
/// complete character: it must reach the terminal as `é`, not as U+FFFD.
#[test]
fn latin1_body_exactly_at_peek_limit_keeps_its_last_character_950d02db() {
    let mut body = vec![b'a'; PEEK_LIMIT - 1];
    body.push(LATIN1_E_ACUTE);

    let printed = printed_body(body);

    assert_eq!(
        last_chars(&printed, 2),
        "é\n",
        "the final Latin-1 character of a 64 KiB body should be preserved"
    );
    assert!(
        !printed.contains('\u{fffd}'),
        "no byte of a complete 64 KiB Latin-1 body should become a replacement character"
    );
    assert_eq!(printed.chars().count(), PEEK_LIMIT + 1);
}

/// One byte below the cap, the same body: the whole stream is still sampled and
/// complete, so the character is likewise preserved.
#[test]
fn latin1_body_below_peek_limit_keeps_its_last_character_950d02db() {
    let mut body = vec![b'a'; PEEK_LIMIT - 2];
    body.push(LATIN1_E_ACUTE);

    let printed = printed_body(body);

    assert_eq!(last_chars(&printed, 2), "é\n");
    assert!(!printed.contains('\u{fffd}'));
    assert_eq!(printed.chars().count(), PEEK_LIMIT);
}

/// One byte above the cap only the first 64 KiB (pure ASCII) is sampled and it
/// is treated as a truncated stream, so the body decodes as UTF-8 and the
/// trailing Latin-1 byte becomes a replacement character.
#[test]
fn latin1_body_above_peek_limit_is_decoded_from_the_capped_sample_950d02db() {
    let mut body = vec![b'a'; PEEK_LIMIT];
    body.extend_from_slice(b"bbb");
    body.push(LATIN1_E_ACUTE);

    let printed = printed_body(body);

    assert_eq!(
        last_chars(&printed, 5),
        "bbb\u{fffd}\n",
        "past the cap the ASCII sample decides the encoding, so the trailing byte is not Latin-1"
    );
    assert_eq!(printed.chars().count(), PEEK_LIMIT + 3 + 1 + 1);
}

/// A body well past the cap whose first 64 KiB already look like UTF-8 is
/// printed with its multi-byte characters intact.
#[test]
fn large_utf8_body_keeps_its_multibyte_characters_950d02db() {
    let mut body = "é".repeat(PEEK_LIMIT / 2).into_bytes();
    let tail = "ü".repeat(4 * 1024);
    body.extend(tail.as_bytes());

    let printed = printed_body(body);

    assert!(
        printed.starts_with(&"é".repeat(8)),
        "the sampled start of a large UTF-8 body should print as UTF-8"
    );
    assert!(
        printed.contains(&"ü".repeat(8)),
        "the tail of a large UTF-8 body should print as UTF-8"
    );
    assert!(!printed.contains('\u{fffd}'));
    assert_eq!(printed.chars().count(), PEEK_LIMIT / 2 + 4 * 1024 + 1);
}
