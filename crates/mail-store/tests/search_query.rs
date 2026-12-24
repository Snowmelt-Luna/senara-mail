//! Structured search syntax (`from:`, `to:`, `subject:`, `has:`, `is:`,
//! `since:`, `before:`) and unread-count aggregation.

use mail_store::{Message, NewAccount, NewFolder, NewMessage, SearchScope, Store, TlsSetting};

const DEC_20: i64 = 1_797_724_800;
const DEC_23: i64 = 1_797_984_000;
const DEC_24: i64 = 1_798_070_400;

fn account() -> NewAccount {
    NewAccount {
        email: "lin@senara.example".into(),
        display_name: "陈琳".into(),
        provider: "generic".into(),
        imap_host: "imap.senara.example".into(),
        imap_port: 993,
        imap_tls: TlsSetting::Implicit,
        smtp_host: "smtp.senara.example".into(),
        smtp_port: 465,
        smtp_tls: TlsSetting::Implicit,
        username: "lin@senara.example".into(),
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

#[allow(clippy::too_many_arguments)]
fn message(
    folder_id: i64,
    uid: u32,
    subject: &str,
    from_name: &str,
    from_addr: &str,
    to_addrs: &[&str],
    date_ts: i64,
    has_attachments: bool,
    is_read: bool,
    is_starred: bool,
) -> NewMessage {
    NewMessage {
        folder_id,
        uid,
        message_id: Some(format!("m{uid}@example.com")),
        in_reply_to: None,
        references: None,
        subject: subject.into(),
        from_name: from_name.into(),
        from_addr: from_addr.into(),
        to_addrs: to_addrs.iter().map(|value| value.to_string()).collect(),
        cc_addrs: Vec::new(),
        date_ts,
        internal_date: date_ts,
        size: 1024,
        snippet: "snippet".into(),
        has_attachments,
        is_read,
        is_starred,
        is_answered: false,
        is_draft: false,
        flags: if is_read {
            vec!["\\Seen".into()]
        } else {
            Vec::new()
        },
    }
}

fn subjects(messages: &[Message]) -> Vec<&str> {
    messages.iter().map(|m| m.subject.as_str()).collect()
}

fn seeded_store() -> Store {
    let mut store = Store::open_in_memory().unwrap();
    let acc = store.upsert_account(&account()).unwrap();
    let inbox = store
        .upsert_folder(&folder(acc.id, "INBOX", Some("inbox")))
        .unwrap();
    let spam = store
        .upsert_folder(&folder(acc.id, "垃圾邮件", Some("spam")))
        .unwrap();
    let trash = store
        .upsert_folder(&folder(acc.id, "已删除", Some("trash")))
        .unwrap();
    let drafts = store
        .upsert_folder(&folder(acc.id, "草稿箱", Some("drafts")))
        .unwrap();
    let custom = store
        .upsert_folder(&folder(acc.id, "Projects", None))
        .unwrap();

    store
        .insert_messages(&[
            message(
                inbox.id,
                1,
                "Q4 季度复盘",
                "陈启明",
                "qiming@senara.example",
                &["lin@senara.example"],
                DEC_20,
                true,
                false,
                true,
            ),
            message(
                inbox.id,
                2,
                "合同修订稿",
                "林知夏",
                "zhixia@partner.example",
                &["lin@senara.example", "bob@partner.example"],
                DEC_23,
                false,
                true,
                false,
            ),
            message(
                inbox.id,
                3,
                "Quarterly report",
                "Maya Patel",
                "maya@northwind.example",
                &["lin@senara.example"],
                DEC_24,
                false,
                false,
                false,
            ),
            message(
                spam.id,
                1,
                "促销",
                "广告",
                "ads@spam.example",
                &["lin@senara.example"],
                DEC_24,
                false,
                false,
                false,
            ),
            message(
                trash.id,
                1,
                "旧邮件",
                "某人",
                "old@example.com",
                &["lin@senara.example"],
                DEC_24,
                false,
                false,
                false,
            ),
            message(
                drafts.id,
                1,
                "草稿",
                "陈琳",
                "lin@senara.example",
                &[],
                DEC_24,
                false,
                false,
                false,
            ),
            message(
                custom.id,
                1,
                "项目周报",
                "同事",
                "pm@senara.example",
                &["lin@senara.example"],
                DEC_24,
                false,
                false,
                false,
            ),
        ])
        .unwrap();
    store
}

#[test]
fn structured_filters_narrow_the_result_set() {
    let store = seeded_store();

    let run = |query: &str| -> Vec<String> {
        store
            .search_messages(SearchScope::All, query, 100)
            .unwrap()
            .into_iter()
            .map(|m| m.subject)
            .collect()
    };

    assert_eq!(run("from:zhixia"), vec!["合同修订稿"]);
    assert_eq!(run("from:陈启明"), vec!["Q4 季度复盘"]);
    assert_eq!(run("to:bob@partner"), vec!["合同修订稿"]);
    assert_eq!(run("subject:季度"), vec!["Q4 季度复盘"]);
    assert_eq!(
        run("subject:\"Quarterly report\""),
        vec!["Quarterly report"]
    );
    assert_eq!(run("has:attachments"), vec!["Q4 季度复盘"]);
    assert_eq!(run("is:starred"), vec!["Q4 季度复盘"]);
    assert_eq!(run("is:read from:zhixia"), vec!["合同修订稿"]);

    // `is:unread` also matches the spam / trash / drafts rows: search is not
    // filtered by folder role, only scoped by account/folder.
    let unread = run("is:unread");
    assert!(unread.contains(&"Q4 季度复盘".to_string()));
    assert!(unread.contains(&"Quarterly report".to_string()));
    assert!(!unread.contains(&"合同修订稿".to_string()));

    assert_eq!(run("since:2026-12-23 subject:修订稿"), vec!["合同修订稿"]);
    let before = store
        .search_messages(SearchScope::Folder(1), "before:2026-12-23", 100)
        .unwrap();
    assert_eq!(subjects(&before), vec!["Q4 季度复盘"]);

    // Filters compose with free-text terms.
    assert_eq!(run("季度 has:attachments"), vec!["Q4 季度复盘"]);
    assert_eq!(run("subject:季度 is:unread"), vec!["Q4 季度复盘"]);

    // Filters that match nothing return nothing.
    assert!(run("from:nobody").is_empty());
}

#[test]
fn filter_values_are_escaped_against_like_and_sql_injection() {
    let store = seeded_store();
    let results = store
        .search_messages(SearchScope::All, "from:%' OR 1=1 --", 100)
        .unwrap();
    assert!(results.is_empty());
    let wildcard = store
        .search_messages(SearchScope::All, "subject:%", 100)
        .unwrap();
    assert!(
        wildcard.is_empty(),
        "a bare % in a filter must match literally"
    );
    let short = store
        .search_messages(SearchScope::All, "from:季度", 100)
        .unwrap();
    assert!(short.is_empty());
}

#[test]
fn unread_counts_exclude_spam_trash_and_drafts() {
    let store = seeded_store();
    let counts = store.unread_counts().unwrap();
    let inbox = counts.iter().find(|row| row.folder_id == 1).unwrap();
    assert_eq!(inbox.unread, 2, "inbox has two unread messages");
    let custom = counts
        .iter()
        .find(|row| row.folder_id == 5)
        .expect("custom folder is counted");
    assert_eq!(custom.unread, 1);
    assert_eq!(
        counts.len(),
        2,
        "spam/trash/drafts are not counted: {counts:?}"
    );
    let total: u32 = counts.iter().map(|row| row.unread).sum();
    assert_eq!(total, 3);
}
