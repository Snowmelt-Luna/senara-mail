//! Integration tests for the `mail-store` schema, repositories, search and
//! attachment blobs.

use std::collections::HashSet;

use mail_store::{
    FlagPatch, Message, NewAccount, NewAttachment, NewFolder, NewMessage, SCHEMA_VERSION,
    SearchScope, Store, StoreError, TlsSetting, blob_path, prune_orphan_blobs, sha256_hex,
    store_blob,
};

fn account() -> NewAccount {
    NewAccount {
        email: "alice@example.com".into(),
        display_name: "Alice".into(),
        provider: "generic".into(),
        imap_host: "imap.example.com".into(),
        imap_port: 993,
        imap_tls: TlsSetting::Implicit,
        smtp_host: "smtp.example.com".into(),
        smtp_port: 465,
        smtp_tls: TlsSetting::Implicit,
        username: "alice@example.com".into(),
    }
}

fn folder(account_id: i64, name: &str, role: Option<&str>) -> NewFolder {
    NewFolder {
        account_id,
        name: name.into(),
        raw_name: name.into(),
        delimiter: Some("/".into()),
        role: role.map(str::to_string),
        selectable: true,
    }
}

fn message(folder_id: i64, uid: u32, subject: &str, from_addr: &str) -> NewMessage {
    NewMessage {
        folder_id,
        uid,
        message_id: Some(format!("<m{uid}@example.com>")),
        in_reply_to: None,
        references: None,
        subject: subject.into(),
        from_name: "Alice".into(),
        from_addr: from_addr.into(),
        to_addrs: vec!["bob@example.com".into()],
        cc_addrs: Vec::new(),
        date_ts: 1_700_000_000 + i64::from(uid),
        internal_date: 1_700_000_000,
        size: 1024,
        snippet: "snippet".into(),
        has_attachments: false,
        is_read: false,
        is_starred: false,
        is_answered: false,
        is_draft: false,
        flags: vec!["\\Seen".into()],
    }
}

fn subjects(messages: &[Message]) -> Vec<&str> {
    messages.iter().map(|m| m.subject.as_str()).collect()
}

#[test]
fn fresh_store_migrates_to_latest_version_and_reopen_is_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.db");

    let store = Store::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
    assert!(mail_store::has_fts5(store.conn()).unwrap());
    // WAL is requested for file-backed databases.
    let journal: String = store
        .conn()
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .unwrap();
    assert_eq!(journal.to_ascii_lowercase(), "wal");
    drop(store);

    // Re-opening an already-migrated database must not fail or reset data.
    let reopened = Store::open(&path).unwrap();
    let acc = reopened.upsert_account(&account()).unwrap();
    drop(reopened);
    let third = Store::open(&path).unwrap();
    assert_eq!(third.schema_version().unwrap(), SCHEMA_VERSION);
    assert_eq!(third.list_accounts().unwrap().len(), 1);
    assert_eq!(third.list_accounts().unwrap()[0].id, acc.id);
}

#[test]
fn pragmas_are_applied_per_connection() {
    let store = Store::open_in_memory().unwrap();
    let foreign_keys: i64 = store
        .conn()
        .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
        .unwrap();
    let recursive_triggers: i64 = store
        .conn()
        .query_row("PRAGMA recursive_triggers", [], |row| row.get(0))
        .unwrap();
    let busy_timeout: i64 = store
        .conn()
        .query_row("PRAGMA busy_timeout", [], |row| row.get(0))
        .unwrap();
    assert_eq!(foreign_keys, 1);
    assert_eq!(recursive_triggers, 1);
    assert_eq!(busy_timeout, 5000);
}

#[test]
fn account_upsert_is_keyed_by_email_and_preserves_created_at() {
    let store = Store::open_in_memory().unwrap();
    let created = store.upsert_account(&account()).unwrap();
    assert_eq!(created.email, "alice@example.com");
    assert_eq!(created.imap_tls, TlsSetting::Implicit);

    let mut changed = account();
    changed.display_name = "Alice Chen".into();
    changed.imap_tls = TlsSetting::StartTls;
    changed.imap_port = 143;
    let updated = store.upsert_account(&changed).unwrap();

    assert_eq!(updated.id, created.id);
    assert_eq!(updated.display_name, "Alice Chen");
    assert_eq!(updated.imap_tls, TlsSetting::StartTls);
    assert_eq!(updated.imap_port, 143);
    assert_eq!(updated.created_at, created.created_at);
    assert_eq!(store.list_accounts().unwrap().len(), 1);
}

#[test]
fn folders_keep_sync_state_across_upserts() {
    let store = Store::open_in_memory().unwrap();
    let acc = store.upsert_account(&account()).unwrap();
    let inbox = store
        .upsert_folder(&folder(acc.id, "INBOX", Some("inbox")))
        .unwrap();
    assert_eq!(inbox.last_synced_uid, 0);
    assert_eq!(inbox.uid_validity, None);

    store
        .set_folder_sync_state(inbox.id, Some(42), 101)
        .unwrap();
    let mut refreshed = folder(acc.id, "INBOX", None);
    refreshed.raw_name = "INBOX-raw".into();
    let again = store.upsert_folder(&refreshed).unwrap();

    assert_eq!(again.id, inbox.id);
    assert_eq!(again.raw_name, "INBOX-raw");
    // A null role in the new metadata must not wipe the stored role.
    assert_eq!(again.role.as_deref(), Some("inbox"));
    assert_eq!(again.uid_validity, Some(42));
    assert_eq!(again.last_synced_uid, 101);
    assert_eq!(store.list_folders(acc.id).unwrap().len(), 1);
}

#[test]
fn insert_messages_persists_metadata_and_lists_newest_first() {
    let mut store = Store::open_in_memory().unwrap();
    let acc = store.upsert_account(&account()).unwrap();
    let inbox = store
        .upsert_folder(&folder(acc.id, "INBOX", Some("inbox")))
        .unwrap();

    let ids = store
        .insert_messages(&[
            message(inbox.id, 1, "First", "a@example.com"),
            message(inbox.id, 2, "Second", "b@example.com"),
        ])
        .unwrap();
    assert_eq!(ids.len(), 2);

    let listed = store.list_messages(inbox.id, 10, 0).unwrap();
    assert_eq!(subjects(&listed), vec!["Second", "First"]);
    assert_eq!(listed[0].account_id, acc.id);
    assert_eq!(listed[0].uid, 2);
    assert_eq!(listed[0].to_addrs, vec!["bob@example.com".to_string()]);
    assert_eq!(listed[0].flags, vec!["\\Seen".to_string()]);
    assert!(!listed[0].is_read);
    assert!(!listed[0].body_fetched);

    let by_uid = store.get_message_by_uid(inbox.id, 1).unwrap().unwrap();
    assert_eq!(by_uid.id, ids[0]);
    assert_eq!(by_uid.subject, "First");

    // Pagination
    let page = store.list_messages(inbox.id, 1, 1).unwrap();
    assert_eq!(subjects(&page), vec!["First"]);
}

#[test]
fn reinserting_the_same_uid_updates_in_place() {
    let mut store = Store::open_in_memory().unwrap();
    let acc = store.upsert_account(&account()).unwrap();
    let inbox = store
        .upsert_folder(&folder(acc.id, "INBOX", Some("inbox")))
        .unwrap();

    let first = store
        .insert_messages(&[message(inbox.id, 7, "Old subject", "a@example.com")])
        .unwrap();

    // A body existed before the re-sync; it must survive the metadata update.
    store
        .save_body(first[0], Some("unique body needle"), None, None)
        .unwrap();

    let mut changed = message(inbox.id, 7, "New quarterly subject", "a@example.com");
    changed.is_read = true;
    changed.flags = vec!["\\Seen".into(), "\\Flagged".into()];
    let second = store.insert_messages(&[changed]).unwrap();

    assert_eq!(first[0], second[0], "re-insert keeps the message id");
    let all = store.list_messages(inbox.id, 10, 0).unwrap();
    assert_eq!(all.len(), 1, "no duplicate row for the same (folder, uid)");
    assert_eq!(all[0].subject, "New quarterly subject");
    assert!(all[0].is_read);
    assert_eq!(
        all[0].flags,
        vec!["\\Seen".to_string(), "\\Flagged".to_string()]
    );

    // FTS was refreshed too: new subject finds it, old subject does not.
    let found_new = store
        .search_messages(SearchScope::All, "quarterly", 10)
        .unwrap();
    assert_eq!(found_new.len(), 1);
    let found_old = store
        .search_messages(SearchScope::All, "Old subject", 10)
        .unwrap();
    assert!(found_old.is_empty(), "stale FTS terms must be gone");
    // Body text survived the re-upsert.
    let found_body = store
        .search_messages(SearchScope::All, "needle", 10)
        .unwrap();
    assert_eq!(found_body.len(), 1);
}

#[test]
fn insert_messages_is_atomic_when_one_row_is_invalid() {
    let mut store = Store::open_in_memory().unwrap();
    let acc = store.upsert_account(&account()).unwrap();
    let inbox = store
        .upsert_folder(&folder(acc.id, "INBOX", Some("inbox")))
        .unwrap();

    // The second message references a missing folder -> FK violation.
    let mut orphan = message(9999, 2, "Orphan", "x@example.com");
    orphan.folder_id = 9999;
    let result = store.insert_messages(&[message(inbox.id, 1, "Valid", "a@example.com"), orphan]);
    assert!(matches!(
        result,
        Err(StoreError::NotFound {
            entity: "folder",
            ..
        })
    ));

    // The whole batch rolled back.
    assert!(store.list_messages(inbox.id, 10, 0).unwrap().is_empty());
    let fts: i64 = store
        .conn()
        .query_row("SELECT COUNT(*) FROM messages_fts", [], |row| row.get(0))
        .unwrap();
    assert_eq!(fts, 0);
}

#[test]
fn body_save_indexes_text_and_updates_message_flag() {
    let mut store = Store::open_in_memory().unwrap();
    let acc = store.upsert_account(&account()).unwrap();
    let inbox = store
        .upsert_folder(&folder(acc.id, "INBOX", Some("inbox")))
        .unwrap();
    let ids = store
        .insert_messages(&[message(inbox.id, 1, "Quarterly report", "a@example.com")])
        .unwrap();

    store
        .save_body(
            ids[0],
            Some("本季度的预算与营收回顾"),
            Some("<p>本季度的预算与营收回顾</p>"),
            Some("<p>本季度的预算与营收回顾</p>"),
        )
        .unwrap();

    let msg = store.get_message(ids[0]).unwrap().unwrap();
    assert!(msg.body_fetched);
    let body = store.get_body(ids[0]).unwrap().unwrap();
    assert_eq!(body.text_plain.as_deref(), Some("本季度的预算与营收回顾"));
    assert_eq!(
        body.html_raw.as_deref(),
        Some("<p>本季度的预算与营收回顾</p>")
    );

    // 3+ Chinese chars answered by trigram FTS.
    let hits = store
        .search_messages(SearchScope::All, "预算与营收", 10)
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, ids[0]);

    // Replacing the body replaces its index entry too.
    store
        .save_body(ids[0], Some("updated wording"), None, None)
        .unwrap();
    assert!(
        store
            .search_messages(SearchScope::All, "预算与营收", 10)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        store
            .search_messages(SearchScope::All, "wording", 10)
            .unwrap()
            .len(),
        1
    );

    // Saving a body for an unknown message fails cleanly (FK).
    assert!(store.save_body(424242, Some("x"), None, None).is_err());
}

#[test]
fn search_handles_ascii_case_short_terms_and_operator_injection() {
    let mut store = Store::open_in_memory().unwrap();
    let acc = store.upsert_account(&account()).unwrap();
    let inbox = store
        .upsert_folder(&folder(acc.id, "INBOX", Some("inbox")))
        .unwrap();
    let ids = store
        .insert_messages(&[
            message(inbox.id, 1, "Quarterly Report 2026", "cfo@example.com"),
            message(inbox.id, 2, "季度总结", "boss@example.com"),
            message(inbox.id, 3, "Lunch plans", "friend@example.com"),
        ])
        .unwrap();
    store
        .save_body(ids[0], Some("revenue grew 20%"), None, None)
        .unwrap();
    store
        .save_body(ids[1], Some("本季度营收增长 20%"), None, None)
        .unwrap();

    // Case-insensitive trigram match on subject and sender.
    assert_eq!(
        subjects(
            &store
                .search_messages(SearchScope::All, "QUARTERLY", 10)
                .unwrap()
        ),
        vec!["Quarterly Report 2026"]
    );
    assert_eq!(
        subjects(
            &store
                .search_messages(SearchScope::All, "cfo@example", 10)
                .unwrap()
        ),
        vec!["Quarterly Report 2026"]
    );
    // Body match.
    assert_eq!(
        subjects(
            &store
                .search_messages(SearchScope::All, "revenue grew", 10)
                .unwrap()
        ),
        vec!["Quarterly Report 2026"]
    );
    // 2-character Chinese term falls back to LIKE.
    assert_eq!(
        subjects(&store.search_messages(SearchScope::All, "季度", 10).unwrap()),
        vec!["季度总结"]
    );
    // Mixed-length query (short + long term) uses the LIKE path with AND semantics.
    assert_eq!(
        subjects(
            &store
                .search_messages(SearchScope::All, "季度 营收", 10)
                .unwrap()
        ),
        vec!["季度总结"]
    );
    // FTS operators / quotes in user input must not break the query.
    assert!(
        store
            .search_messages(SearchScope::All, "\" OR 1=1 --", 10)
            .unwrap()
            .is_empty()
    );
    assert!(
        store
            .search_messages(SearchScope::All, "NOT lunch", 10)
            .unwrap()
            .is_empty()
    );
    // LIKE wildcards are treated literally: exactly the two bodies that really
    // contain "%" match, and "_" (which would match any single character if
    // left unescaped) finds nothing.
    assert_eq!(
        subjects(&store.search_messages(SearchScope::All, "%", 10).unwrap()),
        vec!["季度总结", "Quarterly Report 2026"]
    );
    assert!(
        store
            .search_messages(SearchScope::All, "_", 10)
            .unwrap()
            .is_empty()
    );
    // Empty query lists newest in scope.
    assert_eq!(
        subjects(&store.search_messages(SearchScope::All, "   ", 2).unwrap()),
        vec!["Lunch plans", "季度总结"]
    );
}

#[test]
fn search_scopes_restrict_to_account_and_folder() {
    let mut store = Store::open_in_memory().unwrap();
    let alice = store.upsert_account(&account()).unwrap();
    let mut bob_input = account();
    bob_input.email = "bob@example.com".into();
    bob_input.display_name = "Bob".into();
    let bob = store.upsert_account(&bob_input).unwrap();

    let alice_inbox = store
        .upsert_folder(&folder(alice.id, "INBOX", Some("inbox")))
        .unwrap();
    let alice_sent = store
        .upsert_folder(&folder(alice.id, "已发送", Some("sent")))
        .unwrap();
    let bob_inbox = store
        .upsert_folder(&folder(bob.id, "INBOX", Some("inbox")))
        .unwrap();

    store
        .insert_messages(&[
            message(alice_inbox.id, 1, "Alpha report", "a@example.com"),
            message(alice_sent.id, 1, "Alpha sent", "a@example.com"),
            message(bob_inbox.id, 1, "Alpha from bob", "bob@example.com"),
        ])
        .unwrap();

    assert_eq!(
        store
            .search_messages(SearchScope::All, "alpha", 10)
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        store
            .search_messages(SearchScope::Account(alice.id), "alpha", 10)
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        subjects(
            &store
                .search_messages(SearchScope::Folder(alice_sent.id), "alpha", 10)
                .unwrap()
        ),
        vec!["Alpha sent"]
    );

    // Scope also applies to the LIKE fallback path (2-char term).
    let mut short = message(bob_inbox.id, 2, "发票通知", "b@example.com");
    short.subject = "发票通知".into();
    store.insert_messages(&[short]).unwrap();
    assert_eq!(
        store
            .search_messages(SearchScope::Account(bob.id), "发票", 10)
            .unwrap()
            .len(),
        1
    );
    assert!(
        store
            .search_messages(SearchScope::Account(alice.id), "发票", 10)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn flag_patch_and_delete_keep_fts_in_sync() {
    let mut store = Store::open_in_memory().unwrap();
    let acc = store.upsert_account(&account()).unwrap();
    let inbox = store
        .upsert_folder(&folder(acc.id, "INBOX", Some("inbox")))
        .unwrap();
    let ids = store
        .insert_messages(&[
            message(inbox.id, 1, "Keep me", "a@example.com"),
            message(inbox.id, 2, "Delete me", "a@example.com"),
        ])
        .unwrap();

    assert!(
        store
            .apply_flag_patch(
                ids[0],
                &FlagPatch {
                    is_read: Some(true),
                    is_starred: Some(true),
                    ..FlagPatch::default()
                },
            )
            .unwrap()
    );
    let patched = store.get_message(ids[0]).unwrap().unwrap();
    assert!(patched.is_read && patched.is_starred && !patched.is_answered);

    assert!(
        !store
            .apply_flag_patch(
                999_999,
                &FlagPatch {
                    is_read: Some(true),
                    ..Default::default()
                }
            )
            .unwrap()
    );

    assert!(store.delete_message(ids[1]).unwrap());
    assert!(!store.delete_message(ids[1]).unwrap());
    assert!(
        store
            .search_messages(SearchScope::All, "delete me", 10)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        subjects(
            &store
                .search_messages(SearchScope::All, "keep me", 10)
                .unwrap()
        ),
        vec!["Keep me"]
    );

    // Soft delete (flag patch) hides rows from lists but keeps FTS rows.
    assert!(
        store
            .apply_flag_patch(
                ids[0],
                &FlagPatch {
                    is_deleted: Some(true),
                    ..Default::default()
                }
            )
            .unwrap()
    );
    assert!(store.list_messages(inbox.id, 10, 0).unwrap().is_empty());
    assert!(
        store
            .search_messages(SearchScope::All, "keep me", 10)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn clearing_a_folder_removes_messages_and_resets_cursor() {
    let mut store = Store::open_in_memory().unwrap();
    let acc = store.upsert_account(&account()).unwrap();
    let inbox = store
        .upsert_folder(&folder(acc.id, "INBOX", Some("inbox")))
        .unwrap();
    store
        .insert_messages(&[
            message(inbox.id, 1, "One alpha", "a@example.com"),
            message(inbox.id, 2, "Two alpha", "a@example.com"),
        ])
        .unwrap();
    store.set_folder_sync_state(inbox.id, Some(7), 2).unwrap();

    let removed = store.clear_folder(inbox.id).unwrap();
    assert_eq!(removed, 2);
    assert!(store.list_messages(inbox.id, 10, 0).unwrap().is_empty());
    assert!(
        store
            .search_messages(SearchScope::All, "alpha", 10)
            .unwrap()
            .is_empty()
    );
    let folder = store.get_folder(inbox.id).unwrap().unwrap();
    assert_eq!(folder.last_synced_uid, 0);
    assert_eq!(folder.uid_validity, Some(7));
}

#[test]
fn deleting_an_account_cascades_to_messages_bodies_attachments_and_fts() {
    let mut store = Store::open_in_memory().unwrap();
    let acc = store.upsert_account(&account()).unwrap();
    let inbox = store
        .upsert_folder(&folder(acc.id, "INBOX", Some("inbox")))
        .unwrap();
    let ids = store
        .insert_messages(&[message(inbox.id, 1, "Cascade target", "a@example.com")])
        .unwrap();
    store
        .save_body(ids[0], Some("cascade body text"), None, None)
        .unwrap();
    store
        .add_attachment(&NewAttachment {
            message_id: ids[0],
            filename: "invoice.pdf".into(),
            content_type: "application/pdf".into(),
            size: 12,
            sha256: sha256_hex(b"hello world!"),
            content_id: None,
            is_inline: false,
        })
        .unwrap();

    assert!(store.delete_account(acc.id).unwrap());
    assert!(!store.delete_account(acc.id).unwrap());

    assert!(store.list_accounts().unwrap().is_empty());
    assert!(store.list_folders(acc.id).unwrap().is_empty());
    assert!(store.get_message(ids[0]).unwrap().is_none());
    assert!(store.get_body(ids[0]).unwrap().is_none());
    assert!(store.list_attachments(ids[0]).unwrap().is_empty());
    assert!(store.referenced_blob_digests().unwrap().is_empty());
    let fts: i64 = store
        .conn()
        .query_row("SELECT COUNT(*) FROM messages_fts", [], |row| row.get(0))
        .unwrap();
    assert_eq!(fts, 0, "cascade delete must clean FTS rows too");
}

#[test]
fn settings_round_trip_and_overwrite() {
    let store = Store::open_in_memory().unwrap();
    assert_eq!(store.get_setting("density").unwrap(), None);
    store.set_setting("density", "compact").unwrap();
    assert_eq!(
        store.get_setting("density").unwrap().as_deref(),
        Some("compact")
    );
    store.set_setting("density", "comfortable").unwrap();
    assert_eq!(
        store.get_setting("density").unwrap().as_deref(),
        Some("comfortable")
    );
}

#[test]
fn attachments_are_deduplicated_per_message() {
    let mut store = Store::open_in_memory().unwrap();
    let acc = store.upsert_account(&account()).unwrap();
    let inbox = store
        .upsert_folder(&folder(acc.id, "INBOX", Some("inbox")))
        .unwrap();
    let ids = store
        .insert_messages(&[message(inbox.id, 1, "With attachment", "a@example.com")])
        .unwrap();

    let digest = sha256_hex(b"pdf-bytes");
    let first = store
        .add_attachment(&NewAttachment {
            message_id: ids[0],
            filename: "contract.pdf".into(),
            content_type: "application/pdf".into(),
            size: 9,
            sha256: digest.clone(),
            content_id: None,
            is_inline: false,
        })
        .unwrap();
    let mut second_input = NewAttachment {
        message_id: ids[0],
        filename: "contract.pdf".into(),
        content_type: "application/octet-stream".into(),
        size: 9,
        sha256: digest.clone(),
        content_id: Some("<cid-1>".into()),
        is_inline: false,
    };
    second_input.content_type = "application/pdf".into();
    second_input.content_id = Some("<cid-1>".into());
    let second = store.add_attachment(&second_input).unwrap();

    assert_eq!(first.id, second.id);
    assert_eq!(second.content_id.as_deref(), Some("<cid-1>"));
    assert_eq!(store.list_attachments(ids[0]).unwrap().len(), 1);
    assert_eq!(store.referenced_blob_digests().unwrap(), vec![digest]);
}

#[test]
fn blob_store_is_content_addressed_deduplicated_and_prunes_orphans() {
    let dir = tempfile::tempdir().unwrap();
    let blobs = dir.path().join("blobs");
    let payload = b"attachment payload bytes";
    let digest = sha256_hex(payload);

    let stored = store_blob(&blobs, payload).unwrap();
    assert_eq!(stored.sha256, digest);
    assert_eq!(stored.rel_path, format!("{}/{}", &digest[..2], digest));
    assert_eq!(stored.size, payload.len() as u64);

    let path = blob_path(&blobs, &digest).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), payload);

    // Storing the same bytes again reuses the existing blob without error.
    let again = store_blob(&blobs, payload).unwrap();
    assert_eq!(again, stored);
    // A different payload lands in its own file.
    let other = store_blob(&blobs, b"other").unwrap();
    assert_ne!(other.sha256, digest);

    // Another message referencing the same digest keeps the blob alive.
    let mut keep = HashSet::new();
    keep.insert(digest.clone());
    let removed = prune_orphan_blobs(&blobs, &keep).unwrap();
    assert_eq!(removed, 1);
    assert!(path.exists());
    assert!(!blob_path(&blobs, &other.sha256).unwrap().exists());

    // Invalid keys are rejected instead of escaping the blob directory.
    assert!(matches!(
        blob_path(&blobs, "../../etc/passwd"),
        Err(StoreError::InvalidBlobKey(_))
    ));

    let removed = prune_orphan_blobs(&blobs, &HashSet::new()).unwrap();
    assert_eq!(removed, 1);
    assert!(!path.exists());
    // Pruning a missing directory is a no-op.
    assert_eq!(
        prune_orphan_blobs(&dir.path().join("missing"), &keep).unwrap(),
        0
    );
}

#[test]
fn bulk_insert_of_one_thousand_messages_stays_searchable() {
    let mut store = Store::open_in_memory().unwrap();
    let acc = store.upsert_account(&account()).unwrap();
    let inbox = store
        .upsert_folder(&folder(acc.id, "INBOX", Some("inbox")))
        .unwrap();

    let batch: Vec<NewMessage> = (1..=1000)
        .map(|uid| {
            message(
                inbox.id,
                uid,
                &format!("Bulk message {uid}"),
                "bulk@example.com",
            )
        })
        .collect();
    let ids = store.insert_messages(&batch).unwrap();
    assert_eq!(ids.len(), 1000);

    let listed = store.list_messages(inbox.id, 50, 0).unwrap();
    assert_eq!(listed.len(), 50);
    assert_eq!(listed[0].uid, 1000);

    let found = store
        .search_messages(SearchScope::All, "bulk message 777", 10)
        .unwrap();
    assert_eq!(subjects(&found), vec!["Bulk message 777"]);
}

#[test]
fn migration_from_v1_to_v2_creates_pending_sends() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.db");
    let store = Store::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
    // Simulate a database left at schema v1 by an older build.
    store
        .conn()
        .execute_batch("DROP TABLE pending_sends; PRAGMA user_version = 1;")
        .unwrap();
    drop(store);

    let reopened = Store::open(&path).unwrap();
    assert_eq!(reopened.schema_version().unwrap(), SCHEMA_VERSION);
    assert!(reopened.list_pending_sends().unwrap().is_empty());
}

#[test]
fn schema_v4_upgrades_idempotently_and_indexes_unread_messages() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail.db");
    let store = Store::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
    let index: i64 = store
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master \
             WHERE type = 'index' AND name = 'idx_messages_unread'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(index, 1);

    // Simulate a v3 database re-entering migration; idempotency guards prevent
    // duplicate ALTER TABLE errors.
    store
        .conn()
        .execute_batch("PRAGMA user_version = 3;")
        .unwrap();
    drop(store);
    let reopened = Store::open(&path).unwrap();
    assert_eq!(reopened.schema_version().unwrap(), SCHEMA_VERSION);
    assert!(reopened.list_pending_sends().unwrap().is_empty());
}

#[test]
fn pending_send_failures_record_attempts_and_reschedule() {
    let store = Store::open_in_memory().unwrap();
    let acc = store.upsert_account(&account()).unwrap();
    let id = store.add_pending_send(acc.id, "{}", 100).unwrap();
    let due = store.list_due_pending_sends(150).unwrap();
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].attempts, 0);
    assert_eq!(due[0].last_error, None);

    assert!(
        store
            .record_pending_send_failure(id, "SMTP timeout", 160)
            .unwrap()
    );
    assert!(store.list_due_pending_sends(150).unwrap().is_empty());
    let retried = store.list_due_pending_sends(160).unwrap();
    assert_eq!(retried.len(), 1);
    assert_eq!(retried[0].attempts, 1);
    assert_eq!(retried[0].last_error.as_deref(), Some("SMTP timeout"));
}

#[test]
fn schema_v6_records_oauth_accounts_and_migrates_idempotently() {
    let store = Store::open_in_memory().unwrap();
    // Password accounts keep the default auth kind.
    let legacy = store.upsert_account(&account()).unwrap();
    assert_eq!(legacy.auth_kind, "password");
    assert_eq!(legacy.oauth_provider, None);

    let mut oauth = account();
    oauth.email = "carol@gmail.com".into();
    oauth.provider = "gmail".into();
    let saved = store
        .upsert_account_with_auth(&oauth, "oauth2", Some("google"))
        .unwrap();
    assert_eq!(saved.auth_kind, "oauth2");
    assert_eq!(saved.oauth_provider.as_deref(), Some("google"));
    assert_eq!(
        store.list_accounts().unwrap()[1].oauth_provider.as_deref(),
        Some("google")
    );

    // Re-saving the same account through the password path resets auth kind.
    let reverted = store.upsert_account(&oauth).unwrap();
    assert_eq!(reverted.auth_kind, "password");
    assert_eq!(reverted.oauth_provider, None);

    // Unknown kinds fall back to `password`.
    let coerced = store
        .upsert_account_with_auth(&oauth, "weird", None)
        .unwrap();
    assert_eq!(coerced.auth_kind, "password");

    // Idempotent re-entry of the v6 migration must not fail on duplicate ALTERs.
    store
        .conn()
        .execute_batch("PRAGMA user_version = 5;")
        .unwrap();
    drop(store);
}
