//! IMAP kernel for Senara Mail (M1 · B1).
//!
//! - [`client`] — TLS/TCP transport, login, `LIST` / `SELECT` / `UID SEARCH` /
//!   `UID FETCH` / `UID STORE` / `APPEND`, and `IDLE` rounds
//! - [`utf7`]   — IMAP modified UTF-7 mailbox-name codec (RFC 3501 §5.1.3)
//! - [`preset`] — provider presets (QQ / 163 / 126 / Gmail / iCloud / generic)
//!   with authorisation-code / app-password guidance and endpoint TLS mode
//!
//! V1 authenticates with passwords / authorisation codes / app passwords only
//! (the classic route, no OAuth client id shipped). Outlook.com and Microsoft
//! 365 personal accounts no longer accept basic auth on IMAP/SMTP, so OAuth2
//! is out of scope for V1.

pub mod client;
pub mod preset;
pub mod utf7;

pub use client::{
    FetchedHeader, FlagMode, IdleEvent, ImapConfig, ImapConnection, ImapError, MailboxInfo,
    MailboxStatus, TlsMode,
};
pub use preset::{EndpointTls, ProviderInfo, ProviderPreset, ServerEndpoint};
