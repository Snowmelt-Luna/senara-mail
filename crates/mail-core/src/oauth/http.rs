//! Tiny HTTP/1.1 client used only for OAuth token endpoints.
//!
//! `https://` is protected with rustls (Mozilla roots, ring provider);
//! `http://` exists for local test doubles and is never used for real
//! providers. Responses are capped at 1 MiB, which is generous for a token
//! exchange and keeps a misbehaving server from exhausting memory.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use rustls::pki_types::ServerName;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

use super::OAuthError;

const MAX_RESPONSE: usize = 1024 * 1024;

/// Parsed HTTP response (status + raw body).
pub(crate) struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

struct ParsedUrl {
    tls: bool,
    host: String,
    port: u16,
    path: String,
}

fn parse_url(url: &str) -> Result<ParsedUrl, OAuthError> {
    let (scheme, rest) = url
        .split_once("://")
        .ok_or_else(|| OAuthError::Network(format!("invalid URL: {url}")))?;
    let tls = match scheme {
        "https" => true,
        "http" => false,
        _ => return Err(OAuthError::Network(format!("unsupported scheme: {scheme}"))),
    };
    let (authority, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, "/"),
    };
    let default_port = if tls { 443 } else { 80 };
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (
            host,
            port.parse::<u16>()
                .map_err(|_| OAuthError::Network(format!("invalid port in URL: {url}")))?,
        ),
        None => (authority, default_port),
    };
    if host.is_empty() {
        return Err(OAuthError::Network(format!("missing host in URL: {url}")));
    }
    Ok(ParsedUrl {
        tls,
        host: host.to_string(),
        port,
        path: path.to_string(),
    })
}

fn tls_config() -> Arc<rustls::ClientConfig> {
    static CONFIG: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let mut roots = rustls::RootCertStore::empty();
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            #[allow(deprecated)]
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            let config = rustls::ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .expect("ring provider supports the default TLS versions")
                .with_root_certificates(roots)
                .with_no_client_auth();
            Arc::new(config)
        })
        .clone()
}

trait IoStream: AsyncRead + tokio::io::AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + tokio::io::AsyncWrite + Unpin + Send> IoStream for T {}

async fn connect(url: &ParsedUrl) -> Result<Box<dyn IoStream>, OAuthError> {
    let tcp = TcpStream::connect((url.host.as_str(), url.port))
        .await
        .map_err(|err| OAuthError::Network(format!("{}: {err}", url.host)))?;
    let _ = tcp.set_nodelay(true);
    if !url.tls {
        return Ok(Box::new(tcp));
    }
    let server_name = ServerName::try_from(url.host.clone())
        .map_err(|err| OAuthError::Network(format!("invalid TLS name: {err}")))?;
    let connector = TlsConnector::from(tls_config());
    let tls = connector
        .connect(server_name, tcp)
        .await
        .map_err(|err| OAuthError::Network(format!("TLS handshake failed: {err}")))?;
    Ok(Box::new(tls))
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|window| window == b"\r\n\r\n")
}

/// Byte length of the whole response once headers announce a `Content-Length`.
fn announced_total(buf: &[u8]) -> Option<usize> {
    let end = find_header_end(buf)?;
    let head = String::from_utf8_lossy(&buf[..end]);
    for line in head.split("\r\n").skip(1) {
        if let Some((name, value)) = line.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-length")
            && let Ok(length) = value.trim().parse::<usize>()
        {
            return Some(end + 4 + length);
        }
    }
    None
}

fn parse_hex_size(line: &[u8]) -> Option<usize> {
    let text = std::str::from_utf8(line).ok()?;
    let size = text.split(';').next()?.trim();
    usize::from_str_radix(size, 16).ok()
}

fn decode_chunked(mut body: &[u8]) -> Result<Vec<u8>, OAuthError> {
    let mut out = Vec::new();
    loop {
        let line_end = body
            .windows(2)
            .position(|window| window == b"\r\n")
            .ok_or_else(|| OAuthError::Network("truncated chunked body".into()))?;
        let size = parse_hex_size(&body[..line_end])
            .ok_or_else(|| OAuthError::Network("invalid chunk size".into()))?;
        body = &body[line_end + 2..];
        if size == 0 {
            break;
        }
        if body.len() < size + 2 {
            return Err(OAuthError::Network("truncated chunk".into()));
        }
        out.extend_from_slice(&body[..size]);
        body = &body[size + 2..];
    }
    Ok(out)
}

fn parse_response(raw: &[u8]) -> Result<HttpResponse, OAuthError> {
    let split = find_header_end(raw)
        .ok_or_else(|| OAuthError::Network("incomplete HTTP response".into()))?;
    let head = String::from_utf8_lossy(&raw[..split]);
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or_default();
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| OAuthError::Network(format!("invalid status line: {status_line}")))?;
    let mut chunked = false;
    let mut content_length: Option<usize> = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim().to_ascii_lowercase();
        let value = value.trim();
        if name == "transfer-encoding" && value.to_ascii_lowercase().contains("chunked") {
            chunked = true;
        } else if name == "content-length" {
            content_length = value.parse::<usize>().ok();
        }
    }
    let body_raw = &raw[split + 4..];
    let body = if chunked {
        decode_chunked(body_raw)?
    } else if let Some(length) = content_length {
        body_raw[..body_raw.len().min(length)].to_vec()
    } else {
        body_raw.to_vec()
    };
    Ok(HttpResponse { status, body })
}

/// Perform one HTTP request; returns the status code and response body.
pub(crate) async fn request(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    timeout: Duration,
) -> Result<HttpResponse, OAuthError> {
    tokio::time::timeout(timeout, request_inner(method, url, headers, body))
        .await
        .map_err(|_| OAuthError::Network(format!("request to {url} timed out")))?
}

async fn request_inner(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
) -> Result<HttpResponse, OAuthError> {
    let parsed = parse_url(url)?;
    let mut stream = connect(&parsed).await?;

    let mut head = format!(
        "{method} {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: SenaraMail/1.1\r\nAccept: application/json\r\nConnection: close\r\n",
        parsed.path, parsed.host
    );
    for (name, value) in headers {
        head.push_str(name);
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    if let Some(bytes) = body {
        head.push_str(&format!("Content-Length: {}\r\n", bytes.len()));
    }
    head.push_str("\r\n");

    stream
        .write_all(head.as_bytes())
        .await
        .map_err(|err| OAuthError::Network(err.to_string()))?;
    if let Some(bytes) = body {
        stream
            .write_all(bytes)
            .await
            .map_err(|err| OAuthError::Network(err.to_string()))?;
    }
    stream
        .flush()
        .await
        .map_err(|err| OAuthError::Network(err.to_string()))?;

    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let read = stream
            .read(&mut chunk)
            .await
            .map_err(|err| OAuthError::Network(err.to_string()))?;
        if read == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..read]);
        if buf.len() > MAX_RESPONSE {
            return Err(OAuthError::Network("HTTP response too large".into()));
        }
        if let Some(total) = announced_total(&buf)
            && buf.len() >= total
        {
            break;
        }
    }
    parse_response(&buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_urls_with_and_without_ports() {
        let https = parse_url("https://oauth2.googleapis.com/token").unwrap();
        assert!(https.tls);
        assert_eq!(https.host, "oauth2.googleapis.com");
        assert_eq!(https.port, 443);
        assert_eq!(https.path, "/token");

        let local = parse_url("http://127.0.0.1:8080/cb?x=1").unwrap();
        assert!(!local.tls);
        assert_eq!(local.host, "127.0.0.1");
        assert_eq!(local.port, 8080);
        assert_eq!(local.path, "/cb?x=1");
        assert!(parse_url("ftp://example.com").is_err());
    }

    #[test]
    fn decodes_chunked_bodies() {
        let body = b"4\r\nWiki\r\n5\r\npedia\r\n0\r\n\r\n";
        assert_eq!(decode_chunked(body).unwrap(), b"Wikipedia");
    }

    #[test]
    fn parses_content_length_response() {
        let raw = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\n\r\n{\"ok\":true}";
        let response = parse_response(raw).unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.body, b"{\"ok\":true}");
    }
}
