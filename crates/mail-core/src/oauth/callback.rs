//! One-shot loopback HTTP listener for OAuth redirects (RFC 8252 §7.3).
//!
//! Binds an OS-assigned port on IPv4 loopback (and the same port on IPv6
//! loopback when available, because browsers resolve `localhost` to either).
//! The listener only accepts a single authorisation callback and ignores
//! unrelated requests such as `/favicon.ico`.

use std::collections::HashMap;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::Instant;

use super::OAuthError;

const READ_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_REQUEST_BYTES: usize = 16 * 1024;

/// A bound loopback listener waiting for one OAuth redirect.
pub struct Loopback {
    port: u16,
    listeners: Vec<TcpListener>,
}

impl Loopback {
    /// Bind `127.0.0.1:0` (OS-assigned free port) and `[::1]:port` if possible.
    pub async fn bind() -> Result<Self, OAuthError> {
        let v4 = TcpListener::bind(("127.0.0.1", 0)).await.map_err(|err| {
            OAuthError::Network(format!("cannot start local callback listener: {err}"))
        })?;
        let port = v4
            .local_addr()
            .map_err(|err| OAuthError::Network(err.to_string()))?
            .port();
        let mut listeners = vec![v4];
        if let Ok(v6) = TcpListener::bind(("::1", port)).await {
            listeners.push(v6);
        }
        Ok(Self { port, listeners })
    }

    /// Port the listener bound to.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Redirect URI handed to the provider (`http://localhost:<port>/callback`).
    pub fn redirect_uri(&self) -> String {
        format!("http://localhost:{}/callback", self.port)
    }

    /// Wait for the authorisation redirect, verifying `state`, and return the
    /// authorization `code`. Times out after `timeout`.
    pub async fn wait_for_code(
        self,
        expected_state: &str,
        timeout: Duration,
    ) -> Result<String, OAuthError> {
        let Self { listeners, .. } = self;
        let deadline = Instant::now() + timeout;
        loop {
            let accepted = tokio::select! {
                _ = tokio::time::sleep_until(deadline) => return Err(OAuthError::BrowserTimeout),
                result = accept_any(&listeners) => result,
            };
            let (mut stream, _) = match accepted {
                Ok(pair) => pair,
                Err(err) => {
                    // A failed accept (e.g. transient reset) should not end the flow.
                    if Instant::now() >= deadline {
                        return Err(OAuthError::BrowserTimeout);
                    }
                    let _ = err;
                    continue;
                }
            };
            let Some(target) = read_target(&mut stream).await else {
                continue;
            };
            let (path, query) = match target.split_once('?') {
                Some((path, query)) => (path, query),
                None => (target.as_str(), ""),
            };
            if path != "/callback" {
                let _ = respond(&mut stream, 404, "Not Found", "<p>Not found</p>").await;
                continue;
            }
            let params = parse_query(query);
            if let Some(error) = params.get("error") {
                let _ = respond(
                    &mut stream,
                    200,
                    "OK",
                    &result_page(false, "授权未完成 · Authorisation cancelled"),
                )
                .await;
                if error == "access_denied" {
                    return Err(OAuthError::Cancelled);
                }
                let detail = params
                    .get("error_description")
                    .cloned()
                    .unwrap_or_else(|| error.clone());
                return Err(OAuthError::Rejected {
                    status: 0,
                    message: detail,
                });
            }
            let state = params.get("state").map(String::as_str).unwrap_or_default();
            if !constant_time_eq(state.as_bytes(), expected_state.as_bytes()) {
                let _ = respond(&mut stream, 400, "Bad Request", "<p>Invalid state.</p>").await;
                return Err(OAuthError::StateMismatch);
            }
            let Some(code) = params.get("code").filter(|code| !code.is_empty()).cloned() else {
                let _ = respond(&mut stream, 400, "Bad Request", "<p>Missing code.</p>").await;
                return Err(OAuthError::InvalidRedirect(
                    "callback did not include an authorization code".into(),
                ));
            };
            let _ = respond(
                &mut stream,
                200,
                "OK",
                &result_page(true, "登录成功 · Signed in"),
            )
            .await;
            return Ok(code);
        }
    }
}

async fn accept_any(
    listeners: &[TcpListener],
) -> std::io::Result<(TcpStream, std::net::SocketAddr)> {
    match listeners {
        [only] => only.accept().await,
        [first, second, ..] => {
            tokio::select! {
                result = first.accept() => result,
                result = second.accept() => result,
            }
        }
        [] => Err(std::io::Error::other("no loopback listeners")),
    }
}

async fn read_target(stream: &mut TcpStream) -> Option<String> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 512];
    loop {
        let read = tokio::time::timeout(READ_TIMEOUT, stream.read(&mut chunk))
            .await
            .ok()?
            .ok()?;
        if read == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..read]);
        if buf.windows(4).any(|window| window == b"\r\n\r\n") || buf.len() >= MAX_REQUEST_BYTES {
            break;
        }
    }
    let head = String::from_utf8_lossy(&buf);
    let request_line = head.lines().next()?;
    let mut parts = request_line.split_whitespace();
    let _method = parts.next()?;
    let target = parts.next()?;
    if target.starts_with('/') {
        Some(target.to_string())
    } else {
        None
    }
}

async fn respond(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    html: &str,
) -> std::io::Result<()> {
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{html}",
        html.len()
    );
    stream.write_all(response.as_bytes()).await?;
    stream.flush().await
}

fn result_page(success: bool, heading: &str) -> String {
    let accent = if success { "#8a6a3e" } else { "#a33a2a" };
    let body = if success {
        "可以关闭此页面并返回 Senara Mail。<br />You can close this tab and return to Senara Mail."
    } else {
        "请返回 Senara Mail 查看详情或重试。<br />Return to Senara Mail for details or try again."
    };
    format!(
        "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\" /><title>Senara Mail</title></head>\
<body style=\"margin:0;background:#fbf9f4;color:#1e1c19;font-family:Georgia,'Noto Serif SC',serif;display:flex;align-items:center;justify-content:center;min-height:100vh\">\
<div style=\"max-width:420px;padding:36px 40px;border:1px solid #e3dccf;background:#fffdf8;text-align:center\">\
<div style=\"font-size:12px;letter-spacing:0.18em;color:{accent};text-transform:uppercase\">Senara Mail</div>\
<h1 style=\"margin:14px 0 10px;font-size:22px;font-weight:500\">{heading}</h1>\
<p style=\"margin:0;font-size:13px;line-height:1.7;color:#6b6558\">{body}</p>\
</div></body></html>"
    )
}

/// Parse a URL query string into decoded key/value pairs.
fn parse_query(query: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if key.is_empty() {
            continue;
        }
        out.insert(percent_decode(key), percent_decode(value));
    }
    out
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hi = (bytes[index + 1] as char).to_digit(16);
                let lo = (bytes[index + 2] as char).to_digit(16);
                match (hi, lo) {
                    (Some(hi), Some(lo)) => {
                        out.push((hi * 16 + lo) as u8);
                        index += 3;
                    }
                    _ => {
                        out.push(b'%');
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_decodes_query_strings() {
        let params =
            parse_query("state=abc%20123&code=4%2F0A+xyz&scope=https%3A%2F%2Fmail.google.com%2F");
        assert_eq!(params.get("state").unwrap(), "abc 123");
        assert_eq!(params.get("code").unwrap(), "4/0A xyz");
        assert_eq!(params.get("scope").unwrap(), "https://mail.google.com/");
    }

    #[test]
    fn state_comparison_is_exact() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"ab"));
    }

    #[tokio::test]
    async fn captures_code_and_rejects_wrong_state() {
        let server = Loopback::bind().await.unwrap();
        let uri = server.redirect_uri();
        assert!(uri.starts_with("http://localhost:"));
        let task = tokio::spawn(async move {
            server
                .wait_for_code("expected", Duration::from_secs(5))
                .await
        });
        // Unrelated request is ignored.
        let port = uri
            .trim_start_matches("http://localhost:")
            .split('/')
            .next()
            .unwrap();
        let mut probe = TcpStream::connect(("127.0.0.1", port.parse::<u16>().unwrap()))
            .await
            .unwrap();
        probe
            .write_all(b"GET /favicon.ico HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .await
            .unwrap();
        let _ = probe.read(&mut [0u8; 64]).await;

        let mut client = TcpStream::connect(("127.0.0.1", port.parse::<u16>().unwrap()))
            .await
            .unwrap();
        client
            .write_all(
                b"GET /callback?code=abc123&state=expected HTTP/1.1\r\nHost: localhost\r\n\r\n",
            )
            .await
            .unwrap();
        let mut response = Vec::new();
        let _ = client.read_to_end(&mut response).await;
        let text = String::from_utf8_lossy(&response);
        assert!(text.starts_with("HTTP/1.1 200"));
        assert_eq!(task.await.unwrap().unwrap(), "abc123");
    }

    #[tokio::test]
    async fn mismatched_state_is_rejected() {
        let server = Loopback::bind().await.unwrap();
        let port = server.port();
        let task = tokio::spawn(async move {
            server
                .wait_for_code("expected", Duration::from_secs(5))
                .await
        });
        let mut client = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        client
            .write_all(b"GET /callback?code=abc&state=evil HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .await
            .unwrap();
        let mut buffer = Vec::new();
        let _ = client.read_to_end(&mut buffer).await;
        assert!(matches!(
            task.await.unwrap(),
            Err(OAuthError::StateMismatch)
        ));
    }

    #[tokio::test]
    async fn reports_cancelled_and_timeout() {
        let server = Loopback::bind().await.unwrap();
        let port = server.port();
        let task = tokio::spawn(async move {
            server
                .wait_for_code("expected", Duration::from_secs(5))
                .await
        });
        let mut client = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        client
            .write_all(
                b"GET /callback?error=access_denied&error_description=user+cancelled HTTP/1.1\r\nHost: localhost\r\n\r\n",
            )
            .await
            .unwrap();
        let mut buffer = Vec::new();
        let _ = client.read_to_end(&mut buffer).await;
        assert!(matches!(task.await.unwrap(), Err(OAuthError::Cancelled)));

        let server = Loopback::bind().await.unwrap();
        let result = server
            .wait_for_code("expected", Duration::from_millis(120))
            .await;
        assert!(matches!(result, Err(OAuthError::BrowserTimeout)));
    }
}
