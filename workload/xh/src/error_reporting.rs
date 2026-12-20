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

    /// The hint that `xh` prints when the user asked for native TLS on a
    /// library that cannot honour the requested TLS version.
    const NATIVE_TLS_HINT: &str = "Try running without the --native-tls flag.";

    #[test]
    fn native_tls_version_hint_is_reported_de5ab687() {
        let err = anyhow::anyhow!("invalid minimum TLS version for backend");

        // The user asked for --native-tls and got a backend that refuses the
        // requested version: xh must tell them how to work around it.
        assert_eq!(
            additional_messages(&err, true),
            vec![NATIVE_TLS_HINT.to_string()]
        );
    }

    #[test]
    fn native_tls_hint_is_absent_without_native_tls_de5ab687() {
        let err = anyhow::anyhow!("invalid minimum TLS version for backend");

        // The same failure without --native-tls is not the user's workaround.
        assert_eq!(additional_messages(&err, false), Vec::<String>::new());
    }

    #[test]
    fn unrelated_error_has_no_additional_messages_de5ab687() {
        let err = anyhow::anyhow!("Connection refused (os error 61)");

        assert_eq!(additional_messages(&err, true), Vec::<String>::new());
        assert_eq!(additional_messages(&err, false), Vec::<String>::new());
    }

    #[cfg(feature = "rustls")]
    mod rustls_de5ab687 {
        use super::super::additional_messages;
        use rustls::pki_types::UnixTime;
        use std::time::Duration;
        use time::OffsetDateTime;

        /// Reproduce the error shape rustls hands to xh: an `io::Error`
        /// wrapping an `io::Error` wrapping a `rustls::Error`.
        fn nested_io_error(err: rustls::Error) -> anyhow::Error {
            let inner = std::io::Error::new(std::io::ErrorKind::InvalidData, err);
            let outer = std::io::Error::new(std::io::ErrorKind::InvalidData, inner);
            anyhow::Error::new(outer)
        }

        fn unix(secs: u64) -> UnixTime {
            UnixTime::since_unix_epoch(Duration::from_secs(secs))
        }

        #[test]
        fn expired_certificate_reports_human_readable_time_de5ab687() {
            // 2000-01-01T00:00:00Z is now, the certificate expired 2000-01-01
            // minus two hours.
            let now = 946_684_800_u64;
            let not_after = now - 7_200;
            let err = nested_io_error(rustls::Error::InvalidCertificate(
                rustls::CertificateError::ExpiredContext {
                    time: unix(now),
                    not_after: unix(not_after),
                },
            ));

            let not_after = OffsetDateTime::from_unix_timestamp(not_after as i64).unwrap();
            assert_eq!(
                additional_messages(&err, false),
                vec![format!("Certificate not valid after {not_after} (2h ago).")]
            );
        }

        #[test]
        fn not_yet_valid_certificate_reports_human_readable_time_de5ab687() {
            let now = 946_684_800_u64;
            let not_before = now + 7_200;
            let err = nested_io_error(rustls::Error::InvalidCertificate(
                rustls::CertificateError::NotValidYetContext {
                    time: unix(now),
                    not_before: unix(not_before),
                },
            ));

            let not_before = OffsetDateTime::from_unix_timestamp(not_before as i64).unwrap();
            assert_eq!(
                additional_messages(&err, false),
                vec![format!(
                    "Certificate not valid before {not_before} (2h from now)."
                )]
            );
        }

        #[test]
        fn other_rustls_errors_have_no_additional_messages_de5ab687() {
            let err = nested_io_error(rustls::Error::NoCertificatesPresented);

            assert_eq!(additional_messages(&err, false), Vec::<String>::new());
        }
    }
}

#[cfg(test)]
mod additional_messages_2bd39860 {
    use super::*;
    use anyhow::Context as _;

    const NATIVE_TLS_HINT: &str = "Try running without the --native-tls flag.";

    /// `main` prints the error report, then a blank line and one line per
    /// additional message. Reproduce that so the assertions cover what users
    /// actually see rather than just the vector length.
    fn render_report(err: &anyhow::Error, native_tls: bool) -> String {
        let mut report = format!("xhs: error: {err:?}");
        for message in additional_messages(err, native_tls) {
            report.push_str("\n\n");
            report.push_str(&message);
        }
        report
    }

    fn error_with_root_cause(cause: &str) -> anyhow::Error {
        Err::<(), _>(anyhow::anyhow!(cause.to_string()))
            .context("error sending request")
            .unwrap_err()
    }

    #[test]
    fn native_tls_hint_only_when_flag_is_set_and_error_is_tls_version_2bd39860() {
        // The hint only makes sense for a TLS-version failure on the native-tls
        // backend, so both conditions must hold. Rows with exactly one of the
        // two conditions true are the interesting ones: there the report must
        // stay exactly the base message.
        let cases = [
            (true, "invalid minimum TLS version for backend", true),
            (true, "invalid peer certificate: UnknownIssuer", false),
            (true, "invalid minimum TLS version for backend ", false),
            (false, "invalid minimum TLS version for backend", false),
            (false, "invalid peer certificate: UnknownIssuer", false),
        ];

        for (native_tls, cause, hint_expected) in cases {
            let err = error_with_root_cause(cause);
            let ctx = format!("native_tls={native_tls}, cause={cause:?}");

            let messages = additional_messages(&err, native_tls);
            let expected: Vec<String> = if hint_expected {
                vec![NATIVE_TLS_HINT.to_string()]
            } else {
                Vec::new()
            };
            assert_eq!(messages, expected, "{ctx}");

            let base = format!("xhs: error: {err:?}");
            let report = render_report(&err, native_tls);
            if hint_expected {
                assert_eq!(report, format!("{base}\n\n{NATIVE_TLS_HINT}"), "{ctx}");
            } else {
                assert_eq!(report, base, "{ctx}");
            }
        }
    }
}

#[cfg(all(test, feature = "rustls"))]
mod error_reporting_616f25e1 {
    use super::*;
    use rustls::CertificateError;
    use rustls::pki_types::UnixTime;

    /// Build the error shape reqwest hands to the error reporter for a TLS
    /// certificate failure: an `io::Error` wrapping another `io::Error`
    /// wrapping the `rustls::Error` (see `format_rustls_error`'s comments).
    fn tls_error_chain(rustls_error: rustls::Error) -> anyhow::Error {
        std::io::Error::other(std::io::Error::other(rustls_error)).into()
    }

    fn unix_time(secs: u64) -> UnixTime {
        UnixTime::since_unix_epoch(std::time::Duration::from_secs(secs))
    }

    const NOT_AFTER: u64 = 1_600_000_000; // 2020-09-13T12:26:40Z
    const CHECKED_AT: u64 = 1_700_000_000; // 2023-11-14T22:13:20Z

    /// An expired certificate must be explained to the user: the printed
    /// message names the certificate expiry date and how long ago it was.
    #[test]
    fn expired_certificate_is_reported_616f25e1() {
        let err = tls_error_chain(rustls::Error::InvalidCertificate(
            CertificateError::ExpiredContext {
                time: unix_time(CHECKED_AT),
                not_after: unix_time(NOT_AFTER),
            },
        ));

        assert!(
            format_rustls_error(&err).is_some(),
            "rustls certificate error was not formatted"
        );

        let msgs = additional_messages(&err, false);
        assert_eq!(
            msgs.len(),
            1,
            "expected exactly one additional message, got {msgs:?}"
        );
        let msg = &msgs[0];
        assert!(
            msg.starts_with("Certificate not valid after"),
            "unexpected message: {msg}"
        );
        assert!(
            msg.contains("2020-09-13"),
            "message should name the expiry date, got: {msg}"
        );
        assert!(
            msg.contains("ago)."),
            "message should say how long ago the certificate expired, got: {msg}"
        );
    }

    /// A certificate that is not valid yet must likewise be explained, with the
    /// date it becomes valid and how far away that is.
    #[test]
    fn not_yet_valid_certificate_is_reported_616f25e1() {
        let err = tls_error_chain(rustls::Error::InvalidCertificate(
            CertificateError::NotValidYetContext {
                time: unix_time(NOT_AFTER),
                not_before: unix_time(CHECKED_AT),
            },
        ));

        let msgs = additional_messages(&err, false);
        assert_eq!(
            msgs.len(),
            1,
            "expected exactly one additional message, got {msgs:?}"
        );
        let msg = &msgs[0];
        assert!(
            msg.starts_with("Certificate not valid before"),
            "unexpected message: {msg}"
        );
        assert!(
            msg.contains("2023-11-14"),
            "message should name the start of the validity period, got: {msg}"
        );
        assert!(
            msg.contains("from now)."),
            "message should say how far away the validity starts, got: {msg}"
        );
    }

    /// Errors without the extra context (and errors that are not rustls
    /// certificate problems at all) stay silent: the raw rustls error text is
    /// readable enough on its own and no additional message is printed.
    #[test]
    fn other_errors_add_no_message_616f25e1() {
        let unknown_issuer = tls_error_chain(rustls::Error::InvalidCertificate(
            CertificateError::UnknownIssuer,
        ));
        assert!(format_rustls_error(&unknown_issuer).is_none());
        assert!(additional_messages(&unknown_issuer, false).is_empty());

        let expired_without_context =
            tls_error_chain(rustls::Error::InvalidCertificate(CertificateError::Expired));
        assert!(additional_messages(&expired_without_context, false).is_empty());

        let plain_io: anyhow::Error = std::io::Error::other("connection reset").into();
        assert!(additional_messages(&plain_io, false).is_empty());
    }
}

#[cfg(all(test, feature = "rustls"))]
mod rustls_error_messages_514d975b {
    use super::additional_messages;
    use rustls::CertificateError;
    use rustls::pki_types::UnixTime;
    use std::time::Duration;

    // 2023-11-14T22:13:20Z. A fixed instant keeps the rendered report independent
    // of the wall clock.
    const EXPIRY_SECS: u64 = 1_700_000_000;
    const TWO_DAYS_SECS: u64 = 2 * 24 * 60 * 60;

    fn unix_time(secs: u64) -> UnixTime {
        UnixTime::since_unix_epoch(Duration::from_secs(secs))
    }

    // Reproduce the nested io::Error layers that reqwest produces around a rustls
    // handshake failure, which is the shape `format_rustls_error` digs through.
    fn rustls_transport_error(cert_error: CertificateError) -> anyhow::Error {
        let innermost = std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            rustls::Error::InvalidCertificate(cert_error),
        );
        let middle = std::io::Error::new(std::io::ErrorKind::Other, innermost);
        anyhow::Error::new(middle)
    }

    #[test]
    fn expired_certificate_report_shows_expiry_time_514d975b() {
        let err = rustls_transport_error(CertificateError::ExpiredContext {
            time: unix_time(EXPIRY_SECS + TWO_DAYS_SECS),
            not_after: unix_time(EXPIRY_SECS),
        });

        let messages = additional_messages(&err, false);

        assert_eq!(
            messages,
            vec![
                "Certificate not valid after 2023-11-14 22:13:20.0 +00:00:00 (2days ago)."
                    .to_string()
            ],
            "an expired-certificate report should name the certificate's expiry time",
        );
    }

    #[test]
    fn not_valid_yet_certificate_report_shows_activation_time_514d975b() {
        let err = rustls_transport_error(CertificateError::NotValidYetContext {
            time: unix_time(EXPIRY_SECS),
            not_before: unix_time(EXPIRY_SECS + TWO_DAYS_SECS),
        });

        let messages = additional_messages(&err, false);

        assert_eq!(
            messages,
            vec![
                "Certificate not valid before 2023-11-16 22:13:20.0 +00:00:00 (2days from now)."
                    .to_string()
            ],
            "a not-yet-valid certificate report should name the activation time",
        );
    }

    #[test]
    fn certificate_error_without_timestamp_adds_no_message_514d975b() {
        let err = rustls_transport_error(CertificateError::Expired);

        assert_eq!(additional_messages(&err, false), Vec::<String>::new());
    }

    #[test]
    fn certificate_error_with_unrepresentable_timestamp_adds_no_message_514d975b() {
        // A timestamp far outside what a calendar date can represent: the report is
        // skipped rather than panicking or printing a bogus date.
        let err = rustls_transport_error(CertificateError::ExpiredContext {
            time: unix_time(1_000_000_000_000),
            not_after: unix_time(EXPIRY_SECS),
        });

        assert_eq!(additional_messages(&err, false), Vec::<String>::new());
    }
}

#[cfg(all(test, feature = "rustls"))]
mod error_reporting_0851314a {
    use super::*;
    use std::time::Duration;

    fn invalid_cert_error(certificate_error: rustls::CertificateError) -> anyhow::Error {
        let rustls_error = rustls::Error::InvalidCertificate(certificate_error);
        let inner = std::io::Error::new(std::io::ErrorKind::InvalidData, rustls_error);
        let outer = std::io::Error::new(std::io::ErrorKind::Other, inner);
        anyhow::Error::new(outer)
    }

    #[test]
    fn not_valid_yet_message_0851314a() {
        use rustls::CertificateError;
        use rustls::pki_types::UnixTime;

        let time = UnixTime::since_unix_epoch(Duration::from_secs(1_600_000_000));
        let not_before = UnixTime::since_unix_epoch(Duration::from_secs(1_600_086_400));
        let err = invalid_cert_error(CertificateError::NotValidYetContext { time, not_before });

        let messages = additional_messages(&err, false);

        assert_eq!(
            messages.len(),
            1,
            "expected one certificate message, got {messages:?}"
        );
        let message = &messages[0];
        assert!(
            message.starts_with("Certificate not valid before 2020-09-14 12:26:40"),
            "unexpected message: {message:?}"
        );
        assert!(
            message.contains("1day from now"),
            "message should include time remaining: {message:?}"
        );
    }
}
