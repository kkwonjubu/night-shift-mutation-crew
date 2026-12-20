use std::io;

use anyhow::Result;
use regex_lite::Regex;
use reqwest::StatusCode;
use reqwest::blocking::{Request, Response};
use reqwest::header::{AUTHORIZATION, HeaderValue, WWW_AUTHENTICATE};

use crate::cli::AuthType;
use crate::middleware::{Context, Middleware};
use crate::netrc;
use crate::utils::clone_request;

#[derive(Debug, PartialEq, Eq)]
pub enum Auth {
    Bearer(String),
    Basic(String, Option<String>),
    Digest(String, String),
}

impl Auth {
    pub fn from_str(auth: &str, auth_type: AuthType, host: &str) -> Result<Auth> {
        match auth_type {
            AuthType::Basic => {
                let (username, password) = parse_auth(auth, host)?;
                Ok(Auth::Basic(username, password))
            }
            AuthType::Digest => {
                let (username, password) = parse_auth(auth, host)?;
                Ok(Auth::Digest(
                    username,
                    password.unwrap_or_else(|| "".into()),
                ))
            }
            AuthType::Bearer => Ok(Auth::Bearer(auth.into())),
        }
    }

    pub fn from_netrc(auth_type: AuthType, entry: netrc::Entry) -> Option<Auth> {
        match auth_type {
            AuthType::Basic => Some(Auth::Basic(entry.login?, Some(entry.password))),
            AuthType::Bearer => Some(Auth::Bearer(entry.password)),
            AuthType::Digest => Some(Auth::Digest(entry.login?, entry.password)),
        }
    }
}

pub fn parse_auth(auth: &str, host: &str) -> io::Result<(String, Option<String>)> {
    if let Some(cap) = Regex::new(r"^([^:]*):$").unwrap().captures(auth) {
        Ok((cap[1].to_string(), None))
    } else if let Some(cap) = Regex::new(r"^(.*?):(.+)$").unwrap().captures(auth) {
        let username = cap[1].to_string();
        let password = cap[2].to_string();
        Ok((username, Some(password)))
    } else {
        let username = auth.to_string();
        let prompt = format!("http: password for {username}@{host}: ");
        let password = rpassword::prompt_password(prompt)?;
        Ok((username, Some(password)))
    }
}

pub struct DigestAuthMiddleware<'a> {
    username: &'a str,
    password: &'a str,
}

impl<'a> DigestAuthMiddleware<'a> {
    pub fn new(username: &'a str, password: &'a str) -> Self {
        DigestAuthMiddleware { username, password }
    }
}

impl Middleware for DigestAuthMiddleware<'_> {
    fn handle(&mut self, mut ctx: Context, mut request: Request) -> Result<Response> {
        let mut response = self.next(&mut ctx, clone_request(&mut request)?)?;
        match response.headers().get(WWW_AUTHENTICATE) {
            Some(wwwauth) if response.status() == StatusCode::UNAUTHORIZED => {
                let uri = match request.url().query() {
                    Some(query) => format!("{}?{}", request.url().path(), query),
                    None => request.url().path().to_string(),
                };
                let method = digest_auth::HttpMethod(request.method().as_str().into());
                let mut context = digest_auth::AuthContext::new_with_method(
                    self.username,
                    self.password,
                    &uri,
                    None::<&[u8]>,
                    method,
                );
                if let Some(cnonc) = std::env::var_os("XH_TEST_DIGEST_AUTH_CNONCE") {
                    context.set_custom_cnonce(cnonc.to_string_lossy().to_string());
                }
                let mut prompt = digest_auth::parse(wwwauth.to_str()?)?;
                let answer = prompt.respond(&context)?.to_header_string();
                request
                    .headers_mut()
                    .insert(AUTHORIZATION, HeaderValue::from_str(&answer)?);
                self.print(&mut ctx, &mut response, &mut request)?;
                Ok(self.next(&mut ctx, request)?)
            }
            _ => Ok(response),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsing() {
        let expected = vec![
            ("user:", ("user", None)),
            ("user:password", ("user", Some("password"))),
            ("user:pass:with:colons", ("user", Some("pass:with:colons"))),
            (":", ("", None)),
            (":password", ("", Some("password"))),
            (":pass:with:colons", ("", Some("pass:with:colons"))),
        ];
        for (input, output) in expected {
            let (user, pass) = parse_auth(input, "").unwrap();
            assert_eq!(output, (user.as_str(), pass.as_deref()));
        }
    }
}

#[cfg(test)]
mod digest_passthrough_1dcb8698 {
    use std::io::{Read, Write};
    use std::net::{Shutdown, TcpListener};
    use std::time::Duration;

    use reqwest::blocking::Client;
    use reqwest::header::CONTENT_TYPE;

    use super::*;
    use crate::middleware::ClientWithMiddleware;

    const CHALLENGE: &str = r#"Digest realm="me@xh.com", nonce="e5051361f053723a807674177fc7022f", qop="auth, auth-int", opaque="9dcf562038f1ec1c8d02f218ef0e7a4b", algorithm=MD5, stale=FALSE"#;

    /// Reads one HTTP request head from `stream` and returns it lowercased.
    fn read_request_head(stream: &mut std::net::TcpStream) -> String {
        let mut head = Vec::new();
        let mut chunk = [0u8; 1024];
        while !head.windows(4).any(|window| window == b"\r\n\r\n") {
            match stream.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => head.extend_from_slice(&chunk[..n]),
            }
        }
        String::from_utf8_lossy(&head).to_ascii_lowercase()
    }

    /// Serves `responses` in order on a local port, one connection per
    /// response, and returns the base URL. A request arriving after the scripted
    /// responses are used up gets a 500 whose body names the extra request,
    /// instead of hanging the test. Retried requests must carry credentials.
    fn serve(responses: Vec<(&'static str, String, String)>) -> String {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let mut served = 0usize;
            while let Ok((mut stream, _)) = listener.accept() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let head = read_request_head(&mut stream);
                let is_retry = served > 0;
                let index = served;
                served += 1;
                let (status_line, headers, body) = if is_retry && !head.contains("authorization:") {
                    (
                        "400 Bad Request",
                        String::new(),
                        "missing-authorization".to_string(),
                    )
                } else {
                    match responses.get(index) {
                        Some((status_line, headers, body)) => {
                            (*status_line, headers.clone(), body.clone())
                        }
                        None => (
                            "500 Internal Server Error",
                            String::new(),
                            "unexpected-retry".to_string(),
                        ),
                    }
                };
                let response = format!(
                    "HTTP/1.1 {status_line}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
                let _ = stream.shutdown(Shutdown::Write);
            }
        });
        url
    }

    fn through_middleware(url: &str) -> Response {
        let http = Client::builder().no_proxy().build().unwrap();
        let request = http.get(url).build().unwrap();
        let mut client = ClientWithMiddleware::new(&http)
            .with_printer(|_: &mut Response, _: &mut Request| -> Result<()> { Ok(()) })
            .with(DigestAuthMiddleware::new("user", "pass"));
        client.execute(request).unwrap()
    }

    #[test]
    fn successful_response_with_digest_challenge_is_passed_through_1dcb8698() {
        const BODY: &str = r#"{"hello":"world"}"#;
        let headers =
            format!("Content-Type: application/json\r\nWWW-Authenticate: {CHALLENGE}\r\n");
        let url = serve(vec![("200 OK", headers, BODY.to_string())]);

        let response = through_middleware(&format!("{url}/resource?foo=bar"));

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(CONTENT_TYPE).unwrap(),
            "application/json"
        );
        let challenge = response
            .headers()
            .get(WWW_AUTHENTICATE)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        assert!(
            challenge.starts_with("Digest "),
            "unexpected WWW-Authenticate value: {challenge}"
        );
        assert_eq!(response.text().unwrap(), BODY);
    }

    #[test]
    fn non_unauthorized_responses_with_digest_challenge_are_passed_through_1dcb8698() {
        for (status, status_line) in [
            (StatusCode::NOT_FOUND, "404 Not Found"),
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "500 Internal Server Error",
            ),
        ] {
            let headers = format!("Content-Type: text/plain\r\nWWW-Authenticate: {CHALLENGE}\r\n");
            let url = serve(vec![(
                status_line,
                headers,
                "downstream-response".to_string(),
            )]);

            let response = through_middleware(&url);

            assert_eq!(response.status(), status);
            assert_eq!(response.headers().get(CONTENT_TYPE).unwrap(), "text/plain");
            assert_eq!(response.text().unwrap(), "downstream-response");
        }
    }

    #[test]
    fn unauthorized_response_with_digest_challenge_is_answered_1dcb8698() {
        let challenge_headers = format!("WWW-Authenticate: {CHALLENGE}\r\n");
        let url = serve(vec![
            ("401 Unauthorized", challenge_headers, String::new()),
            ("200 OK", String::new(), "authenticated".to_string()),
        ]);

        let response = through_middleware(&url);

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.text().unwrap(), "authenticated");
    }
}
