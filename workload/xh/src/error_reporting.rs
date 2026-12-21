use std::process::ExitCode;

pub(crate) fn additional_messages(err: &anyhow::Error, native_tls: bool) -> Vec<String> {
    let mut msgs = Vec::new();

    #[cfg(feature = "rustls")]
    msgs.extend(format_rustls_error(err));

    if native_tls && err.root_cause().to_string() == "invalid minimum TLS version for backend" {
        msgs.push("Try running without the --native-tls flag.".into());
    }

    msgs
}

/// Format certificate expired/not valid yet messages. By default these print
/// human-unfriendly Unix timestamps.
///
/// Other rustls error messages (e.g. wrong host) are readable enough.
///
/// Note this only works on platforms where rustls-platform-verifier uses webpki for verification.
#[cfg(feature = "rustls")]
fn format_rustls_error(err: &anyhow::Error) -> Option<String> {
    use humantime::format_duration;
    use rustls::CertificateError;
    use rustls::pki_types::UnixTime;
    use time::OffsetDateTime;

    // Multiple layers of io::Error for some reason?
    // This may be fragile
    let err = err.root_cause().downcast_ref::<std::io::Error>()?;
    let err = err.get_ref()?.downcast_ref::<std::io::Error>()?;
    let err = err.get_ref()?.downcast_ref::<rustls::Error>()?;
    let rustls::Error::InvalidCertificate(err) = err else {
        return None;
    };

    fn conv_time(unix_time: &UnixTime) -> Option<OffsetDateTime> {
        OffsetDateTime::from_unix_timestamp(unix_time.as_secs() as i64).ok()
    }

    match err {
        CertificateError::ExpiredContext { time, not_after } => {
            let time = conv_time(time)?;
            let not_after = conv_time(not_after)?;
            let diff = format_duration((time - not_after).try_into().ok()?);
            Some(format!(
                "Certificate not valid after {not_after} ({diff} ago).",
            ))
        }
        CertificateError::NotValidYetContext { time, not_before } => {
            let time = conv_time(time)?;
            let not_before = conv_time(not_before)?;
            let diff = format_duration((not_before - time).try_into().ok()?);
            Some(format!(
                "Certificate not valid before {not_before} ({diff} from now).",
            ))
        }
        _ => None,
    }
}

pub(crate) fn exit_code(err: &anyhow::Error) -> ExitCode {
    if let Some(err) = err.downcast_ref::<reqwest::Error>() {
        if err.is_timeout() {
            return ExitCode::from(2);
        }
    }

    if err
        .downcast_ref::<crate::redirect::TooManyRedirects>()
        .is_some()
    {
        return ExitCode::from(6);
    }

    ExitCode::FAILURE
}

#[cfg(test)]
mod additional_messages_de5ab687 {
    use super::additional_messages;

    /// A report that has an extra, actionable message must actually carry it.
    #[test]
    fn native_tls_minimum_version_hint_is_reported_de5ab687() {
        let err = anyhow::anyhow!("invalid minimum TLS version for backend");

        assert_eq!(
            additional_messages(&err, true),
            vec!["Try running without the --native-tls flag.".to_string()]
        );
    }

    /// The hint is specific to native-tls: without the flag there is no extra message.
    #[test]
    fn native_tls_hint_is_not_reported_without_native_tls_de5ab687() {
        let err = anyhow::anyhow!("invalid minimum TLS version for backend");

        assert!(additional_messages(&err, false).is_empty());
    }

    /// Errors that have nothing extra to say produce no extra messages.
    #[test]
    fn plain_errors_have_no_additional_messages_de5ab687() {
        let err = anyhow::anyhow!("Could not resolve host");

        assert!(additional_messages(&err, true).is_empty());
    }
}

/// Tests for the extra lines printed under a failed request.
///
/// `main` prints `xh: error: ...` and then, for every entry returned by
/// [`additional_messages`], one blank line followed by the message itself. The
/// tests below pin that rendered output, since a hint shown for the wrong kind
/// of failure is user-visible noise.
#[cfg(test)]
mod tls_hint_rendering_2bd39860 {
    use anyhow::Context as _;
    use anyhow::anyhow;

    use super::additional_messages;

    /// What the CLI suggests when native-tls rejects the requested TLS version.
    const TLS_HINT: &str = "Try running without the --native-tls flag.";

    /// Reproduce the stderr a caller sees: the base error line (as `main`
    /// formats it) plus one blank line and one line per additional message.
    fn render_error(err: &anyhow::Error, native_tls: bool) -> String {
        let mut rendered = format!("xh: error: {err:?}\n");
        for message in additional_messages(err, native_tls) {
            rendered.push('\n');
            rendered.push_str(&message);
            rendered.push('\n');
        }
        rendered
    }

    /// Some unrelated request failure.
    fn unrelated_error() -> anyhow::Error {
        anyhow!("error sending request: certificate has expired")
    }

    /// The error native-tls raises for a minimum TLS version its backend cannot
    /// handle, with the context a real request wraps it in.
    fn unsupported_tls_version_error() -> anyhow::Error {
        Err::<(), anyhow::Error>(anyhow!("invalid minimum TLS version for backend"))
            .context("error sending request for url (https://example.com/)")
            .unwrap_err()
    }

    #[test]
    fn no_hint_when_neither_condition_holds_2bd39860() {
        let err = unrelated_error();
        assert!(additional_messages(&err, false).is_empty());
        assert_eq!(render_error(&err, false), format!("xh: error: {err:?}\n"));
        assert!(!render_error(&err, false).contains(TLS_HINT));
    }

    #[test]
    fn no_hint_for_other_errors_under_native_tls_2bd39860() {
        // native-tls is in use, but it failed for a reason the hint doesn't
        // explain: reports with and without --native-tls look the same.
        let err = unrelated_error();
        assert!(additional_messages(&err, true).is_empty());
        assert_eq!(render_error(&err, true), format!("xh: error: {err:?}\n"));
        assert_eq!(render_error(&err, true), render_error(&err, false));
        assert!(!render_error(&err, true).contains(TLS_HINT));
    }

    #[test]
    fn no_hint_for_tls_version_error_without_native_tls_2bd39860() {
        // The backend complained about the TLS version even though the user
        // never asked for native-tls, so suggesting they drop the flag would
        // be wrong.
        let err = unsupported_tls_version_error();
        assert_eq!(additional_messages(&err, false), Vec::<String>::new());
        assert_eq!(render_error(&err, false), format!("xh: error: {err:?}\n"));
        assert!(!render_error(&err, false).contains(TLS_HINT));
    }

    #[test]
    fn hint_shown_when_native_tls_rejects_tls_version_2bd39860() {
        // Both conditions hold: the hint is the whole point of the report.
        let err = unsupported_tls_version_error();
        assert_eq!(additional_messages(&err, true), vec![TLS_HINT.to_string()]);
        assert_eq!(
            render_error(&err, true),
            format!("xh: error: {err:?}\n\n{TLS_HINT}\n")
        );
    }
}

#[cfg(all(test, feature = "rustls"))]
mod rustls_certificate_messages_616f25e1 {
    use std::io;
    use std::time::Duration;

    use rustls::CertificateError;
    use rustls::pki_types::UnixTime;

    use super::additional_messages;

    // 2015-04-12T14:00:00Z
    const EXPIRY: u64 = 1_428_847_200;
    const A_DAY_LATER: u64 = EXPIRY + 86_400;
    const A_DAY_EARLIER: u64 = EXPIRY - 86_400;

    fn unix_time(secs: u64) -> UnixTime {
        UnixTime::since_unix_epoch(Duration::from_secs(secs))
    }

    /// Reproduce the error chain a failed TLS handshake leaves behind: the rustls
    /// error ends up wrapped in two layers of `io::Error`.
    fn rustls_failure(err: rustls::Error) -> anyhow::Error {
        let inner = io::Error::new(io::ErrorKind::InvalidData, err);
        let outer = io::Error::new(io::ErrorKind::InvalidData, inner);
        anyhow::Error::new(outer)
    }

    #[test]
    fn expired_certificate_is_explained_to_the_user_616f25e1() {
        let err = rustls_failure(rustls::Error::InvalidCertificate(
            CertificateError::ExpiredContext {
                time: unix_time(A_DAY_LATER),
                not_after: unix_time(EXPIRY),
            },
        ));

        let messages = additional_messages(&err, false);

        assert_eq!(
            messages.len(),
            1,
            "an expired certificate should produce exactly one extra message, got {messages:?}"
        );
        assert!(
            messages[0].starts_with("Certificate not valid after 2015-04-12 14:00:00"),
            "unexpected message: {}",
            messages[0]
        );
        assert!(
            messages[0].ends_with(" ago)."),
            "unexpected message: {}",
            messages[0]
        );
    }

    #[test]
    fn not_yet_valid_certificate_is_explained_to_the_user_616f25e1() {
        let err = rustls_failure(rustls::Error::InvalidCertificate(
            CertificateError::NotValidYetContext {
                time: unix_time(A_DAY_EARLIER),
                not_before: unix_time(EXPIRY),
            },
        ));

        let messages = additional_messages(&err, false);

        assert_eq!(
            messages.len(),
            1,
            "a not-yet-valid certificate should produce exactly one extra message, got {messages:?}"
        );
        assert!(
            messages[0].starts_with("Certificate not valid before 2015-04-12 14:00:00"),
            "unexpected message: {}",
            messages[0]
        );
        assert!(
            messages[0].ends_with(" from now)."),
            "unexpected message: {}",
            messages[0]
        );
    }
}

#[cfg(all(test, feature = "rustls"))]
mod rustls_error_time_514d975b {
    use rustls::CertificateError;
    use rustls::pki_types::UnixTime;
    use std::time::Duration;

    /// Rebuild the error shape that rustls failures reach `additional_messages` in:
    /// a couple of layers of `io::Error` wrapping a `rustls::Error`. Going through
    /// the public reporting path keeps the assertion on what the user actually reads.
    fn rustls_error_chain(cert_err: CertificateError) -> anyhow::Error {
        let inner = std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            rustls::Error::InvalidCertificate(cert_err),
        );
        anyhow::Error::new(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            inner,
        ))
    }

    #[test]
    fn expired_certificate_report_shows_timestamp_514d975b() {
        // 2015-04-12T00:00:00Z, three days before the reported "now".
        let err = rustls_error_chain(CertificateError::ExpiredContext {
            time: UnixTime::since_unix_epoch(Duration::from_secs(1_429_056_000)),
            not_after: UnixTime::since_unix_epoch(Duration::from_secs(1_428_796_800)),
        });

        let messages = super::additional_messages(&err, false);

        assert_eq!(
            messages.len(),
            1,
            "an expired certificate should produce one report, got {messages:?}"
        );
        let msg = &messages[0];
        assert!(
            msg.starts_with("Certificate not valid after 2015-04-12"),
            "the report should show the certificate expiry date, got {msg:?}"
        );
        assert!(
            msg.ends_with("ago)."),
            "the report should show how long ago the certificate expired, got {msg:?}"
        );
    }

    #[test]
    fn not_valid_yet_certificate_report_shows_timestamp_514d975b() {
        // 2015-04-15T00:00:00Z, three days after the reported "now".
        let err = rustls_error_chain(CertificateError::NotValidYetContext {
            time: UnixTime::since_unix_epoch(Duration::from_secs(1_428_796_800)),
            not_before: UnixTime::since_unix_epoch(Duration::from_secs(1_429_056_000)),
        });

        let messages = super::additional_messages(&err, false);

        assert_eq!(
            messages.len(),
            1,
            "a not-yet-valid certificate should produce one report, got {messages:?}"
        );
        let msg = &messages[0];
        assert!(
            msg.starts_with("Certificate not valid before 2015-04-15"),
            "the report should show the certificate start date, got {msg:?}"
        );
        assert!(
            msg.ends_with("from now)."),
            "the report should show how far in the future the certificate becomes valid, got {msg:?}"
        );
    }

    #[test]
    fn unrelated_error_gets_no_certificate_report_514d975b() {
        let err = anyhow::Error::new(std::io::Error::other("connection reset"));

        let messages = super::additional_messages(&err, false);

        assert!(
            messages.is_empty(),
            "a non-certificate error should not grow a certificate message, got {messages:?}"
        );
    }
}

#[cfg(all(test, feature = "rustls"))]
mod not_valid_yet_0851314a {
    use rustls::CertificateError;
    use rustls::Error as RustlsError;
    use rustls::pki_types::UnixTime;
    use std::io;
    use std::time::Duration;
    use time::OffsetDateTime;

    /// Build the error xh receives when the TLS stack rejects a peer certificate
    /// because its validity window has not started yet: the rustls error arrives
    /// inside two `io::Error` layers, and `anyhow`'s root cause is the outer one.
    fn not_valid_yet_error(validation_time: u64, not_before: u64) -> anyhow::Error {
        let cert_error = CertificateError::NotValidYetContext {
            time: UnixTime::since_unix_epoch(Duration::from_secs(validation_time)),
            not_before: UnixTime::since_unix_epoch(Duration::from_secs(not_before)),
        };
        let inner = io::Error::new(
            io::ErrorKind::InvalidData,
            RustlsError::InvalidCertificate(cert_error),
        );
        let outer = io::Error::other(inner);
        anyhow::Error::new(outer)
    }

    fn message_for(validation_time: u64, not_before: u64) -> String {
        let messages =
            super::additional_messages(&not_valid_yet_error(validation_time, not_before), false);
        assert_eq!(
            messages.len(),
            1,
            "a not-yet-valid certificate should produce exactly one extra error message, got {messages:?}"
        );
        messages.into_iter().next().unwrap()
    }

    /// The user is told the certificate is not valid *yet*, when it becomes valid,
    /// and how far in the future that is -- not left with the raw rustls error.
    /// (2023-11-14 22:13:20 UTC is the validation time; the certificate becomes
    /// valid an hour later, at 2023-11-14 23:13:20 UTC.)
    #[test]
    fn not_valid_yet_message_names_not_before_time_0851314a() {
        let not_before = 1_700_003_600;
        let message = message_for(1_700_000_000, not_before);

        let not_before_time = OffsetDateTime::from_unix_timestamp(not_before as i64).unwrap();
        let one_hour_remaining =
            humantime::format_duration(Duration::from_secs(60 * 60)).to_string();

        let expected = format!(
            "Certificate not valid before {not_before_time} ({one_hour_remaining} from now)."
        );
        assert_eq!(message, expected);
        assert!(
            message.contains("2023-11-14 23:13:20"),
            "message should contain the certificate's notBefore time, got: {message}"
        );
        assert!(
            message.contains("not valid before"),
            "message should say the certificate is not valid yet, got: {message}"
        );
        assert!(
            message.contains(&format!("({one_hour_remaining} from now)")),
            "message should say how far in the future notBefore is, got: {message}"
        );
    }

    /// `time` (the validation time) drives the reported remaining duration: the
    /// same certificate checked earlier leaves more time before it becomes valid.
    #[test]
    fn not_valid_yet_message_uses_validation_time_0851314a() {
        let not_before = 1_700_003_600;

        let one_hour = message_for(1_700_000_000, not_before);
        let ten_minutes = message_for(1_700_003_000, not_before);

        assert!(
            one_hour.contains("(1h from now)"),
            "message should report an hour remaining, got: {one_hour}"
        );
        assert!(
            ten_minutes.contains("(10m from now)"),
            "message should report ten minutes remaining, got: {ten_minutes}"
        );
        assert_ne!(one_hour, ten_minutes);
        assert!(ten_minutes.contains("2023-11-14 23:13:20"));
    }

    /// Unrelated certificate problems keep falling back to reqwest's own message
    /// instead of getting a bogus "not valid before" note.
    #[test]
    fn other_certificate_errors_get_no_extra_message_0851314a() {
        let cert_error = CertificateError::NotValidYet;
        let inner = io::Error::new(
            io::ErrorKind::InvalidData,
            RustlsError::InvalidCertificate(cert_error),
        );
        let err = anyhow::Error::new(io::Error::other(inner));

        assert!(
            super::additional_messages(&err, false).is_empty(),
            "a plain NotValidYet error needs no extra note beyond reqwest's own message"
        );
    }
}
