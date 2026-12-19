use percent_encoding::percent_decode_str;

/// Parse filename from Content-Disposition header
/// Prioritizes filename* parameter if present, otherwise uses filename parameter
pub fn parse_filename_from_content_disposition(content_disposition: &str) -> Option<String> {
    let parts: Vec<&str> = content_disposition
        .split(';')
        .map(|part| part.trim())
        .collect();

    // First try to find filename* parameter
    for part in parts.iter() {
        if let Some(value) = part.strip_prefix("filename*=") {
            if let Some(filename) = parse_encoded_filename(value) {
                return Some(filename);
            }
        }
    }

    // If filename* is not found or parsing failed, try regular filename parameter
    for part in parts {
        if let Some(value) = part.strip_prefix("filename=") {
            return parse_regular_filename(value);
        }
    }

    None
}

/// Parse regular filename parameter
/// Handles both quoted and unquoted filenames
fn parse_regular_filename(filename: &str) -> Option<String> {
    // Content-Disposition: attachment; filename="file with \"quotes\".txt"  // This won't occur
    // Content-Disposition: attachment; filename*=UTF-8''file%20with%20quotes.txt  // This is the actual practice
    //
    // We don't need to handle escaped characters in Content-Disposition header parsing because:
    //
    // It's not a standard practice
    // It rarely occurs in real-world scenarios
    // When filenames contain special characters, they should use the filename* parameter

    // Remove quotes if present
    let filename = if filename.starts_with('"') && filename.ends_with('"') && filename.len() >= 2 {
        &filename[1..(filename.len() - 1)]
    } else {
        filename
    };

    if filename.is_empty() {
        return None;
    }

    Some(filename.to_string())
}

/// Parse RFC 5987 encoded filename (filename*)
/// Format: charset'language'encoded-value
fn parse_encoded_filename(content: &str) -> Option<String> {
    // Remove "filename*=" prefix

    // According to RFC 5987, format should be: charset'language'encoded-value
    let parts: Vec<&str> = content.splitn(3, '\'').collect();
    if parts.len() != 3 {
        return None;
    }
    let charset = parts[0];
    let encoded_filename = parts[2];

    // Percent-decode the encoded filename into bytes.
    let decoded_bytes = percent_decode_str(encoded_filename).collect::<Vec<u8>>();

    if charset.eq_ignore_ascii_case("UTF-8") {
        if let Ok(decoded_str) = String::from_utf8(decoded_bytes) {
            return Some(decoded_str);
        }
    } else if charset.eq_ignore_ascii_case("ISO-8859-1") {
        // RFC 5987 says to use ISO/IEC 8859-1:1998.
        // But Firefox and Chromium decode %99 as ™ so they're actually using
        // Windows-1252. This mixup is common on the web.
        // This affects the 0x80-0x9F range. According to ISO 8859-1 those are
        // control characters. According to Windows-1252 most of them are
        // printable characters.
        // They agree on all the other characters, and filenames shouldn't have
        // control characters, so Windows-1252 makes sense.
        if let Some(decoded_str) = encoding_rs::WINDOWS_1252
            .decode_without_bom_handling_and_without_replacement(&decoded_bytes)
        {
            return Some(decoded_str.into_owned());
        }
    } else {
        // Unknown charset. As a fallback, try interpreting as UTF-8.
        // Firefox also does this.
        // Chromium makes up its own filename. (Even if `filename=` is present.)
        if let Ok(decoded_str) = String::from_utf8(decoded_bytes) {
            return Some(decoded_str);
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_simple_filename() {
        let header = r#"attachment; filename="example.pdf""#;
        assert_eq!(
            parse_filename_from_content_disposition(header),
            Some("example.pdf".to_string())
        );
    }

    #[test]
    fn test_filename_without_quotes() {
        let header = "attachment; filename=example.pdf";
        assert_eq!(
            parse_filename_from_content_disposition(header),
            Some("example.pdf".to_string())
        );
    }

    #[test]
    fn test_encoded_filename() {
        // UTF-8 encoded Chinese filename "测试.pdf"
        let header = "attachment; filename*=UTF-8''%E6%B5%8B%E8%AF%95.pdf";
        assert_eq!(
            parse_filename_from_content_disposition(header),
            Some("测试.pdf".to_string())
        );
    }

    #[test]
    fn test_both_filenames() {
        // When both filename and filename* are present, filename* should be preferred
        let header =
            r#"attachment; filename="fallback.pdf"; filename*=UTF-8''%E6%B5%8B%E8%AF%95.pdf"#;
        assert_eq!(
            parse_filename_from_content_disposition(header),
            Some("测试.pdf".to_string())
        );
    }
    #[test]
    fn test_decode_with_windows_1252() {
        let header = "content-disposition: attachment; filename*=iso-8859-1'en'a%99b";
        assert_eq!(
            parse_filename_from_content_disposition(header),
            Some("a™b".to_string())
        );
    }

    #[test]
    fn test_both_filenames_with_bad_format() {
        // When both filename and filename* are present, filename* with bad format, filename should be used
        let header = r#"attachment; filename="fallback.pdf"; filename*=UTF-8'bad_format.pdf"#;
        assert_eq!(
            parse_filename_from_content_disposition(header),
            Some("fallback.pdf".to_string())
        );
    }

    #[test]
    fn test_no_filename() {
        let header = "attachment";
        assert_eq!(parse_filename_from_content_disposition(header), None);
    }

    #[test]
    fn test_iso_8859_1() {
        let header = "attachment;filename*=iso-8859-1'en'%A3%20rates";
        assert_eq!(
            parse_filename_from_content_disposition(header),
            Some("£ rates".to_string())
        );
    }

    #[test]
    fn test_bad_encoding_fallback_to_utf8() {
        let header = "attachment;filename*=UTF-16''%E6%B5%8B%E8%AF%95.pdf";
        assert_eq!(
            parse_filename_from_content_disposition(header),
            Some("测试.pdf".to_string())
        );
    }
}

#[cfg(test)]
mod content_disposition_quoting_398b7be3 {
    use super::parse_filename_from_content_disposition as filename_from_header;

    fn filename(header: &str) -> Option<String> {
        filename_from_header(header)
    }

    #[test]
    fn unquoted_filename_keeps_all_characters_398b7be3() {
        // An unquoted value is never a quoted string, so no character may be
        // dropped from either end, whatever its length.
        assert_eq!(filename("attachment; filename=a"), Some("a".to_string()));
        assert_eq!(filename("attachment; filename=ab"), Some("ab".to_string()));
        assert_eq!(
            filename("attachment; filename=a.txt"),
            Some("a.txt".to_string())
        );
    }

    #[test]
    fn unquoted_filename_with_trailing_parameters_398b7be3() {
        // The filename ends at the next `;`: no trailing syntax may leak into
        // it, and its own last character must survive.
        assert_eq!(
            filename("attachment; filename=a.txt; size=12"),
            Some("a.txt".to_string())
        );
        assert_eq!(
            filename(
                "attachment; filename=example.zip; creation-date=Wed, 12 Feb 1997 16:29:51 -0500"
            ),
            Some("example.zip".to_string())
        );
    }

    #[test]
    fn filename_at_end_of_header_without_semicolon_398b7be3() {
        assert_eq!(
            filename("attachment; filename=end"),
            Some("end".to_string())
        );
        assert_eq!(
            filename("attachment; filename=\"end.txt\""),
            Some("end.txt".to_string())
        );
    }

    #[test]
    fn value_with_only_one_quote_character_is_not_unquoted_stripped_398b7be3() {
        // Quotes are removed only when they both open and close the value, so a
        // leading-only or trailing-only quote stays part of the filename.
        assert_eq!(
            filename("attachment; filename=\"abc"),
            Some("\"abc".to_string())
        );
        assert_eq!(
            filename("attachment; filename=abc\""),
            Some("abc\"".to_string())
        );
    }

    #[test]
    fn single_quote_character_filename_is_returned_verbatim_398b7be3() {
        // One character is too short to be a quoted value: it must be returned
        // as-is and must not be sliced into an empty string.
        assert_eq!(filename("attachment; filename=\""), Some("\"".to_string()));
    }
}
