//! Tests for the `SyncSink` adapter and `save_parsed_body` (bodies +
//! content-addressed attachments).

use mail_core::mime::{ParsedHeader, parse_message};
use mail_core::sync::{SyncSink, SyncedHeader};
use mail_store::{NewAccount, NewFolder, NewMessage, SearchScope, Store, TlsSetting, blob_path};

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

fn folder(account_id: i64) -> NewFolder {
    NewFolder {
        account_id,
        name: "INBOX".into(),
        raw_name: "INBOX".into(),
        delimiter: Some("/".into()),
        role: Some("inbox".into()),
        selectable: true,
    }
}

fn header(uid: u32, subject: &str, flags: &[&str], date_ts: i64) -> SyncedHeader {
    SyncedHeader {
        uid,
        flags: flags.iter().map(|flag| flag.to_string()).collect(),
        size: 2048,
        internal_date_ts: 1_797_991_200,
        header: ParsedHeader {
            subject: subject.into(),
            from_name: "Sender".into(),
            from_addr: format!("sender{uid}@example.com"),
            to_addrs: vec!["bob@example.com".into()],
            cc_addrs: Vec::new(),
            date_ts,
            message_id: Some(format!("m{uid}@example.com")),
            in_reply_to: None,
            references: None,
        },
    }
}

fn multipart_message() -> Vec<u8> {
    concat!(
        "From: Alice <alice@example.com>\r\n",
        "To: Bob <bob@example.com>\r\n",
        "Subject: Multipart test\r\n",
        "Date: Wed, 23 Dec 2026 10:00:00 +0800\r\n",
        "Message-ID: <multi@example.com>\r\n",
        "MIME-Version: 1.0\r\n",
        "Content-Type: multipart/mixed; boundary=\"outer\"\r\n",
        "\r\n",
        "--outer\r\n",
        "Content-Type: multipart/related; boundary=\"rel\"\r\n",
        "\r\n",
        "--rel\r\n",
        "Content-Type: multipart/alternative; boundary=\"alt\"\r\n",
        "\r\n",
        "--alt\r\n",
        "Content-Type: text/plain; charset=utf-8\r\n",
        "\r\n",
        "Hello plain body 季度回顾\r\n",
        "--alt\r\n",
        "Content-Type: text/html; charset=utf-8\r\n",
        "\r\n",
        "<html><body><p>Hello <b>HTML</b> body</p><script>evil()</script></body></html>\r\n",
        "--alt--\r\n",
        "--rel\r\n",
        "Content-Type: image/png\r\n",
        "Content-ID: <logo@x>\r\n",
        "Content-Disposition: inline\r\n",
        "Content-Transfer-Encoding: base64\r\n",
        "\r\n",
        "iVBORw0KGgo=\r\n",
        "--rel--\r\n",
        "--outer\r\n",
        "Content-Type: application/pdf; name=\"report.pdf\"\r\n",
        "Content-Disposition: attachment; filename=\"report.pdf\"\r\n",
        "Content-Transfer-Encoding: base64\r\n",
        "\r\n",
        "JVBERi0xLjQ=\r\n",
        "--outer--\r\n",
    )
    .as_bytes()
    .to_vec()
}

#[test]
fn store_implements_sync_sink_and_persists_batches() {
    let mut store = Store::open_in_memory().unwrap();
    let acc = store.upsert_account(&account()).unwrap();
    let inbox = store.upsert_folder(&folder(acc.id)).unwrap();

    let batch = vec![
        header(1, "First quarterly", &["\\Seen"], 1_700_000_001),
        header(
            2,
            "Second flagged",
            &["\\Flagged", "\\Answered"],
            1_700_000_002,
        ),
        // No Date header at all: the sink falls back to INTERNALDATE.
        header(3, "Undated", &[], 0),
    ];
    let stored = SyncSink::apply_batch(&mut store, inbox.id, &batch).unwrap();
    assert_eq!(stored, 3);

    let listed = store.list_messages(inbox.id, 10, 0).unwrap();
    assert_eq!(listed.len(), 3);
    let first = listed.iter().find(|m| m.uid == 1).unwrap();
    assert!(first.is_read && !first.is_starred && !first.is_answered);
    let second = listed.iter().find(|m| m.uid == 2).unwrap();
    assert!(second.is_starred && second.is_answered && !second.is_read);
    assert_eq!(
        second.flags,
        vec!["\\Flagged".to_string(), "\\Answered".to_string()]
    );
    let undated = listed.iter().find(|m| m.uid == 3).unwrap();
    assert_eq!(undated.date_ts, 1_797_991_200, "falls back to INTERNALDATE");
    // INTERNALDATE (2026-12-23) is newer than the synthetic 2023 dates, so the
    // undated message sorts first, then uid 2, then uid 1.
    let order: Vec<u32> = listed.iter().map(|m| m.uid).collect();
    assert_eq!(order, vec![3, 2, 1], "newest date_ts first");

    // FTS index was populated by insert_messages.
    assert_eq!(
        store
            .search_messages(SearchScope::All, "quarterly", 10)
            .unwrap()
            .len(),
        1
    );

    // Cursor persists through the sink.
    SyncSink::set_cursor(&mut store, inbox.id, Some(77), 3).unwrap();
    let refreshed = store.get_folder(inbox.id).unwrap().unwrap();
    assert_eq!(refreshed.uid_validity, Some(77));
    assert_eq!(refreshed.last_synced_uid, 3);

    // UIDVALIDITY reset wipes messages and cursor through the sink.
    SyncSink::reset_folder(&mut store, inbox.id).unwrap();
    assert!(store.list_messages(inbox.id, 10, 0).unwrap().is_empty());
    assert_eq!(
        store.get_folder(inbox.id).unwrap().unwrap().last_synced_uid,
        0
    );
    let fts: i64 = store
        .conn()
        .query_row("SELECT COUNT(*) FROM messages_fts", [], |row| row.get(0))
        .unwrap();
    assert_eq!(fts, 0);

    // Re-syncing after the reset inserts fresh rows.
    let stored = SyncSink::apply_batch(
        &mut store,
        inbox.id,
        &[header(9, "After reset", &[], 1_700_000_009)],
    )
    .unwrap();
    assert_eq!(stored, 1);
    assert_eq!(store.list_messages(inbox.id, 10, 0).unwrap().len(), 1);
}

#[test]
fn save_parsed_body_stores_clean_html_searchable_text_and_attachment_blobs() {
    let dir = tempfile::tempdir().unwrap();
    let blob_dir = dir.path().join("blobs");
    let mut store = Store::open_in_memory().unwrap();
    let acc = store.upsert_account(&account()).unwrap();
    let inbox = store.upsert_folder(&folder(acc.id)).unwrap();
    let ids = store
        .insert_messages(&[NewMessage {
            folder_id: inbox.id,
            uid: 1,
            message_id: Some("multi@example.com".into()),
            in_reply_to: None,
            references: None,
            subject: "Multipart test".into(),
            from_name: "Alice".into(),
            from_addr: "alice@example.com".into(),
            to_addrs: vec!["bob@example.com".into()],
            cc_addrs: Vec::new(),
            date_ts: 1_700_000_000,
            internal_date: 1_700_000_000,
            size: 1024,
            snippet: String::new(),
            has_attachments: false,
            is_read: false,
            is_starred: false,
            is_answered: false,
            is_draft: false,
            flags: Vec::new(),
        }])
        .unwrap();
    let message_id = ids[0];

    let raw = multipart_message();
    let parsed = parse_message(&raw);
    assert_eq!(parsed.attachments.len(), 2);

    let recorded = store
        .save_parsed_body(message_id, &parsed, &blob_dir)
        .unwrap();
    assert_eq!(recorded, 2);

    // Body: plain text, raw HTML (untrusted) and sanitized HTML.
    let body = store.get_body(message_id).unwrap().unwrap();
    assert_eq!(
        body.text_plain.as_deref().map(str::trim),
        Some("Hello plain body 季度回顾")
    );
    let raw_html = body.html_raw.unwrap();
    assert!(raw_html.contains("<script>evil()</script>"));
    let clean_html = body.html_clean.unwrap();
    assert!(clean_html.contains("<b>HTML</b>"));
    assert!(
        !clean_html.contains("script"),
        "sanitizer must strip scripts"
    );
    assert!(!clean_html.to_lowercase().contains("evil"));

    // Flags updated.
    let message = store.get_message(message_id).unwrap().unwrap();
    assert!(message.body_fetched);
    assert!(message.has_attachments);

    // Plain text indexed for search (FTS 3+ chars and LIKE fallback).
    assert_eq!(
        store
            .search_messages(SearchScope::All, "Hello plain", 10)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        store
            .search_messages(SearchScope::All, "季度", 10)
            .unwrap()
            .len(),
        1
    );

    // Attachments recorded with content-addressed blobs on disk.
    let attachments = store.list_attachments(message_id).unwrap();
    assert_eq!(attachments.len(), 2);
    let image = attachments
        .iter()
        .find(|a| a.content_type == "image/png")
        .unwrap();
    assert_eq!(image.content_id.as_deref(), Some("logo@x"));
    assert!(image.is_inline);
    assert_eq!(image.size, 8);
    let blob = blob_path(&blob_dir, &image.sha256).unwrap();
    assert!(blob.exists());
    assert_eq!(
        std::fs::read(&blob).unwrap(),
        vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]
    );

    let pdf = attachments
        .iter()
        .find(|a| a.filename == "report.pdf")
        .unwrap();
    assert_eq!(pdf.content_type, "application/pdf");
    assert!(!pdf.is_inline);
    assert_eq!(
        std::fs::read(blob_path(&blob_dir, &pdf.sha256).unwrap()).unwrap(),
        b"%PDF-1.4"
    );

    // Re-fetching the same body is idempotent: no duplicate attachment rows.
    let recorded_again = store
        .save_parsed_body(message_id, &parsed, &blob_dir)
        .unwrap();
    assert_eq!(recorded_again, 2);
    assert_eq!(store.list_attachments(message_id).unwrap().len(), 2);
    assert_eq!(store.referenced_blob_digests().unwrap().len(), 2);
}

#[test]
fn save_parsed_body_for_text_only_message_leaves_attachments_empty() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open_in_memory().unwrap();
    let acc = store.upsert_account(&account()).unwrap();
    let inbox = store.upsert_folder(&folder(acc.id)).unwrap();
    let ids = store
        .insert_messages(&[{
            let mut base = NewMessage {
                folder_id: inbox.id,
                uid: 5,
                message_id: None,
                in_reply_to: None,
                references: None,
                subject: "Plain".into(),
                from_name: String::new(),
                from_addr: String::new(),
                to_addrs: Vec::new(),
                cc_addrs: Vec::new(),
                date_ts: 0,
                internal_date: 0,
                size: 0,
                snippet: String::new(),
                has_attachments: false,
                is_read: false,
                is_starred: false,
                is_answered: false,
                is_draft: false,
                flags: Vec::new(),
            };
            base.subject = "Plain".into();
            base
        }])
        .unwrap();

    let parsed = parse_message(b"Subject: Plain\r\n\r\nJust text, no HTML or attachments.");
    let recorded = store
        .save_parsed_body(ids[0], &parsed, &dir.path().join("blobs"))
        .unwrap();
    assert_eq!(recorded, 0);
    let body = store.get_body(ids[0]).unwrap().unwrap();
    assert_eq!(body.html_raw, None);
    assert_eq!(body.html_clean, None);
    assert!(body.text_plain.unwrap_or_default().contains("Just text"));
    assert!(!store.get_message(ids[0]).unwrap().unwrap().has_attachments);
}
