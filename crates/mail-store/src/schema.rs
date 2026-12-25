//! Schema v1 and the migration runner.
//!
//! Migrations are driven by `PRAGMA user_version`: each version is applied in
//! a single transaction and the pragma is bumped in the same transaction, so a
//! crash leaves the database either fully migrated or untouched.

use rusqlite::Connection;

use crate::StoreError;

/// Latest schema version this build knows how to create / migrate to.
pub const SCHEMA_VERSION: i32 = 6;

/// All connection-level pragmas. `WAL` is requested for every connection (an
/// in-memory database simply stays in `memory` journal mode).
pub(crate) fn configure(conn: &Connection) -> Result<(), StoreError> {
    let _mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA recursive_triggers = ON;
         PRAGMA synchronous = NORMAL;
         PRAGMA busy_timeout = 5000;",
    )?;
    Ok(())
}

/// Bring `conn` up to [`SCHEMA_VERSION`]. Idempotent: already-migrated
/// databases are left untouched.
pub(crate) fn migrate(conn: &Connection) -> Result<(), StoreError> {
    let current: i32 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if current < 1 {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(SCHEMA_V1)?;
        tx.pragma_update(None, "user_version", 1)?;
        tx.commit()?;
    }
    if current < 2 {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(SCHEMA_V2)?;
        tx.pragma_update(None, "user_version", 2)?;
        tx.commit()?;
    }
    if current < 3 {
        let tx = conn.unchecked_transaction()?;
        // Guard against a partially migrated database where the column exists
        // but `user_version` was not bumped.
        let mut info = tx.prepare("PRAGMA table_info(message_bodies)")?;
        let rows = info.query_map([], |row| row.get::<_, String>(1))?;
        let has_raw_source = rows
            .collect::<Result<Vec<_>, _>>()?
            .iter()
            .any(|name| name == "raw_source");
        drop(info);
        if !has_raw_source {
            tx.execute_batch(SCHEMA_V3)?;
        }
        tx.pragma_update(None, "user_version", 3)?;
        tx.commit()?;
    }
    if current < 4 {
        let tx = conn.unchecked_transaction()?;
        let mut info = tx.prepare("PRAGMA table_info(pending_sends)")?;
        let rows = info.query_map([], |row| row.get::<_, String>(1))?;
        let has_attempts = rows
            .collect::<Result<Vec<_>, _>>()?
            .iter()
            .any(|name| name == "attempts");
        drop(info);
        if !has_attempts {
            tx.execute_batch(SCHEMA_V4)?;
        }
        tx.pragma_update(None, "user_version", 4)?;
        tx.commit()?;
    }
    if current < 5 {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(SCHEMA_V5)?;
        tx.pragma_update(None, "user_version", 5)?;
        tx.commit()?;
    }
    if current < 6 {
        let tx = conn.unchecked_transaction()?;
        // Guard against a partially migrated database (column present but
        // user_version not bumped).
        let mut info = tx.prepare("PRAGMA table_info(accounts)")?;
        let rows = info.query_map([], |row| row.get::<_, String>(1))?;
        let has_auth_kind = rows
            .collect::<Result<Vec<_>, _>>()?
            .iter()
            .any(|name| name == "auth_kind");
        drop(info);
        if !has_auth_kind {
            tx.execute_batch(SCHEMA_V6)?;
        }
        tx.pragma_update(None, "user_version", 6)?;
        tx.commit()?;
    }
    Ok(())
}

pub(crate) const SCHEMA_V1: &str = r#"
CREATE TABLE accounts (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    email         TEXT    NOT NULL UNIQUE,
    display_name  TEXT    NOT NULL DEFAULT '',
    provider      TEXT    NOT NULL DEFAULT 'generic',
    imap_host     TEXT    NOT NULL,
    imap_port     INTEGER NOT NULL DEFAULT 993,
    imap_tls      TEXT    NOT NULL DEFAULT 'implicit',
    smtp_host     TEXT    NOT NULL DEFAULT '',
    smtp_port     INTEGER NOT NULL DEFAULT 465,
    smtp_tls      TEXT    NOT NULL DEFAULT 'implicit',
    username      TEXT    NOT NULL DEFAULT '',
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL
);

CREATE TABLE folders (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id      INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    name            TEXT    NOT NULL,
    raw_name        TEXT    NOT NULL DEFAULT '',
    delimiter       TEXT,
    role            TEXT,
    selectable      INTEGER NOT NULL DEFAULT 1,
    uid_validity    INTEGER,
    last_synced_uid INTEGER NOT NULL DEFAULT 0,
    UNIQUE (account_id, name)
);

CREATE TABLE messages (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id      INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    folder_id       INTEGER NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
    uid             INTEGER NOT NULL,
    message_id      TEXT,
    in_reply_to     TEXT,
    references_raw  TEXT,
    thread_id       INTEGER,
    subject         TEXT    NOT NULL DEFAULT '',
    from_name       TEXT    NOT NULL DEFAULT '',
    from_addr       TEXT    NOT NULL DEFAULT '',
    to_addrs        TEXT    NOT NULL DEFAULT '[]',
    cc_addrs        TEXT    NOT NULL DEFAULT '[]',
    date_ts         INTEGER NOT NULL DEFAULT 0,
    internal_date   INTEGER NOT NULL DEFAULT 0,
    size_bytes      INTEGER NOT NULL DEFAULT 0,
    snippet         TEXT    NOT NULL DEFAULT '',
    has_attachments INTEGER NOT NULL DEFAULT 0,
    is_read         INTEGER NOT NULL DEFAULT 0,
    is_starred      INTEGER NOT NULL DEFAULT 0,
    is_answered     INTEGER NOT NULL DEFAULT 0,
    is_draft        INTEGER NOT NULL DEFAULT 0,
    is_deleted      INTEGER NOT NULL DEFAULT 0,
    flags           TEXT    NOT NULL DEFAULT '',
    body_fetched    INTEGER NOT NULL DEFAULT 0,
    created_at      INTEGER NOT NULL,
    UNIQUE (folder_id, uid)
);

CREATE INDEX idx_messages_folder_date ON messages(folder_id, date_ts DESC, id DESC);
CREATE INDEX idx_messages_account_date ON messages(account_id, date_ts DESC, id DESC);
CREATE INDEX idx_messages_thread ON messages(thread_id);
CREATE INDEX idx_messages_message_id ON messages(message_id);
CREATE INDEX idx_messages_from ON messages(from_addr);

CREATE TABLE message_bodies (
    message_id INTEGER PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
    text_plain TEXT,
    html_raw   TEXT,
    html_clean TEXT,
    fetched_at INTEGER
);

CREATE TABLE attachments (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    message_id   INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    filename     TEXT    NOT NULL DEFAULT '',
    content_type TEXT    NOT NULL DEFAULT 'application/octet-stream',
    size_bytes   INTEGER NOT NULL DEFAULT 0,
    sha256       TEXT    NOT NULL,
    content_id   TEXT,
    is_inline    INTEGER NOT NULL DEFAULT 0,
    UNIQUE (message_id, sha256, filename)
);

CREATE INDEX idx_attachments_sha ON attachments(sha256);

CREATE TABLE threads (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id      INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    subject_norm    TEXT    NOT NULL DEFAULT '',
    last_message_at INTEGER NOT NULL DEFAULT 0,
    message_count   INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE labels (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    name       TEXT    NOT NULL,
    color      TEXT,
    UNIQUE (account_id, name)
);

CREATE TABLE message_labels (
    message_id INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    label_id   INTEGER NOT NULL REFERENCES labels(id) ON DELETE CASCADE,
    PRIMARY KEY (message_id, label_id)
);

CREATE TABLE rules (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id   INTEGER REFERENCES accounts(id) ON DELETE CASCADE,
    name         TEXT    NOT NULL,
    enabled      INTEGER NOT NULL DEFAULT 1,
    match_json   TEXT    NOT NULL,
    actions_json TEXT    NOT NULL,
    created_at   INTEGER NOT NULL
);

CREATE TABLE saved_searches (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT    NOT NULL,
    query      TEXT    NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

-- Full-text index: trigram tokenizer gives substring matching for Chinese and
-- Latin text; the rowid is the owning messages.id.
CREATE VIRTUAL TABLE messages_fts USING fts5(
    subject,
    from_text,
    to_text,
    body_text,
    tokenize = 'trigram'
);

-- Keep the FTS index in step when messages are deleted directly or through a
-- foreign-key cascade (recursive_triggers is enabled per connection).
CREATE TRIGGER messages_after_delete AFTER DELETE ON messages BEGIN
    DELETE FROM messages_fts WHERE rowid = old.id;
END;
"#;

/// Schema v2: queued sends for scheduled delivery and the undo-send window.
pub(crate) const SCHEMA_V2: &str = r#"
CREATE TABLE pending_sends (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id   INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    payload_json TEXT    NOT NULL,
    due_at       INTEGER NOT NULL,
    created_at   INTEGER NOT NULL
);
CREATE INDEX idx_pending_sends_due ON pending_sends(due_at);
"#;

/// Schema v3: keep the raw RFC 5322 source when fetched, for faithful `.eml` export.
pub(crate) const SCHEMA_V3: &str = r#"
ALTER TABLE message_bodies ADD COLUMN raw_source BLOB;
"#;

/// Schema v4: retry bookkeeping for scheduled sends and a partial index for
/// unread counts (which otherwise scans every message on each badge refresh).
pub(crate) const SCHEMA_V4: &str = r#"
ALTER TABLE pending_sends ADD COLUMN attempts INTEGER NOT NULL DEFAULT 0;
ALTER TABLE pending_sends ADD COLUMN last_error TEXT;
CREATE INDEX IF NOT EXISTS idx_messages_unread
    ON messages(folder_id, account_id) WHERE is_read = 0 AND is_deleted = 0;
"#;

/// Schema v5: indexes backing persistent cross-folder conversation threading.
pub(crate) const SCHEMA_V5: &str = r#"
CREATE INDEX IF NOT EXISTS idx_threads_subject
    ON threads(account_id, subject_norm, last_message_at DESC);
CREATE INDEX IF NOT EXISTS idx_messages_account_message_id
    ON messages(account_id, message_id);
"#;

/// Schema v6: how an account authenticates — `password` (password /
/// authorisation code / app password, the default for existing rows) or
/// `oauth2` with the provider identifier (`google`, `microsoft`). OAuth
/// refresh tokens live in the OS keyring, never in SQLite.
pub(crate) const SCHEMA_V6: &str = r#"
ALTER TABLE accounts ADD COLUMN auth_kind TEXT NOT NULL DEFAULT 'password';
ALTER TABLE accounts ADD COLUMN oauth_provider TEXT;
"#;
