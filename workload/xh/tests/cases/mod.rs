#[cfg(feature = "http-message-signatures")]
mod auth_message_signature;
#[cfg(not(feature = "http-message-signatures"))]
mod message_signature_guard_0ae2a4f7;
mod binary_suppressor_71cc1543;
mod check_status_redirect_21d3dadd;
mod compress_request_body;
mod redirect_signature_headers_0f3cafba;
mod curl_compress_warning_d8f63364;
mod css_body_5341c29e;
mod detect_encoding_950d02db;
mod download;
mod download_quiet_cf7fb1e0;
mod follow_warning_6d70a15b;
mod hyperlink_3db7c40f;
mod logging;
mod redirect_limit_c2745605;
mod same_origin_redirect_284ea392;
mod message_signature_components_7e34212b;
mod man_markdown_90817923;
mod print_response_body_redirected_6327c420;
mod max_redirects_boundary_05895e31;
mod test_mode_1a6de449;
#[cfg(not(feature = "http-message-signatures"))]
mod message_signature_unsupported_507bb43d;
mod response_body_guard_f84dfb32;
mod tld_encoding_d29aaef1;
mod tls_curl_version_c2ece32b;
mod unix_socket;
mod xml;
