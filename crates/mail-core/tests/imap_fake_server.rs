//! Integration tests for the IMAP kernel against an in-process fake IMAP server.
//!
//! The fake server speaks just enough IMAP4rev1 (LOGIN / LIST / SELECT /
//! UID SEARCH / UID FETCH / UID STORE / APPEND / IDLE / NOOP / LOGOUT) over
//! plaintext TCP so the kernel can be exercised without credentials or network.

use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use mail_core::imap::{
    EndpointTls, FlagMode, IdleEvent, ImapConfig, ImapConnection, ImapError, ProviderPreset,
    TlsMode,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio::io::{
    AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader, ReadBuf,
};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;

const GOOD_PASSWORD: &str = "good-auth-code";

const SAMPLE_HEADER: &[u8] = b"From: Alice <alice@example.com>\r\nTo: Bob <bob@example.com>\r\nSubject: Hello Senara\r\nDate: Wed, 23 Dec 2026 10:00:00 +0800\r\nMessage-ID: <m1@example.com>\r\n\r\n";

const SAMPLE_BODY: &[u8] = b"From: Alice <alice@example.com>\r\nTo: Bob <bob@example.com>\r\nSubject: Hello Senara\r\n\r\nBody text.\r\n";

#[derive(Debug, Clone, Copy)]
enum IdleBehaviour {
    PushNewMail,
    StaySilent,
}

#[derive(Default)]
struct ServerState {
    commands: Vec<String>,
    appended: Vec<Vec<u8>>,
}

struct FakeImap {
    port: u16,
    state: Arc<Mutex<ServerState>>,
}

impl FakeImap {
    async fn start(idle: IdleBehaviour) -> Self {
        Self::start_with(idle, None).await
    }

    async fn start_tls(idle: IdleBehaviour) -> (Self, CertificateDer<'static>) {
        let (acceptor, cert) = tls_acceptor();
        let server = Self::start_with(idle, Some(acceptor)).await;
        (server, cert)
    }

    async fn start_with(idle: IdleBehaviour, acceptor: Option<TlsAcceptor>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let state = Arc::new(Mutex::new(ServerState::default()));
        let shared = Arc::clone(&state);
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let state = Arc::clone(&shared);
                let acceptor = acceptor.clone();
                tokio::spawn(async move {
                    let _ = handle_connection(socket, state, idle, acceptor).await;
                });
            }
        });
        Self { port, state }
    }

    fn config(&self, password: &str) -> ImapConfig {
        ImapConfig::plaintext("127.0.0.1", self.port, "alice@example.com", password)
    }
}

fn tls_acceptor() -> (TlsAcceptor, CertificateDer<'static>) {
    let generated = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    let cert_der = generated.cert.der().clone();
    let key_der = PrivatePkcs8KeyDer::from(generated.signing_key.serialize_der());
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert_der.clone()], PrivateKeyDer::Pkcs8(key_der))
        .unwrap();
    (TlsAcceptor::from(Arc::new(config)), cert_der)
}

trait IoStream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> IoStream for T {}

struct BoxedIo(Box<dyn IoStream>);

impl AsyncRead for BoxedIo {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut *self.0).poll_read(cx, buf)
    }
}

impl AsyncWrite for BoxedIo {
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

async fn handle_connection(
    socket: TcpStream,
    state: Arc<Mutex<ServerState>>,
    idle: IdleBehaviour,
    acceptor: Option<TlsAcceptor>,
) -> std::io::Result<()> {
    let mut reader = BufReader::new(BoxedIo(Box::new(socket)));

    reader
        .get_mut()
        .write_all(b"* OK [CAPABILITY IMAP4rev1 IDLE STARTTLS] Senara fake IMAP ready\r\n")
        .await?;

    let sent_encoded = mail_core::imap::utf7::encode("已发送");

    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line).await?;
        if read == 0 {
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']).to_string();
        if trimmed.is_empty() {
            continue;
        }
        state.lock().unwrap().commands.push(trimmed.clone());

        let (tag, command) = trimmed.split_once(' ').unwrap_or((trimmed.as_str(), ""));
        let upper = command.to_ascii_uppercase();
        let mut out = String::new();

        if upper.starts_with("STARTTLS") {
            match &acceptor {
                Some(acceptor) => {
                    reader
                        .get_mut()
                        .write_all(format!("{tag} OK Begin TLS negotiation\r\n").as_bytes())
                        .await?;
                    reader.get_mut().flush().await?;
                    let raw = reader.into_inner();
                    let tls = acceptor.accept(raw).await?;
                    reader = BufReader::new(BoxedIo(Box::new(tls)));
                    continue;
                }
                None => {
                    reader
                        .get_mut()
                        .write_all(format!("{tag} BAD STARTTLS not supported\r\n").as_bytes())
                        .await?;
                    reader.get_mut().flush().await?;
                    continue;
                }
            }
        } else if upper.starts_with("CAPABILITY") {
            out.push_str("* CAPABILITY IMAP4rev1 IDLE\r\n");
            out.push_str(&format!("{tag} OK CAPABILITY completed\r\n"));
        } else if upper.starts_with("LOGIN ") {
            let password = command
                .split_whitespace()
                .last()
                .unwrap_or("")
                .trim_matches('"');
            if password == GOOD_PASSWORD {
                out.push_str(&format!("{tag} OK LOGIN completed\r\n"));
            } else {
                out.push_str(&format!(
                    "{tag} NO [AUTHENTICATIONFAILED] invalid credentials\r\n"
                ));
            }
        } else if upper.starts_with("LIST ") {
            out.push_str("* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n");
            out.push_str(&format!(
                "* LIST (\\HasNoChildren \\Sent) \"/\" \"{sent_encoded}\"\r\n"
            ));
            out.push_str("* LIST (\\Noselect \\HasChildren) \"/\" \"Archive\"\r\n");
            out.push_str(&format!("{tag} OK LIST completed\r\n"));
        } else if upper.starts_with("SELECT ") {
            let mailbox = command["SELECT ".len()..].trim().trim_matches('"');
            if mailbox == "INBOX" || mailbox == sent_encoded {
                out.push_str("* 2 EXISTS\r\n* 0 RECENT\r\n");
                out.push_str("* OK [UIDVALIDITY 3857529045] UIDs valid\r\n");
                out.push_str("* OK [UIDNEXT 4392] Predicted next UID\r\n");
                out.push_str("* FLAGS (\\Answered \\Flagged \\Deleted \\Seen \\Draft)\r\n");
                out.push_str(&format!("{tag} OK [READ-WRITE] SELECT completed\r\n"));
            } else {
                out.push_str(&format!(
                    "{tag} NO [NONEXISTENT] mailbox does not exist\r\n"
                ));
            }
        } else if upper.starts_with("UID SEARCH") {
            out.push_str("* SEARCH 101 102\r\n");
            out.push_str(&format!("{tag} OK SEARCH completed\r\n"));
        } else if upper.starts_with("UID STORE") {
            out.push_str("* 1 FETCH (UID 101 FLAGS (\\Seen))\r\n");
            out.push_str(&format!("{tag} OK STORE completed\r\n"));
        } else if upper.starts_with("UID FETCH") {
            append_uid_fetch_response(&upper, tag, &mut out);
        } else if upper.starts_with("APPEND ") {
            let literal_size = trimmed
                .rfind('{')
                .and_then(|start| {
                    let rest = &trimmed[start + 1..];
                    rest.find('}').map(|end| rest[..end].parse::<usize>())
                })
                .and_then(Result::ok);
            if let Some(size) = literal_size {
                reader
                    .get_mut()
                    .write_all(b"+ Ready for literal data\r\n")
                    .await?;
                let mut buf = vec![0u8; size];
                reader.read_exact(&mut buf).await?;
                let mut trailer = String::new();
                reader.read_line(&mut trailer).await?;
                state.lock().unwrap().appended.push(buf);
                reader
                    .get_mut()
                    .write_all(
                        format!("{tag} OK [APPENDUID 3857529045 4391] APPEND completed\r\n")
                            .as_bytes(),
                    )
                    .await?;
            } else {
                reader
                    .get_mut()
                    .write_all(format!("{tag} BAD malformed APPEND\r\n").as_bytes())
                    .await?;
            }
            continue;
        } else if upper.starts_with("NOOP") {
            out.push_str(&format!("{tag} OK NOOP completed\r\n"));
        } else if upper.starts_with("IDLE") {
            reader.get_mut().write_all(b"+ idling\r\n").await?;
            if matches!(idle, IdleBehaviour::PushNewMail) {
                reader.get_mut().write_all(b"* 3 EXISTS\r\n").await?;
            }
            let mut done_line = String::new();
            reader.read_line(&mut done_line).await?;
            reader
                .get_mut()
                .write_all(format!("{tag} OK IDLE terminated\r\n").as_bytes())
                .await?;
            continue;
        } else if upper.starts_with("LOGOUT") {
            out.push_str("* BYE Senara fake IMAP signing off\r\n");
            out.push_str(&format!("{tag} OK LOGOUT completed\r\n"));
            reader.get_mut().write_all(out.as_bytes()).await?;
            reader.get_mut().flush().await?;
            break;
        } else {
            out.push_str(&format!("{tag} BAD unknown command\r\n"));
        }

        reader.get_mut().write_all(out.as_bytes()).await?;
        reader.get_mut().flush().await?;
    }
    Ok(())
}

fn append_uid_fetch_response(upper: &str, tag: &str, out: &mut String) {
    if upper.contains("BODY.PEEK[]") {
        let body = std::str::from_utf8(SAMPLE_BODY).unwrap();
        out.push_str(&format!(
            "* 1 FETCH (UID 101 BODY[] {{{}}}\r\n",
            SAMPLE_BODY.len()
        ));
        out.push_str(body);
        out.push_str(")\r\n");
        out.push_str(&format!("{tag} OK FETCH completed\r\n"));
        return;
    }

    let header = std::str::from_utf8(SAMPLE_HEADER).unwrap();
    out.push_str(&format!(
        "* 1 FETCH (UID 101 FLAGS (\\Seen) RFC822.SIZE 512 INTERNALDATE \"23-Dec-2026 10:00:00 +0800\" BODY[HEADER] {{{}}}\r\n",
        SAMPLE_HEADER.len()
    ));
    out.push_str(header);
    out.push_str(")\r\n");
    out.push_str(&format!(
        "* 2 FETCH (UID 102 FLAGS (\\Flagged) RFC822.SIZE 256 INTERNALDATE \"24-Dec-2026 09:30:00 +0800\" BODY[HEADER] {{{}}}\r\n",
        SAMPLE_HEADER.len()
    ));
    out.push_str(header);
    out.push_str(")\r\n");
    out.push_str(&format!("{tag} OK FETCH completed\r\n"));
}

#[tokio::test]
async fn lists_decodes_and_classifies_mailboxes() {
    let server = FakeImap::start(IdleBehaviour::PushNewMail).await;
    let mut conn = ImapConnection::connect(&server.config(GOOD_PASSWORD))
        .await
        .unwrap();

    let mailboxes = conn.list_mailboxes().await.unwrap();
    assert_eq!(mailboxes.len(), 3);

    assert_eq!(mailboxes[0].name, "INBOX");
    assert!(mailboxes[0].selectable);

    assert_eq!(mailboxes[1].name, "已发送");
    assert!(mailboxes[1].raw_name.starts_with('&'));
    assert!(
        mailboxes[1]
            .attributes
            .iter()
            .any(|attr| attr.contains("Sent"))
    );

    assert_eq!(mailboxes[2].name, "Archive");
    assert!(!mailboxes[2].selectable);

    conn.logout().await.unwrap();
}

#[tokio::test]
async fn selects_mailbox_with_uid_state_and_reports_missing_mailboxes() {
    let server = FakeImap::start(IdleBehaviour::PushNewMail).await;
    let mut conn = ImapConnection::connect(&server.config(GOOD_PASSWORD))
        .await
        .unwrap();

    let status = conn.select("INBOX").await.unwrap();
    assert_eq!(status.exists, 2);
    assert_eq!(status.recent, 0);
    assert_eq!(status.uid_validity, Some(3_857_529_045));
    assert_eq!(status.uid_next, Some(4392));

    // Localised mailbox names must be encoded to modified UTF-7 on the wire.
    let status = conn.select("已发送").await.unwrap();
    assert_eq!(status.exists, 2);
    assert!(
        server
            .state
            .lock()
            .unwrap()
            .commands
            .iter()
            .any(|cmd| cmd.contains("SELECT") && cmd.contains('&')),
        "expected an encoded (modified UTF-7) SELECT command"
    );

    let missing = conn.select("DoesNotExist").await;
    assert!(matches!(missing, Err(ImapError::Protocol(_))));

    conn.logout().await.unwrap();
}

#[tokio::test]
async fn wrong_password_is_reported_as_auth_failure() {
    let server = FakeImap::start(IdleBehaviour::PushNewMail).await;
    let error = ImapConnection::connect(&server.config("wrong-password"))
        .await
        .unwrap_err();
    assert!(matches!(error, ImapError::AuthFailed(_)), "{error:?}");
}

#[tokio::test]
async fn searches_fetches_headers_and_raw_body() {
    let server = FakeImap::start(IdleBehaviour::PushNewMail).await;
    let mut conn = ImapConnection::connect(&server.config(GOOD_PASSWORD))
        .await
        .unwrap();
    conn.select("INBOX").await.unwrap();

    let uids = conn.uid_search("ALL").await.unwrap();
    assert_eq!(uids, vec![101, 102]);

    let headers = conn.fetch_headers("101:102").await.unwrap();
    assert_eq!(headers.len(), 2);
    assert_eq!(headers[0].uid, 101);
    assert_eq!(headers[0].flags, vec!["\\Seen"]);
    assert_eq!(headers[0].size, Some(512));
    assert_eq!(headers[0].header, SAMPLE_HEADER);
    assert_eq!(headers[1].uid, 102);
    assert_eq!(headers[1].flags, vec!["\\Flagged"]);

    let raw = conn.fetch_raw(101).await.unwrap();
    assert_eq!(raw.as_deref(), Some(SAMPLE_BODY));

    conn.store_flags("101", FlagMode::Add, &["\\Seen"])
        .await
        .unwrap();
    assert!(
        server
            .state
            .lock()
            .unwrap()
            .commands
            .iter()
            .any(|cmd| cmd.contains("UID STORE 101 +FLAGS.SILENT (\\Seen)")),
        "expected UID STORE +FLAGS.SILENT"
    );

    conn.logout().await.unwrap();
}

#[tokio::test]
async fn appends_message_to_drafts() {
    let server = FakeImap::start(IdleBehaviour::PushNewMail).await;
    let mut conn = ImapConnection::connect(&server.config(GOOD_PASSWORD))
        .await
        .unwrap();

    conn.append_message(
        "Drafts",
        Some("(\\Draft)"),
        Some("\"24-Dec-2026 10:00:00 +0800\""),
        SAMPLE_BODY,
    )
    .await
    .unwrap();

    assert_eq!(
        server.state.lock().unwrap().appended,
        vec![SAMPLE_BODY.to_vec()]
    );

    conn.logout().await.unwrap();
}

#[tokio::test]
async fn idle_reports_new_data_and_returns_a_usable_session() {
    let server = FakeImap::start(IdleBehaviour::PushNewMail).await;
    let mut conn = ImapConnection::connect(&server.config(GOOD_PASSWORD))
        .await
        .unwrap();
    conn.select("INBOX").await.unwrap();

    let (mut conn, event) = conn.idle_round(Duration::from_millis(800)).await.unwrap();
    assert_eq!(event, IdleEvent::NewData);

    // The same session must still work after leaving IDLE.
    conn.noop().await.unwrap();
    let status = conn.select("INBOX").await.unwrap();
    assert_eq!(status.exists, 2);

    conn.logout().await.unwrap();
}

#[tokio::test]
async fn idle_reports_timeout_when_server_stays_silent() {
    let server = FakeImap::start(IdleBehaviour::StaySilent).await;
    let mut conn = ImapConnection::connect(&server.config(GOOD_PASSWORD))
        .await
        .unwrap();
    conn.select("INBOX").await.unwrap();

    let (conn, event) = conn.idle_round(Duration::from_millis(200)).await.unwrap();
    assert_eq!(event, IdleEvent::Timeout);

    conn.logout().await.unwrap();
}

#[test]
fn builds_imap_config_from_provider_preset() {
    for preset in ProviderPreset::ALL {
        let info = preset.info();
        if preset == ProviderPreset::Generic {
            continue;
        }
        let config = ImapConfig::new(info.imap.host, info.imap.port, "user@example.com", "code");
        // Every preset IMAP endpoint is implicit TLS on 993; SMTP endpoints
        // carry their own TLS mode (iCloud uses STARTTLS on 587).
        assert_eq!(config.port, 993, "{preset:?}");
        assert_eq!(config.tls, TlsMode::Implicit, "{preset:?}");
        let smtp_tls = match info.smtp.tls {
            EndpointTls::Implicit => TlsMode::Implicit,
            EndpointTls::StartTls => TlsMode::StartTls,
        };
        assert!(matches!(smtp_tls, TlsMode::Implicit | TlsMode::StartTls));
        assert!(
            info.smtp.port == 465 || info.smtp.port == 587,
            "{preset:?} smtp port"
        );
    }
}

#[tokio::test]
async fn starttls_upgrades_the_connection_before_login() {
    let (server, cert) = FakeImap::start_tls(IdleBehaviour::PushNewMail).await;
    let mut config =
        ImapConfig::starttls("localhost", server.port, "alice@example.com", GOOD_PASSWORD);
    config.extra_roots.push(cert);

    let mut conn = ImapConnection::connect(&config).await.unwrap();
    let status = conn.select("INBOX").await.unwrap();
    assert_eq!(status.exists, 2);

    let commands = server.state.lock().unwrap().commands.clone();
    let starttls_at = commands
        .iter()
        .position(|cmd| cmd.contains("STARTTLS"))
        .expect("STARTTLS command must be sent");
    let login_at = commands
        .iter()
        .position(|cmd| cmd.contains("LOGIN "))
        .expect("LOGIN command must be sent");
    assert!(
        starttls_at < login_at,
        "STARTTLS must precede LOGIN: {commands:?}"
    );

    conn.logout().await.unwrap();
}

#[tokio::test]
async fn starttls_is_rejected_when_the_server_does_not_offer_it() {
    let server = FakeImap::start(IdleBehaviour::StaySilent).await;
    let config = ImapConfig::starttls("localhost", server.port, "alice@example.com", GOOD_PASSWORD);
    let error = ImapConnection::connect(&config).await.unwrap_err();
    assert!(matches!(error, ImapError::Protocol(_)), "{error:?}");
}
