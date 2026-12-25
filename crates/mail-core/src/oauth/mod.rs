//! OAuth 2.0 authorisation-code sign-in with PKCE and a loopback redirect.
//!
//! Used for Gmail / Google Workspace and Outlook.com / Microsoft 365, whose
//! IMAP and SMTP servers authenticate with SASL `XOAUTH2` bearer tokens. The
//! browser is always the system browser (RFC 8252); the authorisation code is
//! received by a one-shot loopback listener in this process, exchanged with
//! PKCE, and never shown to the user.
//!
//! This module contains no Tauri dependency: the desktop layer supplies the
//! client id / secret and stores the returned refresh token in the OS keyring.

mod callback;
mod http;

pub use callback::Loopback;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::Value;

use crate::imap::TlsMode;

/// Timeout applied to each token-endpoint HTTP request.
pub const HTTP_TIMEOUT: Duration = Duration::from_secs(30);

/// How long to wait for the user to finish signing in in the browser.
pub const BROWSER_TIMEOUT: Duration = Duration::from_secs(300);

/// Errors surfaced by the OAuth layer. No token material is ever included.
#[derive(Debug, thiserror::Error)]
pub enum OAuthError {
    #[error("network error: {0}")]
    Network(String),
    #[error("browser sign-in timed out")]
    BrowserTimeout,
    #[error("authorisation was cancelled")]
    Cancelled,
    #[error("OAuth state mismatch")]
    StateMismatch,
    #[error("invalid redirect: {0}")]
    InvalidRedirect(String),
    #[error("sign-in was rejected: {message}")]
    Rejected { status: u16, message: String },
    #[error("unexpected token response: {0}")]
    Token(String),
}

/// Supported OAuth mail providers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OAuthProvider {
    Google,
    Microsoft,
}

/// IMAP/SMTP endpoints for a provider once OAuth is granted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OAuthEndpoints {
    pub imap_host: &'static str,
    pub imap_port: u16,
    pub imap_tls: TlsMode,
    pub smtp_host: &'static str,
    pub smtp_port: u16,
    pub smtp_tls: TlsMode,
}

impl OAuthProvider {
    pub const ALL: [OAuthProvider; 2] = [OAuthProvider::Google, OAuthProvider::Microsoft];

    /// Stable identifier stored in the database / passed over IPC.
    pub fn id(self) -> &'static str {
        match self {
            OAuthProvider::Google => "google",
            OAuthProvider::Microsoft => "microsoft",
        }
    }

    /// Parse the identifier (accepts common aliases).
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "google" | "gmail" | "googlemail" => Some(OAuthProvider::Google),
            "microsoft" | "outlook" | "office365" | "m365" => Some(OAuthProvider::Microsoft),
            _ => None,
        }
    }

    /// Value stored in `accounts.provider` for accounts created through OAuth.
    pub fn account_provider(self) -> &'static str {
        match self {
            OAuthProvider::Google => "gmail",
            OAuthProvider::Microsoft => "outlook",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            OAuthProvider::Google => "Google · Gmail",
            OAuthProvider::Microsoft => "Microsoft · Outlook / 365",
        }
    }

    pub fn label_en(self) -> &'static str {
        match self {
            OAuthProvider::Google => "Google · Gmail",
            OAuthProvider::Microsoft => "Microsoft · Outlook / 365",
        }
    }

    pub fn auth_endpoint(self) -> &'static str {
        match self {
            OAuthProvider::Google => "https://accounts.google.com/o/oauth2/v2/auth",
            OAuthProvider::Microsoft => {
                "https://login.microsoftonline.com/common/oauth2/v2.0/authorize"
            }
        }
    }

    pub fn token_endpoint(self) -> &'static str {
        match self {
            OAuthProvider::Google => "https://oauth2.googleapis.com/token",
            OAuthProvider::Microsoft => {
                "https://login.microsoftonline.com/common/oauth2/v2.0/token"
            }
        }
    }

    /// Scopes requested at the authorisation endpoint.
    pub fn scopes(self) -> &'static str {
        match self {
            // `https://mail.google.com/` is Google's IMAP/SMTP XOAUTH2 scope.
            OAuthProvider::Google => "openid email https://mail.google.com/",
            OAuthProvider::Microsoft => {
                "offline_access openid email profile https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send"
            }
        }
    }

    /// Whether this provider's desktop client also carries a client secret
    /// (Google "Desktop app" credentials do; Microsoft public clients do not).
    pub fn uses_client_secret(self) -> bool {
        matches!(self, OAuthProvider::Google)
    }

    /// IMAP / SMTP endpoints that accept the resulting access token.
    pub fn endpoints(self) -> OAuthEndpoints {
        match self {
            OAuthProvider::Google => OAuthEndpoints {
                imap_host: "imap.gmail.com",
                imap_port: 993,
                imap_tls: TlsMode::Implicit,
                smtp_host: "smtp.gmail.com",
                smtp_port: 465,
                smtp_tls: TlsMode::Implicit,
            },
            OAuthProvider::Microsoft => OAuthEndpoints {
                imap_host: "outlook.office365.com",
                imap_port: 993,
                imap_tls: TlsMode::Implicit,
                smtp_host: "smtp.office365.com",
                smtp_port: 587,
                smtp_tls: TlsMode::StartTls,
            },
        }
    }

    /// Build the browser authorisation URL for this provider.
    pub fn auth_url(
        self,
        client_id: &str,
        redirect_uri: &str,
        state: &str,
        code_challenge: &str,
    ) -> String {
        let mut params: Vec<(&str, &str)> = vec![
            ("client_id", client_id),
            ("redirect_uri", redirect_uri),
            ("response_type", "code"),
            ("scope", self.scopes()),
            ("state", state),
            ("code_challenge", code_challenge),
            ("code_challenge_method", "S256"),
        ];
        match self {
            OAuthProvider::Google => {
                params.push(("access_type", "offline"));
                // select_account lets users with several Google accounts pick one;
                // consent guarantees a refresh token is issued for this client.
                params.push(("prompt", "select_account consent"));
            }
            OAuthProvider::Microsoft => {
                params.push(("response_mode", "query"));
                params.push(("prompt", "select_account"));
            }
        }
        let query = params
            .iter()
            .map(|(key, value)| format!("{}={}", form_encode(key), form_encode(value)))
            .collect::<Vec<_>>()
            .join("&");
        format!("{}?{}", self.auth_endpoint(), query)
    }
}

/// PKCE verifier / challenge pair (RFC 7636, S256).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PkcePair {
    pub verifier: String,
    pub challenge: String,
}

/// URL-safe base64url (unpadded) SHA-256 challenge for a verifier.
pub fn pkce_challenge(verifier: &str) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest.as_ref())
}

/// Generate a fresh PKCE verifier (86 URL-safe characters) and challenge.
pub fn generate_pkce() -> Result<PkcePair, OAuthError> {
    let verifier = random_token(64)?;
    let challenge = pkce_challenge(&verifier);
    Ok(PkcePair {
        verifier,
        challenge,
    })
}

/// Generate an unguessable `state` value for CSRF protection.
pub fn generate_state() -> Result<String, OAuthError> {
    random_token(32)
}

fn random_token(bytes: usize) -> Result<String, OAuthError> {
    let rng = SystemRandom::new();
    let mut buf = vec![0u8; bytes];
    rng.fill(&mut buf)
        .map_err(|_| OAuthError::Network("secure random generator unavailable".into()))?;
    Ok(URL_SAFE_NO_PAD.encode(buf))
}

/// Percent-encode a value for an application/x-www-form-urlencoded body or
/// query string (spaces become `%20`, which every provider accepts).
pub fn form_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => {
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
    out
}

fn encode_form(fields: &[(&str, &str)]) -> String {
    fields
        .iter()
        .map(|(key, value)| format!("{}={}", form_encode(key), form_encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Tokens returned by an authorisation-code exchange or refresh.
#[derive(Debug, Clone)]
pub struct TokenBundle {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_in: Option<i64>,
    /// OpenID Connect identity token (contains e-mail / name claims).
    pub id_token: Option<String>,
}

fn parse_token_response(status: u16, body: &[u8]) -> Result<TokenBundle, OAuthError> {
    let value: Value = serde_json::from_slice(body)
        .map_err(|_| OAuthError::Token(format!("HTTP {status} with a non-JSON body")))?;
    if let Some(error) = value.get("error").and_then(Value::as_str) {
        let description = value
            .get("error_description")
            .and_then(Value::as_str)
            .unwrap_or("");
        let message = if description.is_empty() {
            error.to_string()
        } else {
            format!("{error}: {description}")
        };
        return Err(OAuthError::Rejected { status, message });
    }
    if !(200..300).contains(&status) {
        return Err(OAuthError::Rejected {
            status,
            message: format!("HTTP {status}"),
        });
    }
    let access_token = value
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
        .ok_or_else(|| OAuthError::Token("missing access_token".into()))?
        .to_string();
    let refresh_token = value
        .get("refresh_token")
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
        .map(str::to_string);
    let id_token = value
        .get("id_token")
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
        .map(str::to_string);
    let expires_in = value.get("expires_in").and_then(|raw| {
        raw.as_i64()
            .or_else(|| raw.as_str().and_then(|text| text.parse::<i64>().ok()))
    });
    Ok(TokenBundle {
        access_token,
        refresh_token,
        expires_in,
        id_token,
    })
}

async fn post_token(
    provider: OAuthProvider,
    fields: &[(&str, &str)],
) -> Result<TokenBundle, OAuthError> {
    let body = encode_form(fields);
    let response = http::request(
        "POST",
        provider.token_endpoint(),
        &[("Content-Type", "application/x-www-form-urlencoded")],
        Some(body.as_bytes()),
        HTTP_TIMEOUT,
    )
    .await?;
    parse_token_response(response.status, &response.body)
}

fn exchange_form<'a>(
    provider: OAuthProvider,
    client_id: &'a str,
    client_secret: Option<&'a str>,
    code: &'a str,
    code_verifier: &'a str,
    redirect_uri: &'a str,
) -> Vec<(&'a str, &'a str)> {
    let mut fields: Vec<(&str, &str)> = vec![
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", redirect_uri),
        ("client_id", client_id),
        ("code_verifier", code_verifier),
    ];
    if provider == OAuthProvider::Microsoft {
        fields.push(("scope", provider.scopes()));
    }
    if let Some(secret) = client_secret.filter(|secret| !secret.is_empty()) {
        fields.push(("client_secret", secret));
    }
    fields
}

/// Exchange an authorisation code for tokens (PKCE verifier included).
pub async fn exchange_code(
    provider: OAuthProvider,
    client_id: &str,
    client_secret: Option<&str>,
    code: &str,
    code_verifier: &str,
    redirect_uri: &str,
) -> Result<TokenBundle, OAuthError> {
    let fields = exchange_form(
        provider,
        client_id,
        client_secret,
        code,
        code_verifier,
        redirect_uri,
    );
    post_token(provider, &fields).await
}

fn refresh_form<'a>(
    provider: OAuthProvider,
    client_id: &'a str,
    client_secret: Option<&'a str>,
    refresh_token: &'a str,
) -> Vec<(&'a str, &'a str)> {
    let mut fields: Vec<(&str, &str)> = vec![
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
        ("client_id", client_id),
    ];
    if provider == OAuthProvider::Microsoft {
        fields.push(("scope", provider.scopes()));
    }
    if let Some(secret) = client_secret.filter(|secret| !secret.is_empty()) {
        fields.push(("client_secret", secret));
    }
    fields
}

/// Obtain a fresh access token from a stored refresh token.
pub async fn refresh_access_token(
    provider: OAuthProvider,
    client_id: &str,
    client_secret: Option<&str>,
    refresh_token: &str,
) -> Result<TokenBundle, OAuthError> {
    let fields = refresh_form(provider, client_id, client_secret, refresh_token);
    post_token(provider, &fields).await
}

/// Identity claims extracted from an OpenID Connect `id_token`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub email: String,
    pub display_name: String,
}

/// Read `email` / `name` from the unverified payload of an `id_token`.
///
/// The token arrives directly from the provider's token endpoint over TLS,
/// so decrypting the payload locally is sufficient to learn who signed in
/// (no API call is made with this claim; the token itself is never trusted
/// as an authorisation credential for API requests).
pub fn identity_from_id_token(id_token: &str) -> Option<Identity> {
    let payload = id_token.split('.').nth(1)?;
    let bytes = URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    let email = ["email", "preferred_username", "upn"]
        .iter()
        .find_map(|key| value.get(*key).and_then(Value::as_str))
        .map(str::trim)
        .filter(|candidate| candidate.contains('@'))?
        .to_ascii_lowercase();
    let display_name = value
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    Some(Identity {
        email,
        display_name,
    })
}

/// Debug helper: describe providers/endpoints deterministically for tests.
pub fn provider_table() -> BTreeMap<&'static str, &'static str> {
    OAuthProvider::ALL
        .iter()
        .map(|provider| (provider.id(), provider.token_endpoint()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_matches_rfc7636_vector() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            pkce_challenge(verifier),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        let generated = generate_pkce().unwrap();
        assert!((43..=128).contains(&generated.verifier.len()));
        assert_eq!(generated.challenge, pkce_challenge(&generated.verifier));
        assert_ne!(generate_state().unwrap(), generate_state().unwrap());
    }

    #[test]
    fn auth_urls_carry_required_parameters() {
        let google = OAuthProvider::Google.auth_url(
            "cid.apps.googleusercontent.com",
            "http://localhost:4567/callback",
            "state123",
            "challenge123",
        );
        assert!(google.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"));
        assert!(google.contains("client_id=cid.apps.googleusercontent.com"));
        assert!(google.contains("redirect_uri=http%3A%2F%2Flocalhost%3A4567%2Fcallback"));
        assert!(google.contains("code_challenge_method=S256"));
        assert!(google.contains("access_type=offline"));
        assert!(google.contains("scope=openid%20email%20https%3A%2F%2Fmail.google.com%2F"));

        let microsoft = OAuthProvider::Microsoft.auth_url(
            "client-id",
            "http://localhost:4567/callback",
            "state123",
            "challenge123",
        );
        assert!(
            microsoft
                .starts_with("https://login.microsoftonline.com/common/oauth2/v2.0/authorize?")
        );
        assert!(microsoft.contains("IMAP.AccessAsUser.All"));
        assert!(microsoft.contains("SMTP.Send"));
        assert!(microsoft.contains("offline_access"));
    }

    #[test]
    fn decodes_identity_from_id_token() {
        let payload =
            URL_SAFE_NO_PAD.encode(r#"{"email":"Alice@Example.com","name":"Alice Chen"}"#);
        let token = format!("header.{payload}.signature");
        let identity = identity_from_id_token(&token).unwrap();
        assert_eq!(identity.email, "alice@example.com");
        assert_eq!(identity.display_name, "Alice Chen");

        let work = URL_SAFE_NO_PAD.encode(r#"{"preferred_username":"bob@outlook.com"}"#);
        let identity = identity_from_id_token(&format!("h.{work}.s")).unwrap();
        assert_eq!(identity.email, "bob@outlook.com");
        assert!(identity.display_name.is_empty());
        assert!(identity_from_id_token("not-a-jwt").is_none());
    }

    #[test]
    fn parses_token_responses_and_errors() {
        let bundle = parse_token_response(
            200,
            br#"{"access_token":"at","refresh_token":"rt","expires_in":3599,"id_token":"idt"}"#,
        )
        .unwrap();
        assert_eq!(bundle.access_token, "at");
        assert_eq!(bundle.refresh_token.as_deref(), Some("rt"));
        assert_eq!(bundle.expires_in, Some(3599));
        assert_eq!(bundle.id_token.as_deref(), Some("idt"));

        // String-encoded expiry is tolerated.
        let bundle =
            parse_token_response(200, br#"{"access_token":"at","expires_in":"3600"}"#).unwrap();
        assert_eq!(bundle.expires_in, Some(3600));
        assert!(bundle.refresh_token.is_none());

        let err = parse_token_response(
            400,
            br#"{"error":"invalid_grant","error_description":"Bad Request"}"#,
        )
        .unwrap_err();
        assert!(matches!(err, OAuthError::Rejected { status: 400, .. }));
        assert!(err.to_string().contains("invalid_grant"));
        assert!(parse_token_response(502, b"<html>bad gateway</html>").is_err());
    }

    #[test]
    fn providers_report_expected_endpoints() {
        let google = OAuthProvider::Google.endpoints();
        assert_eq!(google.imap_host, "imap.gmail.com");
        assert_eq!(google.smtp_port, 465);
        let microsoft = OAuthProvider::Microsoft.endpoints();
        assert_eq!(microsoft.imap_host, "outlook.office365.com");
        assert_eq!(microsoft.smtp_tls, TlsMode::StartTls);
        assert_eq!(
            OAuthProvider::parse("outlook"),
            Some(OAuthProvider::Microsoft)
        );
        assert_eq!(OAuthProvider::parse("gmail"), Some(OAuthProvider::Google));
        assert_eq!(OAuthProvider::parse("other"), None);
        assert_eq!(provider_table().len(), 2);
    }

    #[test]
    fn encodes_form_values() {
        assert_eq!(form_encode("a b/c"), "a%20b%2Fc");
        assert_eq!(
            encode_form(&[("grant_type", "refresh_token"), ("scope", "a b")]),
            "grant_type=refresh_token&scope=a%20b"
        );
    }

    #[test]
    fn token_forms_carry_pkce_and_provider_specific_fields() {
        let google = exchange_form(
            OAuthProvider::Google,
            "cid",
            Some("csecret"),
            "the-code",
            "verifier",
            "http://localhost:1234/callback",
        );
        assert!(google.contains(&("grant_type", "authorization_code")));
        assert!(google.contains(&("code_verifier", "verifier")));
        assert!(google.contains(&("client_secret", "csecret")));
        assert!(!google.iter().any(|(key, _)| *key == "scope"));

        let microsoft = exchange_form(
            OAuthProvider::Microsoft,
            "cid",
            None,
            "the-code",
            "verifier",
            "http://localhost:1234/callback",
        );
        assert!(
            microsoft
                .iter()
                .any(|(key, value)| *key == "scope" && value.contains("IMAP"))
        );
        assert!(!microsoft.iter().any(|(key, _)| *key == "client_secret"));

        let refresh = refresh_form(OAuthProvider::Microsoft, "cid", None, "rt");
        assert_eq!(refresh[0], ("grant_type", "refresh_token"));
        assert!(refresh.contains(&("refresh_token", "rt")));
        assert!(refresh.iter().any(|(key, _)| *key == "scope"));
        assert!(!refresh.iter().any(|(key, _)| *key == "client_secret"));

        let google_refresh = refresh_form(OAuthProvider::Google, "cid", Some("secret"), "rt");
        assert!(google_refresh.contains(&("client_secret", "secret")));
    }

    #[tokio::test]
    async fn posts_form_and_parses_token_from_a_local_server() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 1024];
            let header_end = loop {
                let read = socket.read(&mut chunk).await.unwrap();
                assert!(read > 0);
                buf.extend_from_slice(&chunk[..read]);
                if let Some(index) = buf.windows(4).position(|window| window == b"\r\n\r\n") {
                    break index;
                }
            };
            let head = String::from_utf8_lossy(&buf[..header_end]).to_ascii_lowercase();
            let length: usize = head
                .lines()
                .find_map(|line| line.strip_prefix("content-length:"))
                .map(|value| value.trim().parse().unwrap())
                .unwrap();
            while buf.len() < header_end + 4 + length {
                let read = socket.read(&mut chunk).await.unwrap();
                buf.extend_from_slice(&chunk[..read]);
            }
            let request_body = String::from_utf8_lossy(&buf[header_end + 4..]).into_owned();
            assert!(request_body.contains("grant_type=refresh_token"));
            assert!(request_body.contains("refresh_token=rt-1"));
            assert!(request_body.contains("client_secret=s3cret"));

            let payload = br#"{"access_token":"fresh","refresh_token":"rt-2","expires_in":3600}"#;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                payload.len()
            );
            socket.write_all(response.as_bytes()).await.unwrap();
            socket.write_all(payload).await.unwrap();
            socket.flush().await.unwrap();
        });

        let form = encode_form(&refresh_form(
            OAuthProvider::Google,
            "cid",
            Some("s3cret"),
            "rt-1",
        ));
        let response = http::request(
            "POST",
            &format!("http://127.0.0.1:{port}/token"),
            &[("Content-Type", "application/x-www-form-urlencoded")],
            Some(form.as_bytes()),
            Duration::from_secs(5),
        )
        .await
        .unwrap();
        assert_eq!(response.status, 200);
        let bundle = parse_token_response(response.status, &response.body).unwrap();
        assert_eq!(bundle.access_token, "fresh");
        assert_eq!(bundle.refresh_token.as_deref(), Some("rt-2"));
        server.await.unwrap();
    }
}
