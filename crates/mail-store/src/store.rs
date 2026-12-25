use std::collections::HashMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};

use crate::StoreError;
use mail_core::mime::ParsedMessage;

use crate::models::{
    Account, Attachment, FlagPatch, Folder, FolderUnread, Message, MessageBody, NewAccount,
    NewAttachment, NewFolder, NewMessage, PendingSend, SavedSearch, SearchScope, TlsSetting,
};
use crate::rules::{self, NewRule, Rule};
use crate::schema::{configure, migrate};
use crate::search::{Filter, build_fts_query, escape_like, parse_query};

const MESSAGE_COLUMNS: &str = "m.id, m.account_id, m.folder_id, m.uid, m.message_id, m.in_reply_to, \
m.references_raw, m.thread_id, m.subject, m.from_name, m.from_addr, m.to_addrs, m.cc_addrs, \
m.date_ts, m.internal_date, m.size_bytes, m.snippet, m.has_attachments, m.is_read, m.is_starred, \
m.is_answered, m.is_draft, m.is_deleted, m.flags, m.body_fetched";

const UPSERT_MESSAGE_SQL: &str = "INSERT INTO messages (
    account_id, folder_id, uid, message_id, in_reply_to, references_raw, subject, from_name,
    from_addr, to_addrs, cc_addrs, date_ts, internal_date, size_bytes, snippet, has_attachments,
    is_read, is_starred, is_answered, is_draft, is_deleted, flags, created_at
) VALUES (
    ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20,
    ?21, ?22, ?23
)
ON CONFLICT(folder_id, uid) DO UPDATE SET
    message_id = excluded.message_id,
    in_reply_to = excluded.in_reply_to,
    references_raw = excluded.references_raw,
    subject = excluded.subject,
    from_name = excluded.from_name,
    from_addr = excluded.from_addr,
    to_addrs = excluded.to_addrs,
    cc_addrs = excluded.cc_addrs,
    date_ts = excluded.date_ts,
    internal_date = excluded.internal_date,
    size_bytes = excluded.size_bytes,
    snippet = excluded.snippet,
    has_attachments = excluded.has_attachments,
    is_read = excluded.is_read,
    is_starred = excluded.is_starred,
    is_answered = excluded.is_answered,
    is_draft = excluded.is_draft,
    is_deleted = excluded.is_deleted,
    flags = excluded.flags
RETURNING id";

const FOLDER_COLUMNS: &str =
    "id, account_id, name, raw_name, delimiter, role, selectable, uid_validity, last_synced_uid";

const ACCOUNT_COLUMNS: &str = "id, email, display_name, provider, imap_host, imap_port, imap_tls, \
smtp_host, smtp_port, smtp_tls, username, created_at, updated_at, auth_kind, oauth_provider";

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn map_account(row: &Row<'_>) -> rusqlite::Result<Account> {
    let imap_tls: String = row.get(6)?;
    let smtp_tls: String = row.get(9)?;
    Ok(Account {
        id: row.get(0)?,
        email: row.get(1)?,
        display_name: row.get(2)?,
        provider: row.get(3)?,
        imap_host: row.get(4)?,
        imap_port: row.get(5)?,
        imap_tls: TlsSetting::parse(&imap_tls),
        smtp_host: row.get(7)?,
        smtp_port: row.get(8)?,
        smtp_tls: TlsSetting::parse(&smtp_tls),
        username: row.get(10)?,
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
        auth_kind: row.get(13)?,
        oauth_provider: row.get(14)?,
    })
}

fn map_folder(row: &Row<'_>) -> rusqlite::Result<Folder> {
    Ok(Folder {
        id: row.get(0)?,
        account_id: row.get(1)?,
        name: row.get(2)?,
        raw_name: row.get(3)?,
        delimiter: row.get(4)?,
        role: row.get(5)?,
        selectable: row.get::<_, i64>(6)? != 0,
        uid_validity: row.get(7)?,
        last_synced_uid: row.get(8)?,
    })
}

const THREAD_SUBJECT_WINDOW: i64 = 30 * 24 * 3600;
const SUBJECT_PREFIXES: [&str; 9] = [
    "re:",
    "fwd:",
    "fw:",
    "回复:",
    "回复：",
    "答复:",
    "答复：",
    "转发:",
    "转发：",
];

fn normalize_thread_subject(subject: &str) -> String {
    let mut current = subject.trim().to_string();
    for _ in 0..32 {
        let lower = current.to_ascii_lowercase();
        let stripped = SUBJECT_PREFIXES.iter().find_map(|prefix| {
            lower
                .starts_with(prefix)
                .then(|| current[prefix.len()..].trim_start().to_string())
        });
        match stripped {
            Some(next) if next != current => current = next,
            _ => break,
        }
    }
    current
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

fn thread_chain_ids(msg: &NewMessage) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    let mut push = |raw: &str| {
        let id = raw.trim().trim_matches(['<', '>']).trim();
        if !id.is_empty() && !ids.iter().any(|existing| existing == id) {
            ids.push(id.to_string());
        }
    };
    for raw in msg.references.as_deref().unwrap_or("").split_whitespace() {
        push(raw);
    }
    for raw in [msg.in_reply_to.as_deref(), msg.message_id.as_deref()]
        .into_iter()
        .flatten()
    {
        push(raw);
    }
    ids
}

/// Resolve a persistent thread id shared by messages across folders: first by
/// RFC 5322 ancestry, then by normalised subject inside a 30-day window, and
/// finally by creating a new thread row.
fn assign_thread_id(
    tx: &Transaction<'_>,
    account_id: i64,
    msg: &NewMessage,
    date_ts: i64,
) -> Result<i64, StoreError> {
    let ids = thread_chain_ids(msg);
    if !ids.is_empty() {
        let placeholders = vec!["?"; ids.len()].join(", ");
        let sql = format!(
            "SELECT thread_id FROM messages \
             WHERE account_id = ?1 AND thread_id IS NOT NULL AND message_id IN ({placeholders}) \
             ORDER BY id LIMIT 1"
        );
        let mut params_vec: Vec<Value> = vec![Value::Integer(account_id)];
        params_vec.extend(ids.into_iter().map(Value::Text));
        let found = tx
            .prepare(&sql)?
            .query_row(rusqlite::params_from_iter(params_vec), |row| {
                row.get::<_, i64>(0)
            })
            .optional()?;
        if let Some(thread_id) = found {
            return Ok(thread_id);
        }
    }

    let subject_norm = normalize_thread_subject(&msg.subject);
    if !subject_norm.is_empty() {
        let found: Option<i64> = tx
            .query_row(
                "SELECT id FROM threads \
                 WHERE account_id = ?1 AND subject_norm = ?2 \
                   AND last_message_at BETWEEN ?3 AND ?4 \
                 ORDER BY last_message_at DESC LIMIT 1",
                params![
                    account_id,
                    subject_norm,
                    date_ts - THREAD_SUBJECT_WINDOW,
                    date_ts + THREAD_SUBJECT_WINDOW
                ],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(thread_id) = found {
            return Ok(thread_id);
        }
    }

    Ok(tx.query_row(
        "INSERT INTO threads (account_id, subject_norm, last_message_at, message_count) \
         VALUES (?1, ?2, ?3, 0) RETURNING id",
        params![account_id, subject_norm, date_ts],
        |row| row.get(0),
    )?)
}

fn map_message(row: &Row<'_>) -> rusqlite::Result<Message> {
    let to_raw: String = row.get(11)?;
    let cc_raw: String = row.get(12)?;
    let flags_raw: String = row.get(23)?;
    Ok(Message {
        id: row.get(0)?,
        account_id: row.get(1)?,
        folder_id: row.get(2)?,
        uid: row.get(3)?,
        message_id: row.get(4)?,
        in_reply_to: row.get(5)?,
        references: row.get(6)?,
        thread_id: row.get(7)?,
        subject: row.get(8)?,
        from_name: row.get(9)?,
        from_addr: row.get(10)?,
        to_addrs: serde_json::from_str(&to_raw).unwrap_or_default(),
        cc_addrs: serde_json::from_str(&cc_raw).unwrap_or_default(),
        date_ts: row.get(13)?,
        internal_date: row.get(14)?,
        size: row.get(15)?,
        snippet: row.get(16)?,
        has_attachments: row.get::<_, i64>(17)? != 0,
        is_read: row.get::<_, i64>(18)? != 0,
        is_starred: row.get::<_, i64>(19)? != 0,
        is_answered: row.get::<_, i64>(20)? != 0,
        is_draft: row.get::<_, i64>(21)? != 0,
        is_deleted: row.get::<_, i64>(22)? != 0,
        flags: flags_raw.split_whitespace().map(str::to_string).collect(),
        body_fetched: row.get::<_, i64>(24)? != 0,
    })
}

fn map_attachment(row: &Row<'_>) -> rusqlite::Result<Attachment> {
    Ok(Attachment {
        id: row.get(0)?,
        message_id: row.get(1)?,
        filename: row.get(2)?,
        content_type: row.get(3)?,
        size: row.get::<_, i64>(4)? as u64,
        sha256: row.get(5)?,
        content_id: row.get(6)?,
        is_inline: row.get::<_, i64>(7)? != 0,
    })
}

/// Handle to the local SQLite database. Cheap to keep behind a `Mutex` in the
/// desktop layer; all methods take `&self` except the batch writer.
pub struct Store {
    conn: Connection,
}

impl Store {
    /// Open (or create) the database at `path`, apply pragmas and migrate.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        let conn = Connection::open(path)?;
        Self::from_connection(conn)
    }

    /// In-memory database with the full schema (tests / temporary sessions).
    pub fn open_in_memory() -> Result<Self, StoreError> {
        let conn = Connection::open_in_memory()?;
        Self::from_connection(conn)
    }

    /// Wrap an existing connection: configure pragmas and run migrations.
    pub fn from_connection(conn: Connection) -> Result<Self, StoreError> {
        configure(&conn)?;
        migrate(&conn)?;
        Ok(Self { conn })
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    pub fn into_connection(self) -> Connection {
        self.conn
    }

    /// Current `PRAGMA user_version`.
    pub fn schema_version(&self) -> Result<i32, StoreError> {
        let version: i32 = self
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))?;
        Ok(version)
    }

    // -----------------------------------------------------------------------
    // Accounts
    // -----------------------------------------------------------------------

    /// Insert a new account or update the existing one with the same `email`.
    pub fn upsert_account(&self, account: &NewAccount) -> Result<Account, StoreError> {
        self.upsert_account_with_auth(account, "password", None)
    }

    /// Insert or update an account, recording how it authenticates:
    /// `auth_kind` is `password` or `oauth2`, `oauth_provider` is the OAuth
    /// provider id (`google` / `microsoft`) for `oauth2` accounts.
    pub fn upsert_account_with_auth(
        &self,
        account: &NewAccount,
        auth_kind: &str,
        oauth_provider: Option<&str>,
    ) -> Result<Account, StoreError> {
        let now = now_unix();
        let auth_kind = if auth_kind == "oauth2" {
            "oauth2"
        } else {
            "password"
        };
        let id: i64 = self.conn.query_row(
            "INSERT INTO accounts (email, display_name, provider, imap_host, imap_port, imap_tls, \
             smtp_host, smtp_port, smtp_tls, username, created_at, updated_at, auth_kind, oauth_provider) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11, ?12, ?13) \
             ON CONFLICT(email) DO UPDATE SET \
               display_name = excluded.display_name, provider = excluded.provider, \
               imap_host = excluded.imap_host, imap_port = excluded.imap_port, \
               imap_tls = excluded.imap_tls, smtp_host = excluded.smtp_host, \
               smtp_port = excluded.smtp_port, smtp_tls = excluded.smtp_tls, \
               username = excluded.username, updated_at = excluded.updated_at, \
               auth_kind = excluded.auth_kind, oauth_provider = excluded.oauth_provider \
             RETURNING id",
            params![
                account.email,
                account.display_name,
                account.provider,
                account.imap_host,
                account.imap_port,
                account.imap_tls.as_str(),
                account.smtp_host,
                account.smtp_port,
                account.smtp_tls.as_str(),
                account.username,
                now,
                auth_kind,
                oauth_provider,
            ],
            |row| row.get(0),
        )?;
        self.get_account(id)?.ok_or(StoreError::NotFound {
            entity: "account",
            id,
        })
    }

    pub fn get_account(&self, id: i64) -> Result<Option<Account>, StoreError> {
        let sql = format!("SELECT {ACCOUNT_COLUMNS} FROM accounts WHERE id = ?1");
        Ok(self.conn.query_row(&sql, [id], map_account).optional()?)
    }

    pub fn list_accounts(&self) -> Result<Vec<Account>, StoreError> {
        let sql = format!("SELECT {ACCOUNT_COLUMNS} FROM accounts ORDER BY id");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], map_account)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Delete an account and (through foreign-key cascades) its folders,
    /// messages, bodies, attachments, FTS rows, labels and rules.
    pub fn delete_account(&self, id: i64) -> Result<bool, StoreError> {
        Ok(self
            .conn
            .execute("DELETE FROM accounts WHERE id = ?1", [id])?
            > 0)
    }

    // -----------------------------------------------------------------------
    // Folders
    // -----------------------------------------------------------------------

    /// Insert a folder or refresh its metadata; sync cursors are preserved.
    pub fn upsert_folder(&self, folder: &NewFolder) -> Result<Folder, StoreError> {
        let id: i64 = self.conn.query_row(
            "INSERT INTO folders (account_id, name, raw_name, delimiter, role, selectable) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
             ON CONFLICT(account_id, name) DO UPDATE SET \
               raw_name = excluded.raw_name, delimiter = excluded.delimiter, \
               role = COALESCE(excluded.role, folders.role), selectable = excluded.selectable \
             RETURNING id",
            params![
                folder.account_id,
                folder.name,
                folder.raw_name,
                folder.delimiter,
                folder.role,
                folder.selectable,
            ],
            |row| row.get(0),
        )?;
        self.get_folder(id)?.ok_or(StoreError::NotFound {
            entity: "folder",
            id,
        })
    }

    pub fn get_folder(&self, id: i64) -> Result<Option<Folder>, StoreError> {
        let sql = format!("SELECT {FOLDER_COLUMNS} FROM folders WHERE id = ?1");
        Ok(self.conn.query_row(&sql, [id], map_folder).optional()?)
    }

    pub fn list_folders(&self, account_id: i64) -> Result<Vec<Folder>, StoreError> {
        let sql = format!("SELECT {FOLDER_COLUMNS} FROM folders WHERE account_id = ?1 ORDER BY id");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([account_id], map_folder)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Persist the sync cursor after a successful pass over a folder.
    pub fn set_folder_sync_state(
        &self,
        folder_id: i64,
        uid_validity: Option<u32>,
        last_synced_uid: u32,
    ) -> Result<bool, StoreError> {
        Ok(self.conn.execute(
            "UPDATE folders SET uid_validity = ?1, last_synced_uid = ?2 WHERE id = ?3",
            params![uid_validity, last_synced_uid, folder_id],
        )? > 0)
    }

    // -----------------------------------------------------------------------
    // Messages
    // -----------------------------------------------------------------------

    /// Insert or update a batch of messages in one transaction, keeping the
    /// FTS index in step. Returns the message ids in batch order. Re-inserting
    /// the same `(folder_id, uid)` updates the existing row and its `id`.
    pub fn insert_messages(&mut self, batch: &[NewMessage]) -> Result<Vec<i64>, StoreError> {
        if batch.is_empty() {
            return Ok(Vec::new());
        }
        let now = now_unix();
        let tx = self.conn.transaction()?;
        let rules_enabled = tx
            .query_row(
                "SELECT value FROM settings WHERE key = 'feature.rules'",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .map(|value| value == "1")
            .unwrap_or(true);
        let loaded_rules = if rules_enabled {
            rules::load_rules(&tx)?
        } else {
            rules::LoadedRules::empty()
        };
        let mut ids = Vec::with_capacity(batch.len());
        let mut folder_accounts: HashMap<i64, i64> = HashMap::new();
        let mut folder_rows = tx.prepare("SELECT id, account_id FROM folders")?;
        let folder_list = folder_rows
            .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        folder_accounts.extend(folder_list);
        drop(folder_rows);

        for msg in batch {
            let account_id = *folder_accounts
                .get(&msg.folder_id)
                .ok_or(StoreError::NotFound {
                    entity: "folder",
                    id: msg.folder_id,
                })?;

            let to_json = serde_json::to_string(&msg.to_addrs)?;
            let cc_json = serde_json::to_string(&msg.cc_addrs)?;
            let flags = msg.flags.join(" ");

            let id: i64 = tx.query_row(
                UPSERT_MESSAGE_SQL,
                params![
                    account_id,
                    msg.folder_id,
                    msg.uid,
                    msg.message_id,
                    msg.in_reply_to,
                    msg.references,
                    msg.subject,
                    msg.from_name,
                    msg.from_addr,
                    to_json,
                    cc_json,
                    msg.date_ts,
                    msg.internal_date,
                    msg.size,
                    msg.snippet,
                    msg.has_attachments,
                    msg.is_read,
                    msg.is_starred,
                    msg.is_answered,
                    msg.is_draft,
                    false,
                    flags,
                    now,
                ],
                |row| row.get(0),
            )?;

            // Persistent cross-folder conversation threading. Existing upserts
            // keep their thread id so re-syncing never splits a conversation.
            let existing_thread: Option<i64> = tx.query_row(
                "SELECT thread_id FROM messages WHERE id = ?1",
                [id],
                |row| row.get(0),
            )?;
            if existing_thread.is_none() {
                let date_ts = msg.date_ts.max(msg.internal_date);
                let thread_id = assign_thread_id(&tx, account_id, msg, date_ts)?;
                tx.execute(
                    "UPDATE messages SET thread_id = ?1 WHERE id = ?2",
                    params![thread_id, id],
                )?;
                tx.execute(
                    "UPDATE threads SET message_count = message_count + 1, \
                     last_message_at = MAX(last_message_at, ?1) WHERE id = ?2",
                    params![date_ts, thread_id],
                )?;
            }

            let before = rules::RuleOutcome::from(msg);
            let mut outcome = rules::evaluate(&loaded_rules, account_id, msg, &folder_accounts);
            if outcome.folder_id != msg.folder_id {
                let collision: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM messages WHERE folder_id = ?1 AND uid = ?2 AND id <> ?3)",
                    params![outcome.folder_id, msg.uid, id],
                    |row| row.get(0),
                )?;
                if collision {
                    outcome.folder_id = msg.folder_id;
                }
            }
            if outcome.is_read != before.is_read
                || outcome.is_starred != before.is_starred
                || outcome.is_deleted != before.is_deleted
                || outcome.folder_id != before.folder_id
            {
                tx.execute(
                    "UPDATE messages SET is_read = ?1, is_starred = ?2, is_deleted = ?3, folder_id = ?4 WHERE id = ?5",
                    params![
                        outcome.is_read,
                        outcome.is_starred,
                        outcome.is_deleted,
                        outcome.folder_id,
                        id,
                    ],
                )?;
            }

            let from_text = format!("{} {}", msg.from_name, msg.from_addr)
                .trim()
                .to_string();
            let to_text = to_json_columns(&msg.to_addrs);
            upsert_fts_row(&tx, id, &msg.subject, &from_text, &to_text)?;
            ids.push(id);
        }

        tx.commit()?;
        Ok(ids)
    }

    pub fn get_message(&self, id: i64) -> Result<Option<Message>, StoreError> {
        let sql = format!("SELECT {MESSAGE_COLUMNS} FROM messages m WHERE m.id = ?1");
        Ok(self.conn.query_row(&sql, [id], map_message).optional()?)
    }

    pub fn get_message_by_uid(
        &self,
        folder_id: i64,
        uid: u32,
    ) -> Result<Option<Message>, StoreError> {
        let sql = format!(
            "SELECT {MESSAGE_COLUMNS} FROM messages m WHERE m.folder_id = ?1 AND m.uid = ?2"
        );
        Ok(self
            .conn
            .query_row(&sql, params![folder_id, uid], map_message)
            .optional()?)
    }

    /// Newest first (`date_ts DESC, id DESC`), without soft-deleted rows.
    pub fn list_messages(
        &self,
        folder_id: i64,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<Message>, StoreError> {
        let sql = format!(
            "SELECT {MESSAGE_COLUMNS} FROM messages m \
             WHERE m.folder_id = ?1 AND m.is_deleted = 0 \
             ORDER BY m.date_ts DESC, m.id DESC LIMIT ?2 OFFSET ?3"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![folder_id, limit, offset], map_message)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Messages belonging to a persistent conversation across all folders,
    /// newest first. Used by the reading pane's thread switcher.
    pub fn list_thread_messages(
        &self,
        thread_id: i64,
        limit: u32,
    ) -> Result<Vec<Message>, StoreError> {
        let sql = format!(
            "SELECT {MESSAGE_COLUMNS} FROM messages m \
             WHERE m.thread_id = ?1 AND m.is_deleted = 0 \
             ORDER BY m.date_ts DESC, m.id DESC LIMIT ?2"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![thread_id, limit.min(200)], map_message)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Apply a partial flag change; returns `false` when the message is gone.
    pub fn apply_flag_patch(&self, message_id: i64, patch: &FlagPatch) -> Result<bool, StoreError> {
        let Some(current) = self.get_message(message_id)? else {
            return Ok(false);
        };
        let is_read = patch.is_read.unwrap_or(current.is_read);
        let is_starred = patch.is_starred.unwrap_or(current.is_starred);
        let is_answered = patch.is_answered.unwrap_or(current.is_answered);
        let is_deleted = patch.is_deleted.unwrap_or(current.is_deleted);
        let flags = patch.flags.clone().unwrap_or(current.flags);
        self.conn.execute(
            "UPDATE messages SET is_read = ?1, is_starred = ?2, is_answered = ?3, \
             is_deleted = ?4, flags = ?5 WHERE id = ?6",
            params![
                is_read,
                is_starred,
                is_answered,
                is_deleted,
                flags.join(" "),
                message_id
            ],
        )?;
        Ok(true)
    }

    /// Delete one message (the FTS row is removed by trigger).
    pub fn delete_message(&self, id: i64) -> Result<bool, StoreError> {
        Ok(self
            .conn
            .execute("DELETE FROM messages WHERE id = ?1", [id])?
            > 0)
    }

    /// Remove every message in a folder and reset its sync cursor. Used when
    /// the server reports a new `UIDVALIDITY`.
    pub fn clear_folder(&mut self, folder_id: i64) -> Result<usize, StoreError> {
        let tx = self.conn.transaction()?;
        let removed = tx.execute("DELETE FROM messages WHERE folder_id = ?1", [folder_id])?;
        tx.execute(
            "UPDATE folders SET last_synced_uid = 0 WHERE id = ?1",
            [folder_id],
        )?;
        tx.commit()?;
        Ok(removed)
    }

    // -----------------------------------------------------------------------
    // Bodies
    // -----------------------------------------------------------------------

    /// Store (or replace) the body of `message_id` and index its plain text
    /// for search. Fails when the message does not exist (FK constraint).
    pub fn save_body(
        &self,
        message_id: i64,
        text_plain: Option<&str>,
        html_raw: Option<&str>,
        html_clean: Option<&str>,
    ) -> Result<(), StoreError> {
        let fetched_at = now_unix();
        self.conn.execute(
            "INSERT INTO message_bodies (message_id, text_plain, html_raw, html_clean, fetched_at) \
             VALUES (?1, ?2, ?3, ?4, ?5) \
             ON CONFLICT(message_id) DO UPDATE SET \
               text_plain = excluded.text_plain, html_raw = excluded.html_raw, \
               html_clean = excluded.html_clean, fetched_at = excluded.fetched_at",
            params![message_id, text_plain, html_raw, html_clean, fetched_at],
        )?;
        self.conn.execute(
            "UPDATE messages SET body_fetched = 1 WHERE id = ?1",
            [message_id],
        )?;
        let body_text = text_plain.or(html_clean).unwrap_or("");
        self.conn.execute(
            "UPDATE messages_fts SET body_text = ?1 WHERE rowid = ?2",
            params![body_text, message_id],
        )?;
        Ok(())
    }

    pub fn get_body(&self, message_id: i64) -> Result<Option<MessageBody>, StoreError> {
        Ok(self
            .conn
            .query_row(
                "SELECT message_id, text_plain, html_raw, html_clean, fetched_at \
                 FROM message_bodies WHERE message_id = ?1",
                [message_id],
                |row| {
                    Ok(MessageBody {
                        message_id: row.get(0)?,
                        text_plain: row.get(1)?,
                        html_raw: row.get(2)?,
                        html_clean: row.get(3)?,
                        fetched_at: row.get(4)?,
                    })
                },
            )
            .optional()?)
    }

    /// Persist a fetched message body: plain text, raw + sanitized HTML and
    /// attachments (content-addressed blobs). Returns how many attachments
    /// were recorded.
    pub fn save_parsed_body(
        &self,
        message_id: i64,
        parsed: &ParsedMessage,
        blob_dir: &Path,
    ) -> Result<usize, StoreError> {
        let html_clean = parsed.html_raw.as_deref().map(mail_core::html::sanitize);
        self.save_body(
            message_id,
            parsed.text_plain.as_deref(),
            parsed.html_raw.as_deref(),
            html_clean.as_deref(),
        )?;
        let mut recorded = 0usize;
        for attachment in &parsed.attachments {
            let blob = crate::store_blob(blob_dir, &attachment.data)?;
            self.add_attachment(&NewAttachment {
                message_id,
                filename: attachment.filename.clone(),
                content_type: attachment.content_type.clone(),
                size: blob.size,
                sha256: blob.sha256,
                content_id: attachment.content_id.clone(),
                is_inline: attachment.is_inline,
            })?;
            recorded += 1;
        }
        if recorded > 0 {
            self.conn.execute(
                "UPDATE messages SET has_attachments = 1 WHERE id = ?1",
                [message_id],
            )?;
        }
        Ok(recorded)
    }

    // -----------------------------------------------------------------------
    // Search
    // -----------------------------------------------------------------------

    /// Full-text search over subject, sender, recipients and body, plus
    /// structured filters (`from:`, `to:`, `subject:`, `has:attachments`,
    /// `is:unread|read|starred|answered`, `since:YYYY-MM-DD`, `before:…`).
    ///
    /// Free terms of 3+ characters go through the trigram FTS index; any
    /// shorter term (or a mixed query) falls back to escaped `LIKE` over the
    /// same columns. Filters are always applied as escaped `LIKE` / equality /
    /// range predicates. An empty free-term query returns the newest messages
    /// in scope, narrowed only by the filters.
    pub fn search_messages(
        &self,
        scope: SearchScope,
        query: &str,
        limit: u32,
    ) -> Result<Vec<Message>, StoreError> {
        let parsed = parse_query(query);
        let limit = i64::from(limit.min(1000));

        let mut params_vec: Vec<Value> = Vec::new();
        let mut sql = String::new();

        if parsed.terms.is_empty() {
            sql.push_str(&format!(
                "SELECT {MESSAGE_COLUMNS} FROM messages m WHERE m.is_deleted = 0"
            ));
        } else if let Some(fts_expr) = build_fts_query(&parsed.terms) {
            sql.push_str(&format!(
                "SELECT {MESSAGE_COLUMNS} FROM messages m \
                 WHERE m.is_deleted = 0 AND m.id IN \
                 (SELECT rowid FROM messages_fts WHERE messages_fts MATCH ?)"
            ));
            params_vec.push(Value::Text(fts_expr));
        } else {
            sql.push_str(&format!(
                "SELECT {MESSAGE_COLUMNS} FROM messages m \
                 LEFT JOIN message_bodies b ON b.message_id = m.id \
                 WHERE m.is_deleted = 0"
            ));
            for term in &parsed.terms {
                sql.push_str(
                    " AND (m.subject LIKE ? ESCAPE '\\' OR m.from_name LIKE ? ESCAPE '\\' \
                      OR m.from_addr LIKE ? ESCAPE '\\' OR m.to_addrs LIKE ? ESCAPE '\\' \
                      OR COALESCE(b.text_plain, b.html_clean, '') LIKE ? ESCAPE '\\')",
                );
                let pattern = format!("%{}%", escape_like(term));
                for _ in 0..5 {
                    params_vec.push(Value::Text(pattern.clone()));
                }
            }
        }

        for filter in &parsed.filters {
            match filter {
                Filter::From(value) => {
                    sql.push_str(
                        " AND (m.from_name LIKE ? ESCAPE '\\' OR m.from_addr LIKE ? ESCAPE '\\')",
                    );
                    let pattern = format!("%{}%", escape_like(value));
                    params_vec.push(Value::Text(pattern.clone()));
                    params_vec.push(Value::Text(pattern));
                }
                Filter::To(value) => {
                    sql.push_str(
                        " AND (m.to_addrs LIKE ? ESCAPE '\\' OR m.cc_addrs LIKE ? ESCAPE '\\')",
                    );
                    let pattern = format!("%{}%", escape_like(value));
                    params_vec.push(Value::Text(pattern.clone()));
                    params_vec.push(Value::Text(pattern));
                }
                Filter::Subject(value) => {
                    sql.push_str(" AND m.subject LIKE ? ESCAPE '\\'");
                    params_vec.push(Value::Text(format!("%{}%", escape_like(value))));
                }
                Filter::HasAttachments => {
                    sql.push_str(" AND m.has_attachments = 1");
                }
                Filter::IsRead(read) => {
                    sql.push_str(" AND m.is_read = ?");
                    params_vec.push(Value::Integer(i64::from(*read)));
                }
                Filter::IsStarred(starred) => {
                    sql.push_str(" AND m.is_starred = ?");
                    params_vec.push(Value::Integer(i64::from(*starred)));
                }
                Filter::IsAnswered(answered) => {
                    sql.push_str(" AND m.is_answered = ?");
                    params_vec.push(Value::Integer(i64::from(*answered)));
                }
                Filter::Since(ts) => {
                    sql.push_str(" AND m.date_ts >= ?");
                    params_vec.push(Value::Integer(*ts));
                }
                Filter::Before(ts) => {
                    sql.push_str(" AND m.date_ts < ?");
                    params_vec.push(Value::Integer(*ts));
                }
            }
        }

        match scope {
            SearchScope::All => {}
            SearchScope::Account(account_id) => {
                sql.push_str(" AND m.account_id = ?");
                params_vec.push(Value::Integer(account_id));
            }
            SearchScope::Folder(folder_id) => {
                sql.push_str(" AND m.folder_id = ?");
                params_vec.push(Value::Integer(folder_id));
            }
        }

        sql.push_str(" ORDER BY m.date_ts DESC, m.id DESC LIMIT ?");
        params_vec.push(Value::Integer(limit));

        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(params_vec.iter()), map_message)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Unread message counts per folder, excluding spam, trash and drafts
    /// (the numbers shown next to folders and aggregated for the tray badge).
    pub fn unread_counts(&self) -> Result<Vec<FolderUnread>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT m.folder_id, m.account_id, COUNT(*) \
             FROM messages m JOIN folders f ON f.id = m.folder_id \
             WHERE m.is_read = 0 AND m.is_deleted = 0 \
               AND COALESCE(f.role, '') NOT IN ('spam', 'trash', 'drafts') \
             GROUP BY m.folder_id, m.account_id \
             ORDER BY m.folder_id",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(FolderUnread {
                folder_id: row.get(0)?,
                account_id: row.get(1)?,
                unread: row.get::<_, i64>(2)?.max(0) as u32,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    // -----------------------------------------------------------------------
    // Rules and block / allow lists
    // -----------------------------------------------------------------------

    pub fn list_rules(&self) -> Result<Vec<Rule>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, account_id, name, enabled, match_json, actions_json, created_at              FROM rules ORDER BY id",
        )?;
        let rows = stmt.query_map([], |row| {
            let match_json: String = row.get(4)?;
            let actions_json: String = row.get(5)?;
            Ok(Rule {
                id: row.get(0)?,
                account_id: row.get(1)?,
                name: row.get(2)?,
                enabled: row.get::<_, i64>(3)? != 0,
                condition: serde_json::from_str(&match_json).unwrap_or_default(),
                action: serde_json::from_str(&actions_json).unwrap_or_default(),
                created_at: row.get(6)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn add_rule(&self, input: &NewRule) -> Result<Rule, StoreError> {
        let now = now_unix();
        let match_json = serde_json::to_string(&input.condition)?;
        let actions_json = serde_json::to_string(&input.action)?;
        let id = self.conn.query_row(
            "INSERT INTO rules (account_id, name, enabled, match_json, actions_json, created_at)              VALUES (?1, ?2, ?3, ?4, ?5, ?6) RETURNING id",
            params![
                input.account_id,
                input.name.trim(),
                i64::from(input.enabled),
                match_json,
                actions_json,
                now,
            ],
            |row| row.get(0),
        )?;
        Ok(Rule {
            id,
            account_id: input.account_id,
            name: input.name.trim().to_string(),
            enabled: input.enabled,
            condition: input.condition.clone(),
            action: input.action.clone(),
            created_at: now,
        })
    }

    pub fn set_rule_enabled(&self, id: i64, enabled: bool) -> Result<bool, StoreError> {
        Ok(self.conn.execute(
            "UPDATE rules SET enabled = ?1 WHERE id = ?2",
            params![i64::from(enabled), id],
        )? > 0)
    }

    pub fn delete_rule(&self, id: i64) -> Result<bool, StoreError> {
        Ok(self.conn.execute("DELETE FROM rules WHERE id = ?1", [id])? > 0)
    }

    pub fn get_pattern_list(&self, key: &str) -> Result<Vec<String>, StoreError> {
        match key {
            "blocklist" | "allowlist" => {
                Ok(rules::parse_patterns(self.get_setting(key)?.as_deref()))
            }
            _ => Err(StoreError::UnknownFeature(key.to_string())),
        }
    }

    pub fn set_pattern_list(&self, key: &str, patterns: &[String]) -> Result<(), StoreError> {
        if key != "blocklist" && key != "allowlist" {
            return Err(StoreError::UnknownFeature(key.to_string()));
        }
        let clean: Vec<String> = patterns
            .iter()
            .map(|item| item.trim().to_string())
            .filter(|item| !item.is_empty())
            .collect();
        self.set_setting(key, &serde_json::to_string(&clean)?)
    }

    // -----------------------------------------------------------------------
    // Queued / scheduled sends
    // -----------------------------------------------------------------------

    pub fn add_pending_send(
        &self,
        account_id: i64,
        payload_json: &str,
        due_at: i64,
    ) -> Result<i64, StoreError> {
        let now = now_unix();
        Ok(self.conn.query_row(
            "INSERT INTO pending_sends (account_id, payload_json, due_at, created_at)              VALUES (?1, ?2, ?3, ?4) RETURNING id",
            params![account_id, payload_json, due_at, now],
            |row| row.get(0),
        )?)
    }

    pub fn delete_pending_send(&self, id: i64) -> Result<bool, StoreError> {
        Ok(self
            .conn
            .execute("DELETE FROM pending_sends WHERE id = ?1", [id])?
            > 0)
    }

    pub fn list_due_pending_sends(&self, now: i64) -> Result<Vec<PendingSend>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, account_id, payload_json, due_at, created_at, attempts, last_error \
             FROM pending_sends WHERE due_at <= ?1 ORDER BY due_at, id",
        )?;
        let rows = stmt.query_map([now], |row| {
            Ok(PendingSend {
                id: row.get(0)?,
                account_id: row.get(1)?,
                payload_json: row.get(2)?,
                due_at: row.get(3)?,
                created_at: row.get(4)?,
                attempts: row.get(5)?,
                last_error: row.get(6)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Record a failed delivery attempt and postpone the next retry.
    pub fn record_pending_send_failure(
        &self,
        id: i64,
        error: &str,
        next_due_at: i64,
    ) -> Result<bool, StoreError> {
        Ok(self.conn.execute(
            "UPDATE pending_sends \
                 SET attempts = attempts + 1, last_error = ?1, due_at = ?2 WHERE id = ?3",
            params![error, next_due_at, id],
        )? > 0)
    }

    pub fn list_pending_sends(&self) -> Result<Vec<PendingSend>, StoreError> {
        self.list_due_pending_sends(i64::MAX)
    }

    /// Distinct local contacts (`(name, address)`), ordered by frequency.
    pub fn list_contacts(&self, limit: u32) -> Result<Vec<(String, String)>, StoreError> {
        let mut counts: HashMap<String, (String, u32)> = HashMap::new();
        let mut from_rows = self
            .conn
            .prepare("SELECT from_name, from_addr FROM messages WHERE from_addr <> ''")?;
        let rows = from_rows.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (name, addr) = row?;
            let key = addr.to_ascii_lowercase();
            let entry = counts.entry(key).or_insert((name.clone(), 0));
            if entry.0.is_empty() && !name.is_empty() {
                entry.0 = name;
            }
            entry.1 += 1;
        }
        drop(from_rows);
        let mut addr_rows = self
            .conn
            .prepare("SELECT to_addrs, cc_addrs FROM messages")?;
        let rows = addr_rows.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (to_json, cc_json) = row?;
            for raw in [to_json, cc_json] {
                if let Ok(list) = serde_json::from_str::<Vec<String>>(&raw) {
                    for addr in list {
                        let key = addr.to_ascii_lowercase();
                        if !key.is_empty() {
                            counts.entry(key).or_insert((String::new(), 0)).1 += 1;
                        }
                    }
                }
            }
        }
        let mut items: Vec<(String, String, u32)> = counts
            .into_iter()
            .map(|(addr, (name, count))| (name, addr, count))
            .collect();
        items.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.1.cmp(&b.1)));
        Ok(items
            .into_iter()
            .take(limit as usize)
            .map(|(name, addr, _)| (name, addr))
            .collect())
    }

    /// Cache the raw RFC 5322 source of a fetched message for `.eml` export.
    pub fn save_raw_source(&self, message_id: i64, raw: &[u8]) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO message_bodies (message_id, raw_source) VALUES (?1, ?2)              ON CONFLICT(message_id) DO UPDATE SET raw_source = excluded.raw_source",
            params![message_id, raw],
        )?;
        Ok(())
    }

    pub fn get_raw_source(&self, message_id: i64) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self
            .conn
            .query_row(
                "SELECT raw_source FROM message_bodies WHERE message_id = ?1",
                [message_id],
                |row| row.get::<_, Option<Vec<u8>>>(0),
            )
            .optional()?
            .flatten())
    }

    // -----------------------------------------------------------------------
    // Saved searches (smart folders)
    // -----------------------------------------------------------------------

    pub fn list_saved_searches(&self) -> Result<Vec<SavedSearch>, StoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, name, query, created_at FROM saved_searches ORDER BY id")?;
        let rows = stmt.query_map([], |row| {
            Ok(SavedSearch {
                id: row.get(0)?,
                name: row.get(1)?,
                query: row.get(2)?,
                created_at: row.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn add_saved_search(&self, name: &str, query: &str) -> Result<SavedSearch, StoreError> {
        let now = now_unix();
        let id = self.conn.query_row(
            "INSERT INTO saved_searches (name, query, created_at) VALUES (?1, ?2, ?3) RETURNING id",
            params![name.trim(), query.trim(), now],
            |row| row.get(0),
        )?;
        Ok(SavedSearch {
            id,
            name: name.trim().to_string(),
            query: query.trim().to_string(),
            created_at: now,
        })
    }

    pub fn delete_saved_search(&self, id: i64) -> Result<bool, StoreError> {
        Ok(self
            .conn
            .execute("DELETE FROM saved_searches WHERE id = ?1", [id])?
            > 0)
    }

    // -----------------------------------------------------------------------
    // Settings
    // -----------------------------------------------------------------------

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) \
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>, StoreError> {
        Ok(self
            .conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()?)
    }

    // -----------------------------------------------------------------------
    // Attachments
    // -----------------------------------------------------------------------

    /// Record an attachment row (deduplicated per message by digest + name).
    pub fn add_attachment(&self, attachment: &NewAttachment) -> Result<Attachment, StoreError> {
        let id: i64 = self.conn.query_row(
            "INSERT INTO attachments (message_id, filename, content_type, size_bytes, sha256, \
             content_id, is_inline) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) \
             ON CONFLICT(message_id, sha256, filename) DO UPDATE SET \
               content_type = excluded.content_type, content_id = excluded.content_id, \
               is_inline = excluded.is_inline \
             RETURNING id",
            params![
                attachment.message_id,
                attachment.filename,
                attachment.content_type,
                attachment.size as i64,
                attachment.sha256,
                attachment.content_id,
                attachment.is_inline,
            ],
            |row| row.get(0),
        )?;
        Ok(Attachment {
            id,
            message_id: attachment.message_id,
            filename: attachment.filename.clone(),
            content_type: attachment.content_type.clone(),
            size: attachment.size,
            sha256: attachment.sha256.clone(),
            content_id: attachment.content_id.clone(),
            is_inline: attachment.is_inline,
        })
    }

    pub fn list_attachments(&self, message_id: i64) -> Result<Vec<Attachment>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, message_id, filename, content_type, size_bytes, sha256, content_id, \
             is_inline FROM attachments WHERE message_id = ?1 ORDER BY id",
        )?;
        let rows = stmt.query_map([message_id], map_attachment)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Every digest currently referenced by an attachment row (for orphan
    /// pruning of the blob directory).
    pub fn referenced_blob_digests(&self) -> Result<Vec<String>, StoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT DISTINCT sha256 FROM attachments")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }
}

fn to_json_columns(addrs: &[String]) -> String {
    // Plain comma-separated text is enough for FTS matching.
    addrs.join(", ")
}

fn upsert_fts_row(
    conn: &Connection,
    message_id: i64,
    subject: &str,
    from_text: &str,
    to_text: &str,
) -> Result<(), StoreError> {
    // FTS5 virtual tables do not accept UPSERT, so replace the row; the body
    // text already stored (if any) is carried over.
    conn.execute("DELETE FROM messages_fts WHERE rowid = ?1", [message_id])?;
    conn.execute(
        "INSERT INTO messages_fts (rowid, subject, from_text, to_text, body_text) \
         VALUES (?1, ?2, ?3, ?4, COALESCE((SELECT text_plain FROM message_bodies \
         WHERE message_id = ?1), ''))",
        params![message_id, subject, from_text, to_text],
    )?;
    Ok(())
}
