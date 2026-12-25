use mail_store::{NewAccount, NewFolder, NewMessage, Store};

fn account() -> NewAccount {
    NewAccount {
        email: "alice@example.com".into(),
        display_name: "Alice".into(),
        provider: "generic".into(),
        imap_host: "imap.example.com".into(),
        imap_port: 993,
        imap_tls: mail_store::TlsSetting::Implicit,
        smtp_host: "smtp.example.com".into(),
        smtp_port: 465,
        smtp_tls: mail_store::TlsSetting::Implicit,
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

fn msg(
    folder_id: i64,
    uid: u32,
    message_id: Option<&str>,
    in_reply_to: Option<&str>,
    references: Option<&str>,
    subject: &str,
    date_ts: i64,
) -> NewMessage {
    NewMessage {
        folder_id,
        uid,
        message_id: message_id.map(str::to_string),
        in_reply_to: in_reply_to.map(str::to_string),
        references: references.map(str::to_string),
        subject: subject.into(),
        from_name: "Alice".into(),
        from_addr: "alice@example.com".into(),
        to_addrs: vec!["bob@example.com".into()],
        cc_addrs: vec![],
        date_ts,
        internal_date: date_ts,
        size: 100,
        snippet: "body".into(),
        has_attachments: false,
        is_read: false,
        is_starred: false,
        is_answered: false,
        is_draft: false,
        flags: vec![],
    }
}

#[test]
fn ancestry_links_messages_across_folders() {
    let mut store = Store::open_in_memory().unwrap();
    let acc = store.upsert_account(&account()).unwrap();
    let inbox = store
        .upsert_folder(&folder(acc.id, "INBOX", Some("inbox")))
        .unwrap();
    let sent = store
        .upsert_folder(&folder(acc.id, "Sent", Some("sent")))
        .unwrap();

    let ids = store
        .insert_messages(&[
            msg(
                inbox.id,
                1,
                Some("root@ex"),
                None,
                None,
                "Q4 议程",
                1_700_000_000,
            ),
            msg(
                sent.id,
                2,
                Some("reply@ex"),
                Some("root@ex"),
                Some("root@ex"),
                "Re: Q4 议程",
                1_700_000_600,
            ),
        ])
        .unwrap();
    assert_eq!(ids.len(), 2);
    let root = store.get_message(ids[0]).unwrap().unwrap();
    let reply = store.get_message(ids[1]).unwrap().unwrap();
    assert!(root.thread_id.is_some());
    assert_eq!(root.thread_id, reply.thread_id);

    let thread = store
        .list_thread_messages(root.thread_id.unwrap(), 50)
        .unwrap();
    assert_eq!(thread.len(), 2);
    assert_eq!(thread[0].folder_id, sent.id);
    assert_eq!(thread[1].folder_id, inbox.id);
}

#[test]
fn subject_fallback_groups_without_headers_but_respects_time_window() {
    let mut store = Store::open_in_memory().unwrap();
    let acc = store.upsert_account(&account()).unwrap();
    let inbox = store
        .upsert_folder(&folder(acc.id, "INBOX", Some("inbox")))
        .unwrap();
    let archive = store
        .upsert_folder(&folder(acc.id, "Archive", Some("archive")))
        .unwrap();
    let base = 1_700_000_000_i64;

    let ids = store
        .insert_messages(&[
            msg(inbox.id, 1, None, None, None, "回复：合同修订稿", base),
            msg(
                archive.id,
                2,
                None,
                None,
                None,
                "Re: 合同修订稿",
                base + 3600,
            ),
            msg(
                archive.id,
                3,
                None,
                None,
                None,
                "合同修订稿",
                base + 31 * 24 * 3600,
            ),
        ])
        .unwrap();
    let first = store.get_message(ids[0]).unwrap().unwrap();
    let second = store.get_message(ids[1]).unwrap().unwrap();
    let late = store.get_message(ids[2]).unwrap().unwrap();
    assert!(first.thread_id.is_some());
    assert_eq!(first.thread_id, second.thread_id);
    assert_ne!(first.thread_id, late.thread_id);
}

#[test]
fn reinserting_a_message_keeps_its_thread_id() {
    let mut store = Store::open_in_memory().unwrap();
    let acc = store.upsert_account(&account()).unwrap();
    let inbox = store
        .upsert_folder(&folder(acc.id, "INBOX", Some("inbox")))
        .unwrap();
    let ids = store
        .insert_messages(&[msg(
            inbox.id,
            1,
            Some("a@ex"),
            None,
            None,
            "主题",
            1_700_000_000,
        )])
        .unwrap();
    let first = store.get_message(ids[0]).unwrap().unwrap().thread_id;
    let again = store
        .insert_messages(&[msg(
            inbox.id,
            1,
            Some("a@ex"),
            None,
            None,
            "主题",
            1_700_000_000,
        )])
        .unwrap();
    let second = store.get_message(again[0]).unwrap().unwrap().thread_id;
    assert_eq!(first, second);
    assert_eq!(
        store
            .list_thread_messages(first.unwrap(), 50)
            .unwrap()
            .len(),
        1
    );
}
