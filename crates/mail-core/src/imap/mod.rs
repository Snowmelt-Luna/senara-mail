//! IMAP kernel for Senara Mail (M1 · B1).
//!
//! - [`client`] — TLS/TCP transport, login, `LIST` / `SELECT` / `UID SEARCH` /
//!   `UID FETCH` / `UID STORE` / `APPEND`, and `IDLE` rounds
//! - [`utf7`]   — IMAP modified UTF-7 mailbox-name codec (RFC 3501 §5.1.3)
//! - [`preset`] — provider presets (QQ / 163 / 126 / Gmail / iCloud / generic)
//!   with authorisation-code / app-password guidance and endpoint TLS mode
//!
//! Accounts authenticate either with a password / authorisation code
//! (`LOGIN`) or, for Gmail and Outlook / Microsoft 365, with an OAuth 2.0
//! access token (`AUTHENTICATE XOAUTH2`, see [`crate::oauth`]).

pub mod client;
pub mod preset;
pub mod utf7;

pub use client::{
    FetchedHeader, FlagMode, IdleEvent, ImapAuthMode, ImapConfig, ImapConnection, ImapError,
    MailboxInfo, MailboxStatus, TlsMode,
};
pub use preset::{EndpointTls, ProviderInfo, ProviderPreset, ServerEndpoint};
