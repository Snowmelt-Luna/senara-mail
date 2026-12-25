//! Data types exchanged with the `mail-store` crate.
//!
//! All types are plain serde-friendly structs so the desktop layer can pass
//! them straight through Tauri IPC without an extra mapping layer.
//!
//! Passwords / authorisation codes are deliberately absent: credentials live in
//! the OS keyring, never in the local database.

use serde::{Deserialize, Serialize};

/// Transport security of a mail endpoint, mirrored as `TEXT` in the database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TlsSetting {
    /// TLS from the first byte (normally port 993 / 465).
    Implicit,
    /// Plaintext greeting followed by `STARTTLS` (normally port 143 / 587).
    StartTls,
    /// No transport security. Test doubles only.
    None,
}

impl TlsSetting {
    pub fn as_str(self) -> &'static str {
        match self {
            TlsSetting::Implicit => "implicit",
            TlsSetting::StartTls => "starttls",
            TlsSetting::None => "none",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "starttls" => TlsSetting::StartTls,
            "none" => TlsSetting::None,
            _ => TlsSetting::Implicit,
        }
    }
}

/// A configured mail account. The credential is stored in the OS keyring and
/// keyed by the account id / email address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: i64,
    pub email: String,
    pub display_name: String,
    pub provider: String,
    pub imap_host: String,
    pub imap_port: u16,
    pub imap_tls: TlsSetting,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub smtp_tls: TlsSetting,
    pub username: String,
    /// `password` (password / authorisation code / app password) or `oauth2`.
    pub auth_kind: String,
    /// OAuth provider id (`google` / `microsoft`) when `auth_kind = oauth2`.
    pub oauth_provider: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Input for [`crate::Store::upsert_account`]. Accounts are matched by `email`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAccount {
    pub email: String,
    pub display_name: String,
    pub provider: String,
    pub imap_host: String,
    pub imap_port: u16,
    pub imap_tls: TlsSetting,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub smtp_tls: TlsSetting,
    pub username: String,
}

/// A mailbox folder plus the sync cursor stored for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub id: i64,
    pub account_id: i64,
    pub name: String,
    pub raw_name: String,
    pub delimiter: Option<String>,
    pub role: Option<String>,
    pub selectable: bool,
    pub uid_validity: Option<u32>,
    pub last_synced_uid: u32,
}

/// Input for [`crate::Store::upsert_folder`]. Folders are matched by
/// `(account_id, name)`; existing sync state is preserved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewFolder {
    pub account_id: i64,
    pub name: String,
    pub raw_name: String,
    pub delimiter: Option<String>,
    pub role: Option<String>,
    pub selectable: bool,
}

/// A message header + metadata row, without body or attachments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: i64,
    pub account_id: i64,
    pub folder_id: i64,
    pub uid: u32,
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Option<String>,
    pub thread_id: Option<i64>,
    pub subject: String,
    pub from_name: String,
    pub from_addr: String,
    pub to_addrs: Vec<String>,
    pub cc_addrs: Vec<String>,
    pub date_ts: i64,
    pub internal_date: i64,
    pub size: u32,
    pub snippet: String,
    pub has_attachments: bool,
    pub is_read: bool,
    pub is_starred: bool,
    pub is_answered: bool,
    pub is_draft: bool,
    pub is_deleted: bool,
    pub flags: Vec<String>,
    pub body_fetched: bool,
}

/// Input for [`crate::Store::insert_messages`]. `account_id` is taken from the
/// folder, not from the caller. The `(folder_id, uid)` pair is the identity:
/// re-inserting the same UID updates the row in place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewMessage {
    pub folder_id: i64,
    pub uid: u32,
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Option<String>,
    pub subject: String,
    pub from_name: String,
    pub from_addr: String,
    pub to_addrs: Vec<String>,
    pub cc_addrs: Vec<String>,
    pub date_ts: i64,
    pub internal_date: i64,
    pub size: u32,
    pub snippet: String,
    pub has_attachments: bool,
    pub is_read: bool,
    pub is_starred: bool,
    pub is_answered: bool,
    pub is_draft: bool,
    pub flags: Vec<String>,
}

/// Optional field changes applied to an existing message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FlagPatch {
    pub is_read: Option<bool>,
    pub is_starred: Option<bool>,
    pub is_answered: Option<bool>,
    pub is_deleted: Option<bool>,
    pub flags: Option<Vec<String>>,
}

/// A cached message body. `html_raw` is the untrusted original; `html_clean`
/// is the sanitized version produced by `mail-core::html`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageBody {
    pub message_id: i64,
    pub text_plain: Option<String>,
    pub html_raw: Option<String>,
    pub html_clean: Option<String>,
    pub fetched_at: Option<i64>,
}

/// A row of the `attachments` table. The bytes live in the content-addressed
/// blob directory keyed by `sha256` (see [`crate::blobs`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub id: i64,
    pub message_id: i64,
    pub filename: String,
    pub content_type: String,
    pub size: u64,
    pub sha256: String,
    pub content_id: Option<String>,
    pub is_inline: bool,
}

/// Input for [`crate::Store::add_attachment`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAttachment {
    pub message_id: i64,
    pub filename: String,
    pub content_type: String,
    pub size: u64,
    pub sha256: String,
    pub content_id: Option<String>,
    pub is_inline: bool,
}

/// Restricts a search to all accounts, one account, or one folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchScope {
    All,
    Account(i64),
    Folder(i64),
}

/// Unread message count for one folder (used by the sidebar and tray badge).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderUnread {
    pub folder_id: i64,
    pub account_id: i64,
    pub unread: u32,
}

/// One queued outgoing message awaiting its due time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingSend {
    pub id: i64,
    pub account_id: i64,
    pub payload_json: String,
    pub due_at: i64,
    pub created_at: i64,
    pub attempts: i32,
    pub last_error: Option<String>,
}

/// Composer extras stored in `settings` as JSON arrays.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Signature {
    pub id: String,
    pub name: String,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageTemplate {
    pub id: String,
    pub name: String,
    pub subject: String,
    pub body: String,
}

/// A saved search shown as a smart folder in the sidebar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedSearch {
    pub id: i64,
    pub name: String,
    pub query: String,
    pub created_at: i64,
}
