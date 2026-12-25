//! IMAP connection layer for Senara Mail.
//!
//! `async-imap` 0.12 is transport agnostic and reads/writes through the
//! `tokio::io` traits (`AsyncRead + AsyncWrite`). We dial TCP ourselves and
//! optionally wrap it in rustls - either implicit TLS (normally port 993) or
//! STARTTLS (normally port 143) - using the Mozilla root store
//! (`webpki-roots`) plus optional extra roots for private CAs.
//!
//! This module is pure Rust and independent from Tauri; the desktop layer
//! only talks to the types re-exported from [`super`].

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll};
use std::time::Duration;

use async_imap::extensions::idle::IdleResponse;
use async_imap::types::{Fetch, Flag};
use async_imap::{Client, Session};
use futures_util::TryStreamExt;
use rustls::pki_types::{CertificateDer, ServerName};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

use super::utf7;

/// Errors surfaced by the IMAP connection layer.
#[derive(Debug, thiserror::Error)]
pub enum ImapError {
    #[error("could not connect to {target}: {reason}")]
    Connect { target: String, reason: String },
    #[error("TLS error: {0}")]
    Tls(String),
    #[error("IMAP protocol error: {0}")]
    Protocol(String),
    #[error("authentication failed: {0}")]
    AuthFailed(String),
    #[error("timed out during {0}")]
    Timeout(&'static str),
    #[error("connection closed: {0}")]
    ConnectionClosed(String),
}

impl ImapError {
    /// Whether the failure means the session is gone and the caller should
    /// dial a fresh connection instead of retrying the same session.
    pub fn is_reconnectable(&self) -> bool {
        matches!(
            self,
            ImapError::Connect { .. }
                | ImapError::Tls(_)
                | ImapError::Timeout(_)
                | ImapError::ConnectionClosed(_)
        )
    }
}

// ---------------------------------------------------------------------------
// Transport: TCP (+ optional rustls) bridged to futures_io for async-imap.
// ---------------------------------------------------------------------------

trait AsyncStream: AsyncRead + AsyncWrite + Unpin + Send + fmt::Debug {}
impl<T> AsyncStream for T where T: AsyncRead + AsyncWrite + Unpin + Send + fmt::Debug {}

struct BoxedStream(Box<dyn AsyncStream>);

impl BoxedStream {
    fn new<S>(stream: S) -> Self
    where
        S: AsyncStream + 'static,
    {
        Self(Box::new(stream))
    }
}

impl fmt::Debug for BoxedStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ImapStream")
    }
}

impl AsyncRead for BoxedStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut *self.0).poll_read(cx, buf)
    }
}

impl AsyncWrite for BoxedStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut *self.0).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut *self.0).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut *self.0).poll_shutdown(cx)
    }
}

/// Build a rustls client configuration trusting the Mozilla root store plus
/// any caller-supplied roots (private CAs / test doubles).
fn build_tls_config(extra_roots: &[CertificateDer<'static>]) -> Arc<rustls::ClientConfig> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    for cert in extra_roots {
        let _ = roots.add(cert.clone());
    }
    // `ring` is used instead of `aws-lc-rs` so Windows GNU toolchains build without
    // CMake/NASM. rustls flags `ring` as deprecated for lacking post-quantum key
    // exchange; acceptable for the V1 threshold and easy to swap later.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("ring provider supports the default TLS versions")
        .with_root_certificates(roots)
        .with_no_client_auth();
    Arc::new(config)
}

/// Shared rustls client configuration using the Mozilla root store (webpki-roots).
///
/// When no extra roots are supplied the default configuration is built once and
/// reused; custom roots (private CA / tests) build a per-config instance.
fn tls_config(extra_roots: &[CertificateDer<'static>]) -> Arc<rustls::ClientConfig> {
    if extra_roots.is_empty() {
        static CONFIG: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
        CONFIG.get_or_init(|| build_tls_config(&[])).clone()
    } else {
        build_tls_config(extra_roots)
    }
}

/// How the TCP connection is protected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TlsMode {
    /// TLS from the first byte (normally port 993). The default.
    Implicit,
    /// Plaintext greeting, then `STARTTLS` before authenticating (normally port 143).
    StartTls,
    /// No TLS at all. Intended for local test doubles only.
    None,
}

// ---------------------------------------------------------------------------
// Configuration
// ---------------------------------------------------------------------------

/// How the IMAP session authenticates with the configured secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImapAuthMode {
    /// Classic `LOGIN` with a password / authorisation code / app password.
    Password,
    /// SASL `AUTHENTICATE XOAUTH2`; the secret is an OAuth 2.0 access token.
    OAuth2,
}

/// Everything needed to open an IMAP session for one account.
///
/// `Debug` is implemented manually so the password / authorisation code is
/// never printed in logs.
#[derive(Clone)]
pub struct ImapConfig {
    pub host: String,
    pub port: u16,
    pub username: String,
    password: String,
    /// Transport security mode (implicit TLS / STARTTLS / none).
    pub tls: TlsMode,
    /// Authentication mechanism (`LOGIN` or `XOAUTH2`).
    pub auth: ImapAuthMode,
    pub connect_timeout: Duration,
    pub command_timeout: Duration,
    /// Extra root certificates trusted in addition to the Mozilla store
    /// (private CA for self-hosted servers, or a test double).
    pub extra_roots: Vec<CertificateDer<'static>>,
}

impl ImapConfig {
    /// Implicit-TLS configuration for a real provider endpoint.
    pub fn new(
        host: impl Into<String>,
        port: u16,
        username: impl Into<String>,
        password: impl Into<String>,
    ) -> Self {
        Self {
            host: host.into(),
            port,
            username: username.into(),
            password: password.into(),
            tls: TlsMode::Implicit,
            auth: ImapAuthMode::Password,
            connect_timeout: Duration::from_secs(20),
            command_timeout: Duration::from_secs(30),
            extra_roots: Vec::new(),
        }
    }

    /// Authenticate with SASL `XOAUTH2` using the configured secret as an
    /// OAuth 2.0 access token.
    pub fn with_oauth2(mut self) -> Self {
        self.auth = ImapAuthMode::OAuth2;
        self
    }

    /// STARTTLS configuration (plaintext greeting, upgrade before `LOGIN`).
    pub fn starttls(
        host: impl Into<String>,
        port: u16,
        username: impl Into<String>,
        password: impl Into<String>,
    ) -> Self {
        let mut config = Self::new(host, port, username, password);
        config.tls = TlsMode::StartTls;
        config
    }

    /// Plain-TCP configuration (no TLS). Intended for local test doubles only.
    pub fn plaintext(
        host: impl Into<String>,
        port: u16,
        username: impl Into<String>,
        password: impl Into<String>,
    ) -> Self {
        let mut config = Self::new(host, port, username, password);
        config.tls = TlsMode::None;
        config
    }
}

impl fmt::Debug for ImapConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImapConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .field("tls", &self.tls)
            .finish()
    }
}

// ---------------------------------------------------------------------------
// Result types
// ---------------------------------------------------------------------------

/// One mailbox as returned by `LIST`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailboxInfo {
    /// Human-readable name (modified UTF-7 decoded).
    pub name: String,
    /// Wire name exactly as the server sent it.
    pub raw_name: String,
    pub delimiter: Option<String>,
    pub attributes: Vec<String>,
    /// `false` when the server marks the entry `\Noselect` (container only).
    pub selectable: bool,
}

/// Summary returned by `SELECT`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MailboxStatus {
    pub exists: u32,
    pub recent: u32,
    pub unseen: Option<u32>,
    pub uid_validity: Option<u32>,
    pub uid_next: Option<u32>,
}

/// A message header fetched with `UID FETCH ... BODY.PEEK[HEADER]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedHeader {
    pub uid: u32,
    /// Flags in IMAP notation, e.g. `\Seen`.
    pub flags: Vec<String>,
    pub size: Option<u32>,
    /// `INTERNALDATE` as Unix seconds.
    pub internal_date: Option<i64>,
    /// Raw RFC 5322 header bytes.
    pub header: Vec<u8>,
}

/// How [`ImapConnection::store_flags`] should change the flag set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlagMode {
    Add,
    Remove,
    Replace,
}

impl FlagMode {
    fn prefix(self) -> &'static str {
        match self {
            FlagMode::Add => "+",
            FlagMode::Remove => "-",
            FlagMode::Replace => "",
        }
    }
}

/// Outcome of one round of `IDLE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdleEvent {
    /// The server pushed new data (EXISTS / FETCH / EXPUNGE …).
    NewData,
    /// No notification arrived within the wait window; re-issue IDLE.
    Timeout,
    /// Any other idle response; callers should re-issue IDLE.
    Other,
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

async fn cmd<T, Fut>(label: &'static str, timeout: Duration, fut: Fut) -> Result<T, ImapError>
where
    Fut: Future<Output = Result<T, async_imap::error::Error>>,
{
    match tokio::time::timeout(timeout, fut).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(err)) => Err(classify_command_error(err)),
        Err(_) => Err(ImapError::Timeout(label)),
    }
}

/// `Some(reason)` when the error means the socket is gone and the session is
/// no longer usable (the caller should reconnect).
fn connection_closed_reason(err: &async_imap::error::Error) -> Option<String> {
    use async_imap::error::Error as Proto;
    match err {
        Proto::ConnectionLost => Some("server closed the connection".to_string()),
        Proto::Io(io_err) => Some(io_err.to_string()),
        _ => None,
    }
}

fn classify_command_error(err: async_imap::error::Error) -> ImapError {
    match connection_closed_reason(&err) {
        Some(reason) => ImapError::ConnectionClosed(reason),
        None => ImapError::Protocol(err.to_string()),
    }
}

fn flag_to_string(flag: Flag<'_>) -> String {
    match flag {
        Flag::Seen => "\\Seen".to_string(),
        Flag::Answered => "\\Answered".to_string(),
        Flag::Flagged => "\\Flagged".to_string(),
        Flag::Deleted => "\\Deleted".to_string(),
        Flag::Draft => "\\Draft".to_string(),
        Flag::Recent => "\\Recent".to_string(),
        Flag::MayCreate => "\\*".to_string(),
        Flag::Custom(name) => name.into_owned(),
    }
}

async fn handshake(
    stream: BoxedStream,
    host: &str,
    extra_roots: &[CertificateDer<'static>],
    timeout: Duration,
) -> Result<BoxedStream, ImapError> {
    let server_name =
        ServerName::try_from(host.to_string()).map_err(|err| ImapError::Tls(err.to_string()))?;
    let connector = TlsConnector::from(tls_config(extra_roots));
    match tokio::time::timeout(timeout, connector.connect(server_name, stream)).await {
        Ok(Ok(tls)) => Ok(BoxedStream::new(tls)),
        Ok(Err(err)) => Err(ImapError::Tls(err.to_string())),
        Err(_) => Err(ImapError::Timeout("tls handshake")),
    }
}

async fn dial(config: &ImapConfig) -> Result<Session<BoxedStream>, ImapError> {
    let target = format!("{}:{}", config.host, config.port);
    let tcp = match tokio::time::timeout(
        config.connect_timeout,
        TcpStream::connect((config.host.as_str(), config.port)),
    )
    .await
    {
        Ok(Ok(stream)) => stream,
        Ok(Err(err)) => {
            return Err(ImapError::Connect {
                target,
                reason: err.to_string(),
            });
        }
        Err(_) => return Err(ImapError::Timeout("tcp connect")),
    };
    let _ = tcp.set_nodelay(true);

    let mut stream = BoxedStream::new(tcp);
    if config.tls == TlsMode::Implicit {
        stream = handshake(
            stream,
            &config.host,
            &config.extra_roots,
            config.connect_timeout,
        )
        .await?;
    }

    let mut client = Client::new(stream);

    // The server greeting must be consumed before any command is issued.
    match tokio::time::timeout(config.command_timeout, client.read_response()).await {
        Ok(Ok(Some(_greeting))) => {}
        Ok(Ok(None)) => {
            return Err(ImapError::ConnectionClosed(
                "connection closed before server greeting".to_string(),
            ));
        }
        Ok(Err(err)) => return Err(ImapError::ConnectionClosed(err.to_string())),
        Err(_) => return Err(ImapError::Timeout("server greeting")),
    }

    if config.tls == TlsMode::StartTls {
        // RFC 3501 §6.2.1: the plaintext session must be upgraded before LOGIN.
        match tokio::time::timeout(
            config.command_timeout,
            client.run_command_and_check_ok("STARTTLS", None),
        )
        .await
        {
            Ok(Ok(())) => {}
            Ok(Err(err)) => return Err(classify_command_error(err)),
            Err(_) => return Err(ImapError::Timeout("starttls")),
        }
        // No fresh greeting is sent after a successful STARTTLS handshake.
        let upgraded = handshake(
            client.into_inner(),
            &config.host,
            &config.extra_roots,
            config.connect_timeout,
        )
        .await?;
        client = Client::new(upgraded);
    }

    let login = if config.auth == ImapAuthMode::OAuth2 {
        // SASL XOAUTH2: the server may send one base64 challenge (error detail)
        // on failure; our authenticator always answers with the bearer blob.
        struct Xoauth2<'a> {
            user: &'a str,
            access_token: &'a str,
        }
        impl async_imap::Authenticator for Xoauth2<'_> {
            type Response = String;
            fn process(&mut self, _challenge: &[u8]) -> Self::Response {
                format!(
                    "user={}\x01auth=Bearer {}\x01\x01",
                    self.user, self.access_token
                )
            }
        }
        tokio::time::timeout(
            config.command_timeout,
            client.authenticate(
                "XOAUTH2",
                Xoauth2 {
                    user: &config.username,
                    access_token: &config.password,
                },
            ),
        )
        .await
    } else {
        tokio::time::timeout(
            config.command_timeout,
            client.login(&config.username, &config.password),
        )
        .await
    };
    match login {
        Ok(Ok(session)) => Ok(session),
        Ok(Err((err, _client))) => Err(match connection_closed_reason(&err) {
            Some(reason) => ImapError::ConnectionClosed(reason),
            None => ImapError::AuthFailed(err.to_string()),
        }),
        Err(_) => Err(ImapError::Timeout("login")),
    }
}

// ---------------------------------------------------------------------------
// Connection wrapper
// ---------------------------------------------------------------------------

/// An authenticated IMAP session with the operations the sync engine needs.
pub struct ImapConnection {
    session: Session<BoxedStream>,
    host: String,
    timeout: Duration,
}

impl fmt::Debug for ImapConnection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImapConnection")
            .field("host", &self.host)
            .finish_non_exhaustive()
    }
}

impl ImapConnection {
    /// Dial, read the greeting and log in.
    pub async fn connect(config: &ImapConfig) -> Result<Self, ImapError> {
        let session = dial(config).await?;
        Ok(Self {
            session,
            host: config.host.clone(),
            timeout: config.command_timeout,
        })
    }

    /// The IMAP host this session is bound to.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// `LIST "" "*"` — every mailbox, with modified UTF-7 names decoded.
    pub async fn list_mailboxes(&mut self) -> Result<Vec<MailboxInfo>, ImapError> {
        let timeout = self.command_timeout();
        let stream = cmd(
            "list mailboxes",
            timeout,
            self.session.list(None, Some("*")),
        )
        .await?;
        let names = cmd(
            "list mailboxes stream",
            timeout,
            stream.try_collect::<Vec<_>>(),
        )
        .await?;

        Ok(names
            .into_iter()
            .map(|entry| {
                let raw_name = entry.name().to_string();
                let name = utf7::decode(&raw_name).unwrap_or_else(|_| raw_name.clone());
                let attributes: Vec<String> = entry
                    .attributes()
                    .iter()
                    .map(|a| format!("{a:?}"))
                    .collect();
                let selectable = !attributes
                    .iter()
                    .any(|attr| attr.eq_ignore_ascii_case("NoSelect"));
                MailboxInfo {
                    name,
                    raw_name,
                    delimiter: entry.delimiter().map(str::to_string),
                    attributes,
                    selectable,
                }
            })
            .collect())
    }

    /// `SELECT <mailbox>` (read-write). Returns the mailbox status summary.
    pub async fn select(&mut self, mailbox: &str) -> Result<MailboxStatus, ImapError> {
        let encoded = utf7::encode(mailbox);
        let timeout = self.command_timeout();
        let selected = cmd("select mailbox", timeout, self.session.select(encoded)).await?;
        Ok(MailboxStatus {
            exists: selected.exists,
            recent: selected.recent,
            unseen: selected.unseen,
            uid_validity: selected.uid_validity,
            uid_next: selected.uid_next,
        })
    }

    /// `UID SEARCH <query>` — sorted ascending so callers can take the max UID.
    pub async fn uid_search(&mut self, query: &str) -> Result<Vec<u32>, ImapError> {
        let timeout = self.command_timeout();
        let found = cmd("uid search", timeout, self.session.uid_search(query)).await?;
        let mut uids: Vec<u32> = found.into_iter().collect();
        uids.sort_unstable();
        Ok(uids)
    }

    /// Fetch flags/size/date and the raw header for every message in `uid_set`.
    ///
    /// Uses `BODY.PEEK[HEADER]` so the `\Seen` flag is never set as a side effect.
    pub async fn fetch_headers(&mut self, uid_set: &str) -> Result<Vec<FetchedHeader>, ImapError> {
        let timeout = self.command_timeout();
        let stream = cmd(
            "uid fetch headers",
            timeout,
            self.session.uid_fetch(
                uid_set,
                "(UID FLAGS RFC822.SIZE INTERNALDATE BODY.PEEK[HEADER])",
            ),
        )
        .await?;
        let fetches: Vec<Fetch> = cmd(
            "uid fetch headers stream",
            timeout,
            stream.try_collect::<Vec<_>>(),
        )
        .await?;

        Ok(fetches
            .into_iter()
            .map(|fetch| FetchedHeader {
                uid: fetch.uid.unwrap_or(0),
                flags: fetch.flags().map(flag_to_string).collect(),
                size: fetch.size,
                internal_date: fetch.internal_date().map(|date| date.timestamp()),
                header: fetch.header().unwrap_or_default().to_vec(),
            })
            .collect())
    }

    /// Fetch the full raw RFC 5322 source of one message (`BODY.PEEK[]`).
    pub async fn fetch_raw(&mut self, uid: u32) -> Result<Option<Vec<u8>>, ImapError> {
        let timeout = self.command_timeout();
        let stream = cmd(
            "uid fetch body",
            timeout,
            self.session.uid_fetch(uid.to_string(), "BODY.PEEK[]"),
        )
        .await?;
        let fetches: Vec<Fetch> = cmd(
            "uid fetch body stream",
            timeout,
            stream.try_collect::<Vec<_>>(),
        )
        .await?;
        Ok(fetches
            .into_iter()
            .find_map(|fetch| fetch.body().map(|body| body.to_vec())))
    }

    /// `UID STORE <uid_set> <+-FLAGS.SILENT> (...)`.
    pub async fn store_flags(
        &mut self,
        uid_set: &str,
        mode: FlagMode,
        flags: &[&str],
    ) -> Result<(), ImapError> {
        let query = format!("{}FLAGS.SILENT ({})", mode.prefix(), flags.join(" "));
        let timeout = self.command_timeout();
        let stream = cmd(
            "uid store",
            timeout,
            self.session.uid_store(uid_set, &query),
        )
        .await?;
        let _drained: Vec<Fetch> =
            cmd("uid store stream", timeout, stream.try_collect::<Vec<_>>()).await?;
        Ok(())
    }

    /// `APPEND <mailbox>` with optional flags and internal date.
    pub async fn append_message(
        &mut self,
        mailbox: &str,
        flags: Option<&str>,
        internal_date: Option<&str>,
        raw: &[u8],
    ) -> Result<(), ImapError> {
        let encoded = utf7::encode(mailbox);
        let timeout = self.command_timeout();
        cmd(
            "append message",
            timeout,
            self.session.append(encoded, flags, internal_date, raw),
        )
        .await?;
        Ok(())
    }

    /// `NOOP` — cheap liveness check / poll.
    pub async fn noop(&mut self) -> Result<(), ImapError> {
        let timeout = self.command_timeout();
        cmd("noop", timeout, self.session.noop()).await
    }

    /// Run one round of `IDLE` (RFC 2177), then leave IDLE and return the session.
    ///
    /// The caller is expected to re-issue `idle_round` in a loop. `timeout`
    /// should stay below 29 minutes per the RFC; refresh the connection with a
    /// short command between rounds when needed.
    pub async fn idle_round(self, idle_timeout: Duration) -> Result<(Self, IdleEvent), ImapError> {
        let host = self.host;
        let timeout = self.timeout;
        let mut handle = self.session.idle();
        cmd("idle init", timeout, handle.init()).await?;

        let (wait_fut, _stop) = handle.wait_with_timeout(idle_timeout);
        let event = match wait_fut.await {
            Ok(IdleResponse::NewData(_)) => IdleEvent::NewData,
            Ok(IdleResponse::Timeout) => IdleEvent::Timeout,
            Ok(_) => IdleEvent::Other,
            Err(err) => return Err(ImapError::Protocol(err.to_string())),
        };

        let session = handle
            .done()
            .await
            .map_err(|err| ImapError::Protocol(err.to_string()))?;
        Ok((
            Self {
                session,
                host,
                timeout,
            },
            event,
        ))
    }

    /// `LOGOUT` and close the connection politely.
    pub async fn logout(mut self) -> Result<(), ImapError> {
        let timeout = self.command_timeout();
        cmd("logout", timeout, self.session.logout()).await
    }

    fn command_timeout(&self) -> Duration {
        self.timeout
    }
}

#[cfg(test)]
mod tests {
    use super::{FlagMode, ImapConfig, ImapError, TlsMode};

    #[test]
    fn debug_output_redacts_password() {
        let config = ImapConfig::new("imap.qq.com", 993, "alice@qq.com", "super-secret-code");
        let rendered = format!("{config:?}");
        assert!(rendered.contains("imap.qq.com"));
        assert!(rendered.contains("<redacted>"));
        assert!(!rendered.contains("super-secret-code"));
    }

    #[test]
    fn flag_mode_prefixes() {
        assert_eq!(FlagMode::Add.prefix(), "+");
        assert_eq!(FlagMode::Remove.prefix(), "-");
        assert_eq!(FlagMode::Replace.prefix(), "");
    }

    #[test]
    fn tls_mode_constructors() {
        assert_eq!(
            ImapConfig::new("imap.qq.com", 993, "u", "p").tls,
            TlsMode::Implicit
        );
        assert_eq!(
            ImapConfig::starttls("mail.example.com", 143, "u", "p").tls,
            TlsMode::StartTls
        );
        assert_eq!(
            ImapConfig::plaintext("127.0.0.1", 1143, "u", "p").tls,
            TlsMode::None
        );
    }

    #[test]
    fn reconnectable_errors_are_classified() {
        assert!(ImapError::ConnectionClosed("bye".into()).is_reconnectable());
        assert!(ImapError::Timeout("noop").is_reconnectable());
        assert!(
            ImapError::Connect {
                target: "imap.qq.com:993".into(),
                reason: "refused".into(),
            }
            .is_reconnectable()
        );
        assert!(ImapError::Tls("bad cert".into()).is_reconnectable());
        assert!(!ImapError::AuthFailed("bad password".into()).is_reconnectable());
        assert!(!ImapError::Protocol("BAD".into()).is_reconnectable());
    }

    #[test]
    fn connect_to_closed_port_is_a_connect_error() {
        // Bind then drop to obtain a port that is guaranteed to be closed.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);

        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let result = runtime
            .block_on(ImapConfig::plaintext("127.0.0.1", port, "u", "p").into_connection_check());
        assert!(matches!(result, Err(ImapError::Connect { .. })));
    }

    impl ImapConfig {
        async fn into_connection_check(self) -> Result<(), ImapError> {
            super::ImapConnection::connect(&self).await.map(|_| ())
        }
    }
}
