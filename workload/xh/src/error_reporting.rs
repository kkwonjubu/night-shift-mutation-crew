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
