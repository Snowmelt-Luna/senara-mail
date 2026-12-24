//! `mail-store` — SQLite (+ FTS5) local store for Senara Mail.
//!
//! Layout:
//! - [`models`] : plain data types shared with the desktop layer
//! - [`schema`] : schema v1 DDL, pragmas and the `user_version` migration runner
//! - [`store`]  : [`Store`] — accounts, folders, messages, bodies, search, settings, attachments
//! - [`blobs`]  : content-addressed attachment blob files
//! - [`search`] : FTS5 query building and LIKE escaping
//!
//! Credentials are never stored here; they live in the OS keyring.

pub mod blobs;
pub mod flags;
pub mod models;
pub mod rules;
pub mod schema;
pub mod search;
mod sink;
mod store;

pub use blobs::{BlobRef, blob_path, prune_orphan_blobs, sha256_hex, store_blob};
pub use models::{
    Account, Attachment, FlagPatch, Folder, FolderUnread, Message, MessageBody, MessageTemplate,
    NewAccount, NewAttachment, NewFolder, NewMessage, PendingSend, SavedSearch, SearchScope,
    Signature, TlsSetting,
};
pub use rules::{NewRule, Rule, RuleAction, RuleCondition};
pub use schema::SCHEMA_VERSION;
pub use store::Store;

use rusqlite::Connection;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{entity} {id} not found")]
    NotFound { entity: &'static str, id: i64 },
    #[error("invalid blob key: {0}")]
    InvalidBlobKey(String),
    #[error("unknown feature flag: {0}")]
    UnknownFeature(String),
}

/// Open (or create) the local store at `path`, enabling WAL, pragmas and
/// migrations. Kept for callers that only need a raw connection.
pub fn open(path: &std::path::Path) -> Result<Connection, StoreError> {
    Ok(Store::open(path)?.into_connection())
}

/// Returns `true` when the linked SQLite build has FTS5 compiled in.
pub fn has_fts5(conn: &Connection) -> Result<bool, StoreError> {
    let enabled: i64 = conn.query_row(
        "SELECT COUNT(*) FROM pragma_compile_options WHERE compile_options = 'ENABLE_FTS5'",
        [],
        |row| row.get(0),
    )?;
    Ok(enabled > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_sqlite_has_fts5() {
        let conn = Connection::open_in_memory().expect("open in-memory db");
        assert!(has_fts5(&conn).expect("query compile options"));
    }

    #[test]
    fn fts5_virtual_table_can_be_created_and_queried() {
        let conn = Connection::open_in_memory().expect("open in-memory db");
        conn.execute_batch(
            "CREATE VIRTUAL TABLE mail_fts USING fts5(subject, body);
             INSERT INTO mail_fts(subject, body) VALUES ('Quarterly report', 'senara roadmap');",
        )
        .expect("create fts table");
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM mail_fts WHERE mail_fts MATCH 'senara'",
                [],
                |row| row.get(0),
            )
            .expect("fts query");
        assert_eq!(count, 1);
    }
}
