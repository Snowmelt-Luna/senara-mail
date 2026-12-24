//! Integration tests for outgoing mail (`mail_core::smtp`) against an
//! in-process fake SMTP server (plaintext, with AUTH PLAIN / AUTH LOGIN).

use std::sync::{Arc, Mutex};

use mail_core::smtp::{OutgoingAttachment, OutgoingMessage, SmtpConfig, SmtpError, send};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

#[derive(Default)]
struct SmtpState {
    authenticated: bool,
    from: Option<String>,
    recipients: Vec<String>,
    data: Vec<u8>,
    received: bool,
}

struct FakeSmtp {
    port: u16,
    state: Arc<Mutex<SmtpState>>,
}

impl FakeSmtp {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let state = Arc::new(Mutex::new(SmtpState::default()));
        let shared = Arc::clone(&state);
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let state = Arc::clone(&shared);
                tokio::spawn(async move {
                    let _ = handle_connection(socket, state).await;
                });
            }
        });
        Self { port, state }
    }

    fn config(&self) -> SmtpConfig {
        SmtpConfig::plaintext("127.0.0.1", self.port, "alice@example.com", "secret")
    }
}

async fn handle_connection(socket: TcpStream, state: Arc<Mutex<SmtpState>>) -> std::io::Result<()> {
    let (read_half, mut writer) = socket.into_split();
    let mut reader = BufReader::new(read_half);
    writer.write_all(b"220 fake.smtp ESMTP Senara\r\n").await?;

    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line).await?;
        if read == 0 {
            break;
        }
        let command = line.trim_end_matches(['\r', '\n']).to_string();
        let upper = command.to_ascii_uppercase();

        if upper.starts_with("EHLO") || upper.starts_with("HELO") {
            writer
                .write_all(b"250-fake.smtp\r\n250-AUTH PLAIN LOGIN\r\n250 SIZE 10485760\r\n")
                .await?;
        } else if upper.starts_with("AUTH PLAIN") {
            if command.split_whitespace().count() < 3 {
                let mut initial = String::new();
                reader.read_line(&mut initial).await?;
            }
            state.lock().unwrap().authenticated = true;
            writer
                .write_all(b"235 2.7.0 Authentication successful\r\n")
                .await?;
        } else if upper.starts_with("AUTH LOGIN") {
            writer.write_all(b"334 VXNlcm5hbWU6\r\n").await?;
            let mut user = String::new();
            reader.read_line(&mut user).await?;
            writer.write_all(b"334 UGFzc3dvcmQ6\r\n").await?;
            let mut pass = String::new();
            reader.read_line(&mut pass).await?;
            state.lock().unwrap().authenticated = true;
            writer
                .write_all(b"235 2.7.0 Authentication successful\r\n")
                .await?;
        } else if upper.starts_with("MAIL FROM:") {
            let from = command[10..]
                .trim()
                .trim_start_matches('<')
                .trim_end_matches('>')
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_string();
            state.lock().unwrap().from = Some(from);
            writer.write_all(b"250 OK\r\n").await?;
        } else if upper.starts_with("RCPT TO:") {
            let rcpt = command[8..]
                .trim()
                .trim_start_matches('<')
                .trim_end_matches('>')
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_string();
            state.lock().unwrap().recipients.push(rcpt);
            writer.write_all(b"250 OK\r\n").await?;
        } else if upper == "DATA" {
            writer
                .write_all(b"354 End data with <CR><LF>.<CR><LF>\r\n")
                .await?;
            let mut data = Vec::new();
            loop {
                let mut chunk = Vec::new();
                let bytes = reader.read_until(b'\n', &mut chunk).await?;
                if bytes == 0 {
                    break;
                }
                if chunk == b".\r\n" || chunk == b".\n" {
                    break;
                }
                // Undo SMTP dot-stuffing.
                if chunk.starts_with(b"..") {
                    data.extend_from_slice(&chunk[1..]);
                } else {
                    data.extend_from_slice(&chunk);
                }
            }
            {
                let mut guard = state.lock().unwrap();
                guard.data = data;
                guard.received = true;
            }
            writer.write_all(b"250 2.0.0 OK queued\r\n").await?;
        } else if upper == "QUIT" {
            writer.write_all(b"221 Bye\r\n").await?;
            writer.flush().await?;
            break;
        } else {
            writer.write_all(b"250 OK\r\n").await?;
        }
        writer.flush().await?;
    }
    Ok(())
}

fn base_message() -> OutgoingMessage {
    OutgoingMessage {
        from_name: "Alice Chen".into(),
        from_addr: "alice@example.com".into(),
        to: vec!["bob@example.com".into(), "carol@example.com".into()],
        bcc: vec!["dave@example.com".into()],
        subject: "Quarterly report".into(),
        text_body: "Hello Bob,\n\nPlease find the report attached.".into(),
        ..OutgoingMessage::default()
    }
}

#[tokio::test]
async fn sends_plain_message_and_captures_envelope_and_data() {
    let server = FakeSmtp::start().await;
    let message = base_message();

    send(&server.config(), &message).await.unwrap();

    let state = server.state.lock().unwrap();
    assert!(
        state.authenticated,
        "credentials must be used when provided"
    );
    assert_eq!(state.from.as_deref(), Some("alice@example.com"));
    assert_eq!(
        state.recipients,
        vec!["bob@example.com", "carol@example.com", "dave@example.com"]
    );
    assert!(state.received);

    let data = String::from_utf8_lossy(&state.data);
    assert!(data.contains("From: "));
    assert!(data.contains("Alice Chen"));
    assert!(data.contains("alice@example.com"));
    assert!(data.contains("To: "));
    assert!(data.contains("bob@example.com"));
    assert!(data.contains("carol@example.com"));
    assert!(
        !data.contains("dave@example.com"),
        "Bcc must not appear in headers"
    );
    assert!(data.contains("Subject: Quarterly report"));
    assert!(data.contains("Hello Bob,"));
    assert!(data.contains("Please find the report attached."));
}

#[tokio::test]
async fn sends_html_alternative_with_attachment() {
    let server = FakeSmtp::start().await;
    let mut message = base_message();
    message.html_body = Some("<p>Hello <b>Bob</b></p>".into());
    message.attachments.push(OutgoingAttachment {
        filename: "report.pdf".into(),
        content_type: "application/pdf".into(),
        data: b"%PDF-1.4 fake".to_vec(),
    });

    send(&server.config(), &message).await.unwrap();

    let state = server.state.lock().unwrap();
    let data = String::from_utf8_lossy(&state.data);
    assert!(data.contains("multipart/mixed"));
    assert!(data.contains("multipart/alternative"));
    assert!(data.contains("text/html"));
    assert!(data.contains("filename=\"report.pdf\""));
    assert!(data.contains("application/pdf"));
}

#[tokio::test]
async fn empty_username_skips_authentication() {
    let server = FakeSmtp::start().await;
    let config = SmtpConfig::plaintext("127.0.0.1", server.port, "", "");
    send(&config, &base_message()).await.unwrap();
    let state = server.state.lock().unwrap();
    assert!(!state.authenticated);
    assert!(state.received);
}

#[tokio::test]
async fn connection_refused_is_a_transport_error() {
    // Reserve a port and drop the listener so the connection is refused.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);

    let config = SmtpConfig::plaintext("127.0.0.1", port, "alice@example.com", "secret");
    let mut config = config;
    config.timeout = std::time::Duration::from_secs(3);
    let error = send(&config, &base_message()).await.unwrap_err();
    assert!(matches!(error, SmtpError::Transport(_)), "{error:?}");
}
