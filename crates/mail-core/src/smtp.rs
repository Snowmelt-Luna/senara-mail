//! SMTP sending for Senara Mail (via `lettre`).
//!
//! Composing and sending is deliberately split: [`build_message`] turns an
//! [`OutgoingMessage`] into a ready-to-send `lettre::Message` (pure, easy to
//! test), while [`send`] only deals with the transport (implicit TLS / STARTTLS
//! / plaintext for local test doubles).

use std::fmt;
use std::time::Duration;

use lettre::address::Envelope;
use lettre::message::{Attachment, Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::{Credentials, Mechanism};
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

use crate::imap::TlsMode;

/// Errors surfaced by the SMTP layer.
#[derive(Debug, thiserror::Error)]
pub enum SmtpError {
    #[error("SMTP configuration error: {0}")]
    Config(String),
    #[error("could not build message: {0}")]
    Build(String),
    #[error("SMTP transport error: {0}")]
    Transport(String),
}

/// Everything needed to submit outgoing mail for one account.
///
/// `Debug` redacts the password.
#[derive(Clone)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub tls: TlsMode,
    pub username: String,
    password: String,
    /// When true the secret is an OAuth 2.0 access token and `AUTH XOAUTH2`
    /// is used instead of PLAIN / LOGIN.
    pub oauth: bool,
    pub timeout: Duration,
}

impl SmtpConfig {
    /// Implicit-TLS configuration (normally port 465).
    pub fn new(
        host: impl Into<String>,
        port: u16,
        username: impl Into<String>,
        password: impl Into<String>,
    ) -> Self {
        Self {
            host: host.into(),
            port,
            tls: TlsMode::Implicit,
            username: username.into(),
            password: password.into(),
            oauth: false,
            timeout: Duration::from_secs(30),
        }
    }

    /// Authenticate with `AUTH XOAUTH2`; the configured secret is read as an
    /// OAuth 2.0 access token (see [`crate::oauth`]).
    pub fn with_oauth(mut self) -> Self {
        self.oauth = true;
        self
    }

    /// STARTTLS configuration (normally port 587).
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

    /// Plaintext configuration for local test doubles only.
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

impl fmt::Debug for SmtpConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SmtpConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("tls", &self.tls)
            .field("username", &self.username)
            .field("oauth", &self.oauth)
            .field("password", &"<redacted>")
            .finish()
    }
}

/// One file to attach to an outgoing message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutgoingAttachment {
    pub filename: String,
    pub content_type: String,
    pub data: Vec<u8>,
}

/// A message the user wants to send (or save as a draft).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OutgoingMessage {
    pub from_name: String,
    pub from_addr: String,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub subject: String,
    pub text_body: String,
    pub html_body: Option<String>,
    /// `In-Reply-To` identifier (without angle brackets).
    pub in_reply_to: Option<String>,
    /// Space-separated `References` identifiers.
    pub references: Option<String>,
    pub attachments: Vec<OutgoingAttachment>,
}

fn parse_mailbox(name: &str, address: &str) -> Result<Mailbox, SmtpError> {
    let trimmed = address.trim();
    if trimmed.is_empty() {
        return Err(SmtpError::Build("empty recipient address".to_string()));
    }
    let email = trimmed
        .parse()
        .map_err(|err| SmtpError::Build(format!("invalid address {trimmed}: {err}")))?;
    let name = name.trim();
    if name.is_empty() {
        Ok(Mailbox::new(None, email))
    } else {
        Ok(Mailbox::new(Some(name.to_string()), email))
    }
}

fn angle_id(id: &str) -> String {
    let trimmed = id.trim();
    if trimmed.starts_with('<') && trimmed.ends_with('>') {
        trimmed.to_string()
    } else {
        format!("<{trimmed}>")
    }
}

fn attachment_part(attachment: &OutgoingAttachment) -> Result<SinglePart, SmtpError> {
    let content_type = attachment.content_type.parse().unwrap_or_else(|_| {
        "application/octet-stream"
            .parse()
            .expect("valid content type")
    });
    let filename = if attachment.filename.trim().is_empty() {
        "attachment".to_string()
    } else {
        attachment.filename.clone()
    };
    Ok(Attachment::new(filename).body(attachment.data.clone(), content_type))
}

/// Build a MIME message from an [`OutgoingMessage`] without touching the network.
///
/// Body layout: plain text only → `text/plain`; plain + HTML → `multipart/alternative`;
/// attachments (if any) wrap everything in `multipart/mixed`.
pub fn build_message(message: &OutgoingMessage) -> Result<Message, SmtpError> {
    build_with(message, true)
}

/// Build a draft message: recipients are optional (Mail apps allow saving an
/// unfinished draft without any `To` address).
pub fn build_draft(message: &OutgoingMessage) -> Result<Message, SmtpError> {
    build_with(message, false)
}

fn build_with(message: &OutgoingMessage, require_recipients: bool) -> Result<Message, SmtpError> {
    let from = parse_mailbox(&message.from_name, &message.from_addr)?;
    let from_address = from.email.clone();
    let mut builder = Message::builder()
        .from(from)
        .subject(message.subject.clone());

    let has_recipients =
        !(message.to.is_empty() && message.cc.is_empty() && message.bcc.is_empty());
    if require_recipients && !has_recipients {
        return Err(SmtpError::Build(
            "a message needs at least one recipient".to_string(),
        ));
    }
    if !has_recipients {
        // lettre validates the envelope while building; a draft without
        // recipients gets a throwaway envelope (never serialized) so the
        // MIME bytes can still be produced for the Drafts folder.
        let envelope = Envelope::new(Some(from_address.clone()), vec![from_address])
            .map_err(|err| SmtpError::Build(err.to_string()))?;
        builder = builder.envelope(envelope);
    }
    for address in &message.to {
        builder = builder.to(parse_mailbox("", address)?);
    }
    for address in &message.cc {
        builder = builder.cc(parse_mailbox("", address)?);
    }
    for address in &message.bcc {
        builder = builder.bcc(parse_mailbox("", address)?);
    }
    if let Some(id) = &message.in_reply_to {
        builder = builder.in_reply_to(angle_id(id));
    }
    if let Some(references) = &message.references {
        let wrapped = references
            .split_whitespace()
            .map(angle_id)
            .collect::<Vec<_>>()
            .join(" ");
        if !wrapped.is_empty() {
            builder = builder.references(wrapped);
        }
    }

    let has_html = message
        .html_body
        .as_deref()
        .is_some_and(|html| !html.trim().is_empty());

    if message.attachments.is_empty() && !has_html {
        return builder
            .body(message.text_body.clone())
            .map_err(|err| SmtpError::Build(err.to_string()));
    }

    // Body: multipart/alternative only when an HTML alternative exists.
    let alternative: MultiPart = if has_html {
        MultiPart::alternative_plain_html(
            message.text_body.clone(),
            message.html_body.clone().unwrap_or_default(),
        )
    } else {
        MultiPart::mixed().singlepart(SinglePart::plain(message.text_body.clone()))
    };

    let body = if message.attachments.is_empty() {
        alternative
    } else {
        let mut mixed = MultiPart::mixed().multipart(alternative);
        for attachment in &message.attachments {
            mixed = mixed.singlepart(attachment_part(attachment)?);
        }
        mixed
    };
    builder
        .multipart(body)
        .map_err(|err| SmtpError::Build(err.to_string()))
}

/// Submit `message` over `config` using SMTP.
pub async fn send(config: &SmtpConfig, message: &OutgoingMessage) -> Result<(), SmtpError> {
    let email = build_message(message)?;

    let builder = match config.tls {
        TlsMode::Implicit => AsyncSmtpTransport::<Tokio1Executor>::relay(&config.host)
            .map_err(|err| SmtpError::Config(err.to_string()))?,
        TlsMode::StartTls => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&config.host)
            .map_err(|err| SmtpError::Config(err.to_string()))?,
        TlsMode::None => {
            AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(config.host.clone())
        }
    };
    let builder = builder.port(config.port).timeout(Some(config.timeout));
    let builder = if config.username.trim().is_empty() {
        builder
    } else {
        let builder = builder.credentials(Credentials::new(
            config.username.clone(),
            config.password.clone(),
        ));
        if config.oauth {
            builder.authentication(vec![Mechanism::Xoauth2])
        } else {
            builder
        }
    };
    let transport = builder.build();
    transport
        .send(email)
        .await
        .map(|_| ())
        .map_err(|err| SmtpError::Transport(err.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn simple_message() -> OutgoingMessage {
        OutgoingMessage {
            from_name: "Alice Chen".into(),
            from_addr: "alice@example.com".into(),
            to: vec!["bob@example.com".into()],
            subject: "Quarterly report".into(),
            text_body: "Hello Bob,\n\nPlease find the report attached.".into(),
            ..OutgoingMessage::default()
        }
    }

    #[test]
    fn debug_output_redacts_password() {
        let config = SmtpConfig::new("smtp.qq.com", 465, "alice@qq.com", "super-secret");
        let rendered = format!("{config:?}");
        assert!(rendered.contains("smtp.qq.com"));
        assert!(rendered.contains("<redacted>"));
        assert!(!rendered.contains("super-secret"));
    }

    #[test]
    fn builds_plain_text_message_with_headers() {
        let email = build_message(&simple_message()).unwrap();
        let raw = String::from_utf8_lossy(&email.formatted()).to_string();
        assert!(raw.contains("From: "));
        assert!(raw.contains("Alice Chen"));
        assert!(raw.contains("alice@example.com"));
        assert!(raw.contains("To: "));
        assert!(raw.contains("bob@example.com"));
        assert!(raw.contains("Subject: Quarterly report"));
        // lettre omits Content-Type for plain-text-only bodies (RFC default).
        assert!(raw.contains("MIME-Version: 1.0"));
        assert!(raw.contains("Content-Transfer-Encoding: 7bit"));
        assert!(raw.contains("Please find the report attached."));
        assert!(raw.contains("Date: "));
    }

    #[test]
    fn html_alternative_produces_multipart_alternative() {
        let mut message = simple_message();
        message.html_body = Some("<p>Hello <b>Bob</b></p>".into());
        let email = build_message(&message).unwrap();
        let raw = String::from_utf8_lossy(&email.formatted()).to_string();
        assert!(raw.contains("multipart/alternative"));
        assert!(raw.contains("text/html"));
        assert!(raw.contains("text/plain"));
    }

    #[test]
    fn attachments_produce_multipart_mixed_with_filename() {
        let mut message = simple_message();
        message.html_body = Some("<p>See attached</p>".into());
        message.attachments.push(OutgoingAttachment {
            filename: "report.pdf".into(),
            content_type: "application/pdf".into(),
            data: b"%PDF-1.4".to_vec(),
        });
        let email = build_message(&message).unwrap();
        let raw = String::from_utf8_lossy(&email.formatted()).to_string();
        assert!(raw.contains("multipart/mixed"));
        assert!(raw.contains("multipart/alternative"));
        assert!(raw.contains("filename=\"report.pdf\""));
        assert!(raw.contains("application/pdf"));
    }

    #[test]
    fn rejects_missing_recipients_and_bad_addresses() {
        let mut message = simple_message();
        message.to.clear();
        assert!(matches!(
            build_message(&message),
            Err(SmtpError::Build(message)) if message.contains("recipient")
        ));

        message.to = vec!["not-an-address".into()];
        assert!(matches!(build_message(&message), Err(SmtpError::Build(_))));

        let mut no_from = simple_message();
        no_from.from_addr = "  ".into();
        assert!(matches!(build_message(&no_from), Err(SmtpError::Build(_))));
    }

    #[test]
    fn thread_headers_are_kept() {
        let mut message = simple_message();
        message.in_reply_to = Some("parent@example.com".into());
        message.references = Some("root@example.com parent@example.com".into());
        let email = build_message(&message).unwrap();
        let raw = String::from_utf8_lossy(&email.formatted()).to_string();
        assert!(raw.contains("In-Reply-To: <parent@example.com>"));
        assert!(
            raw.contains("References: <root@example.com> <parent@example.com>")
                || raw.contains("References: <root@example.com>"),
            "{raw}"
        );
    }

    #[test]
    fn drafts_may_have_no_recipients() {
        let message = OutgoingMessage {
            from_name: String::new(),
            from_addr: "alice@example.com".into(),
            subject: "Draft".into(),
            text_body: "unfinished".into(),
            ..OutgoingMessage::default()
        };
        assert!(build_message(&message).is_err());
        let draft = build_draft(&message).unwrap();
        let raw = String::from_utf8_lossy(&draft.formatted()).to_string();
        assert!(raw.contains("Subject: Draft"));
        assert!(raw.contains("unfinished"));
    }
}
