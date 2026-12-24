//! Incoming rules and block/allow lists applied by `Store::insert_messages`.

use mail_store::{
    FlagPatch, NewAccount, NewFolder, NewMessage, NewRule, RuleAction, RuleCondition, Store,
    TlsSetting,
};

const INBOX: &str = "INBOX";
const ARCHIVE: &str = "归档";

fn setup() -> (Store, i64, i64, i64) {
    let store = Store::open_in_memory().unwrap();
    let acc = store
        .upsert_account(&NewAccount {
            email: "lin@senara.example".into(),
            display_name: "Lin".into(),
            provider: "generic".into(),
            imap_host: "imap.example.com".into(),
            imap_port: 993,
            imap_tls: TlsSetting::Implicit,
            smtp_host: "smtp.example.com".into(),
            smtp_port: 465,
            smtp_tls: TlsSetting::Implicit,
            username: "lin@senara.example".into(),
        })
        .unwrap();
    let f = |name: &str, role: Option<&str>| {
        store
            .upsert_folder(&NewFolder {
                account_id: acc.id,
                name: name.into(),
                raw_name: name.into(),
                delimiter: Some("/".into()),
                role: role.map(str::to_string),
                selectable: true,
            })
            .unwrap()
            .id
    };
    let inbox = f(INBOX, Some("inbox"));
    let archive = f(ARCHIVE, Some("archive"));
    let _spam = f("垃圾邮件", Some("spam"));
    (store, acc.id, inbox, archive)
}

#[allow(clippy::too_many_arguments)]
fn msg(folder_id: i64, uid: u32, from: &str, subject: &str, has_attachment: bool) -> NewMessage {
    NewMessage {
        folder_id,
        uid,
        message_id: Some(format!("r{uid}@example.com")),
        in_reply_to: None,
        references: None,
        subject: subject.into(),
        from_name: String::new(),
        from_addr: from.into(),
        to_addrs: vec!["lin@senara.example".into()],
        cc_addrs: Vec::new(),
        date_ts: 1_798_070_400 + i64::from(uid),
        internal_date: 1_798_070_400,
        size: 1024,
        snippet: String::new(),
        has_attachments: has_attachment,
        is_read: false,
        is_starred: false,
        is_answered: false,
        is_draft: false,
        flags: Vec::new(),
    }
}

#[test]
fn rules_apply_mark_read_star_delete_and_move_on_insert() {
    let (mut store, account, inbox, archive) = setup();
    let rule = store
        .add_rule(&NewRule {
            account_id: Some(account),
            name: "VIP 报表".into(),
            enabled: true,
            condition: RuleCondition {
                subject_contains: Some("季度".into()),
                has_attachment: Some(true),
                ..Default::default()
            },
            action: RuleAction {
                mark_read: true,
                star: true,
                move_to_folder_id: Some(archive),
                ..Default::default()
            },
        })
        .unwrap();
    assert_eq!(rule.name, "VIP 报表");

    let delete_rule = store
        .add_rule(&NewRule {
            account_id: None,
            name: "删除通知".into(),
            enabled: true,
            condition: RuleCondition {
                from_domain: Some("notify.example".into()),
                ..Default::default()
            },
            action: RuleAction {
                delete: true,
                ..Default::default()
            },
        })
        .unwrap();
    assert!(store.list_rules().unwrap().len() == 2);

    let ids = store
        .insert_messages(&[
            msg(inbox, 1, "boss@senara.example", "季度经营分析会", true),
            msg(inbox, 2, "robot@notify.example", "系统通知", false),
            msg(inbox, 3, "friend@example.com", "周末聚餐", false),
        ])
        .unwrap();

    let matched = store.get_message(ids[0]).unwrap().unwrap();
    assert_eq!(matched.folder_id, archive);
    assert!(matched.is_read);
    assert!(matched.is_starred);
    assert!(!matched.is_deleted);

    let deleted = store.get_message(ids[1]).unwrap().unwrap();
    assert!(deleted.is_deleted, "delete rule soft-deletes the row");

    let normal = store.get_message(ids[2]).unwrap().unwrap();
    assert_eq!(normal.folder_id, inbox);
    assert!(!normal.is_read);
    assert!(!normal.is_starred);
    assert!(!normal.is_deleted);

    // Soft-deleted messages are excluded from lists and unread counts.
    assert_eq!(store.list_messages(inbox, 50, 0).unwrap().len(), 1);
    assert_eq!(store.unread_counts().unwrap().len(), 1);

    // Disabling a rule stops it from affecting new messages.
    assert!(store.set_rule_enabled(delete_rule.id, false).unwrap());
    let ids = store
        .insert_messages(&[msg(inbox, 4, "robot@notify.example", "新通知", false)])
        .unwrap();
    assert!(!store.get_message(ids[0]).unwrap().unwrap().is_deleted);
    assert!(store.delete_rule(rule.id).unwrap());
    assert_eq!(store.list_rules().unwrap().len(), 1);
}

#[test]
fn blocklist_and_allowlist_take_precedence_over_rules() {
    let (mut store, _account, inbox, archive) = setup();
    store
        .set_pattern_list("blocklist", &["spam.example".into(), "noreply".into()])
        .unwrap();
    store
        .set_pattern_list("allowlist", &["vip@spam.example".into()])
        .unwrap();
    assert_eq!(store.get_pattern_list("blocklist").unwrap().len(), 2);
    assert_eq!(store.get_pattern_list("allowlist").unwrap().len(), 1);

    store
        .add_rule(&NewRule {
            account_id: None,
            name: "归档季度".into(),
            enabled: true,
            condition: RuleCondition {
                subject_contains: Some("季度".into()),
                ..Default::default()
            },
            action: RuleAction {
                move_to_folder_id: Some(archive),
                ..Default::default()
            },
        })
        .unwrap();

    let ids = store
        .insert_messages(&[
            msg(inbox, 1, "ad@sub.spam.example", "季度广告", false),
            msg(inbox, 2, "noreply@bank.example", "余额变动", false),
            msg(inbox, 3, "vip@spam.example", "季度合作", false),
            msg(inbox, 4, "ok@example.com", "季度报告", false),
        ])
        .unwrap();
    let get = |id: i64| store.get_message(id).unwrap().unwrap();
    assert!(get(ids[0]).is_deleted, "blocklist blocks subdomain");
    assert!(get(ids[1]).is_deleted, "blocklist blocks address word");
    let vip = get(ids[2]);
    assert!(!vip.is_deleted, "allowlist wins over blocklist");
    assert_eq!(vip.folder_id, inbox, "allowlist skips rules");
    assert_eq!(get(ids[3]).folder_id, archive, "normal rule still applies");
}

#[test]
fn turning_off_rules_feature_disables_all_rule_effects() {
    let (mut store, _account, inbox, archive) = setup();
    store
        .set_pattern_list("blocklist", &["spam.example".into()])
        .unwrap();
    store
        .add_rule(&NewRule {
            account_id: None,
            name: "归档季度".into(),
            enabled: true,
            condition: RuleCondition {
                subject_contains: Some("季度".into()),
                ..Default::default()
            },
            action: RuleAction {
                mark_read: true,
                move_to_folder_id: Some(archive),
                ..Default::default()
            },
        })
        .unwrap();
    store.set_setting("feature.rules", "0").unwrap();

    let ids = store
        .insert_messages(&[
            msg(inbox, 1, "ad@spam.example", "季度垃圾", false),
            msg(inbox, 2, "boss@senara.example", "季度报告", false),
        ])
        .unwrap();
    let first = store.get_message(ids[0]).unwrap().unwrap();
    let second = store.get_message(ids[1]).unwrap().unwrap();
    assert!(!first.is_deleted, "blocklist does not run when feature off");
    assert_eq!(second.folder_id, inbox);
    assert!(!second.is_read);
    // Manual flags still work when rules are off.
    assert!(
        store
            .apply_flag_patch(
                ids[1],
                &FlagPatch {
                    is_read: Some(true),
                    ..Default::default()
                }
            )
            .unwrap()
    );
    assert!(store.get_message(ids[1]).unwrap().unwrap().is_read);
}
