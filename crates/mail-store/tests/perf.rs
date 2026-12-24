//! M1 acceptance measurements on synthetic data (10,000 messages), using a
//! local file-backed SQLite store and an in-process fake IMAP server.
//!
//! Run with: cargo test -p mail-store --test perf -- --nocapture --test-threads=1

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use mail_core::imap::{ImapConfig, ImapConnection};
use mail_core::sync::{SyncFolder, sync_folder};
use mail_store::{NewAccount, NewFolder, SearchScope, Store, TlsSetting};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

const COUNT: u32 = 10_000;

fn account() -> NewAccount {
    NewAccount {
        email: "perf@senara.example".into(),
        display_name: "Perf".into(),
        provider: "generic".into(),
        imap_host: "127.0.0.1".into(),
        imap_port: 993,
        imap_tls: TlsSetting::Implicit,
        smtp_host: String::new(),
        smtp_port: 465,
        smtp_tls: TlsSetting::Implicit,
        username: "perf@senara.example".into(),
    }
}

fn header(uid: u32) -> Vec<u8> {
    // Mix Chinese and English, short and long terms across the whole corpus.
    let subject = match uid % 10 {
        0 => "季度经营分析会材料",
        1 => "合同修订稿 v3 请确认",
        2 => "Quarterly revenue review",
        3 => "发票已开具：12 月服务费",
        4 => "邀请：年度客户答谢晚宴",
        5 => "Server maintenance window",
        6 => "关于周报模板调整的说明",
        7 => "Renewal proposal for 2027",
        8 => "项目周报与风险清单",
        _ => "Budget forecast and headcount",
    };
    format!(
        "From: Sender {uid} <sender{uid}@example.com>\r\n\
         To: Perf <perf@senara.example>\r\n\
         Subject: {subject} #{uid}\r\n\
         Date: Wed, 23 Dec 2026 10:{:02}:00 +0800\r\n\
         Message-ID: <perf-{uid}@example.com>\r\n\r\n",
        uid % 60
    )
    .into_bytes()
}

fn parse_ranges(command: &str) -> Vec<(u32, u32)> {
    let Some(set) = command.split_whitespace().nth(2) else {
        return Vec::new();
    };
    set.split(',')
        .filter_map(|part| {
            if let Some((a, b)) = part.split_once(':') {
                Some((a.parse().ok()?, b.parse().ok()?))
            } else {
                let v: u32 = part.parse().ok()?;
                Some((v, v))
            }
        })
        .collect()
}

async fn serve(socket: TcpStream, messages: Arc<Vec<Vec<u8>>>) -> std::io::Result<()> {
    let (read_half, mut writer) = socket.into_split();
    let mut reader = BufReader::new(read_half);
    writer
        .write_all(b"* OK [CAPABILITY IMAP4rev1 IDLE] perf fake server\r\n")
        .await?;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).await? == 0 {
            break;
        }
        let line = line.trim_end_matches(['\r', '\n']);
        let (tag, command) = line.split_once(' ').unwrap_or((line, ""));
        let upper = command.to_ascii_uppercase();
        if upper.starts_with("LOGIN ") {
            writer
                .write_all(format!("{tag} OK LOGIN\r\n").as_bytes())
                .await?;
        } else if upper.starts_with("SELECT ") {
            writer
                .write_all(
                    format!(
                        "* {} EXISTS\r\n* 0 RECENT\r\n\
                         * OK [UIDVALIDITY 7] UIDs valid\r\n\
                         * OK [UIDNEXT {}] Predicted next UID\r\n\
                         * FLAGS (\\Answered \\Flagged \\Deleted \\Seen \\Draft)\r\n\
                         {tag} OK [READ-WRITE] SELECT\r\n",
                        messages.len(),
                        messages.len() + 1
                    )
                    .as_bytes(),
                )
                .await?;
        } else if upper.starts_with("UID SEARCH") {
            let start = command
                .split_whitespace()
                .nth(3)
                .and_then(|token| token.split(':').next())
                .and_then(|value| value.parse::<u32>().ok())
                .unwrap_or(1);
            let mut uids: Vec<String> = (start..=COUNT).map(|uid| uid.to_string()).collect();
            if uids.is_empty() {
                uids.push(COUNT.to_string());
            }
            writer
                .write_all(format!("* SEARCH {}\r\n{tag} OK SEARCH\r\n", uids.join(" ")).as_bytes())
                .await?;
        } else if upper.starts_with("UID FETCH") {
            let ranges = parse_ranges(command);
            for (index, uid) in (1..=COUNT).enumerate() {
                if !ranges.iter().any(|(a, b)| uid >= *a && uid <= *b) {
                    continue;
                }
                let header_bytes = &messages[(uid - 1) as usize];
                writer
                    .write_all(
                        format!(
                            "* {} FETCH (UID {uid} FLAGS (\\Seen) RFC822.SIZE {} \
                             INTERNALDATE \"23-Dec-2026 10:00:00 +0800\" BODY[HEADER] {{{}}}\r\n",
                            index + 1,
                            header_bytes.len(),
                            header_bytes.len()
                        )
                        .as_bytes(),
                    )
                    .await?;
                writer.write_all(header_bytes).await?;
                writer.write_all(b")\r\n").await?;
            }
            writer
                .write_all(format!("{tag} OK FETCH\r\n").as_bytes())
                .await?;
        } else if upper.starts_with("NOOP ") {
            writer
                .write_all(format!("{tag} OK NOOP\r\n").as_bytes())
                .await?;
        } else if upper.starts_with("LOGOUT") {
            writer
                .write_all(format!("* BYE\r\n{tag} OK LOGOUT\r\n").as_bytes())
                .await?;
            writer.flush().await?;
            break;
        } else {
            writer
                .write_all(format!("{tag} BAD unknown\r\n").as_bytes())
                .await?;
        }
        writer.flush().await?;
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn m1_acceptance_ten_thousand_messages() {
    // SENARA_PERF_DB keeps the seeded database for desktop cold-start checks.
    let keep_dir = std::env::var("SENARA_PERF_DB").ok().map(PathBuf::from);
    let temp_dir = if keep_dir.is_none() {
        Some(tempfile::tempdir().unwrap())
    } else {
        None
    };
    let db_path = match (&keep_dir, &temp_dir) {
        (Some(dir), _) => {
            std::fs::create_dir_all(dir).unwrap();
            dir.join("mail.db")
        }
        (_, Some(dir)) => dir.path().join("mail.db"),
        _ => unreachable!(),
    };
    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(format!("{}-wal", db_path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", db_path.display()));
    let messages: Arc<Vec<Vec<u8>>> = Arc::new((1..=COUNT).map(header).collect());

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let shared = Arc::clone(&messages);
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            let shared = Arc::clone(&shared);
            tokio::spawn(async move {
                let _ = serve(socket, shared).await;
            });
        }
    });

    let mut store = Store::open(&db_path).unwrap();
    let acc = store.upsert_account(&account()).unwrap();
    let inbox = store
        .upsert_folder(&NewFolder {
            account_id: acc.id,
            name: "INBOX".into(),
            raw_name: "INBOX".into(),
            delimiter: Some("/".into()),
            role: Some("inbox".into()),
            selectable: true,
        })
        .unwrap();

    // 1) First sync of 10,000 headers (includes local SQLite writes).
    let config = ImapConfig::plaintext("127.0.0.1", port, "perf@senara.example", "code");
    let mut conn = ImapConnection::connect(&config).await.unwrap();
    let t0 = Instant::now();
    let report = sync_folder(
        &mut conn,
        &SyncFolder {
            id: inbox.id,
            name: "INBOX".into(),
            uid_validity: None,
            last_synced_uid: 0,
        },
        &mut store,
    )
    .await
    .unwrap();
    let sync_elapsed = t0.elapsed();
    assert_eq!(report.new_messages, COUNT as usize);
    println!(
        "[M1 PERF] 10,000 message first sync: {:?} ({} batches, {:?}/msg)",
        sync_elapsed,
        report.batches,
        sync_elapsed / COUNT
    );
    assert!(
        sync_elapsed.as_secs() < 120,
        "first sync took too long: {sync_elapsed:?}"
    );
    let _ = conn.logout().await;

    // 2) Search latency on 10,000 stored messages (no network).
    let cases = [
        ("short LIKE (Chinese 2 chars)", "季度", SearchScope::All),
        (
            "FTS trigram (Chinese 4 chars)",
            "经营分析会",
            SearchScope::All,
        ),
        ("FTS trigram (English)", "Quarterly", SearchScope::All),
        (
            "structured filter",
            "is:unread from:sender42",
            SearchScope::All,
        ),
        (
            "filter + short term",
            "季度 has:attachments",
            SearchScope::All,
        ),
        (
            "account scope + date",
            "since:2026-12-01 from:sender7",
            SearchScope::Account(acc.id),
        ),
    ];
    let mut slowest = std::time::Duration::ZERO;
    for (label, query, scope) in cases {
        let t = Instant::now();
        let found = store.search_messages(scope, query, 200).unwrap();
        let elapsed = t.elapsed();
        slowest = slowest.max(elapsed);
        println!(
            "[M1 PERF] search {label:<32} query={query:?} -> {} hits in {elapsed:?}",
            found.len()
        );
        assert!(
            elapsed.as_millis() < 200,
            "search {label} exceeded 200ms: {elapsed:?}"
        );
    }
    println!("[M1 PERF] slowest search: {slowest:?}");

    // 3) Offline read + search (connection already closed, store still works).
    let t = Instant::now();
    let page = store.list_messages(inbox.id, 50, 0).unwrap();
    let body_lookup = store.get_message(page[0].id).unwrap();
    let offline_search = store
        .search_messages(SearchScope::All, "合同修订稿", 50)
        .unwrap();
    println!(
        "[M1 PERF] offline read/search: {:?} ({} listed, {} searched)",
        t.elapsed(),
        page.len(),
        offline_search.len()
    );
    assert_eq!(page.len(), 50);
    assert!(body_lookup.is_some());
    assert!(!offline_search.is_empty());

    // 4) Cold reopen of the 10,000-message database.
    drop(store);
    let t = Instant::now();
    let reopened = Store::open(&db_path).unwrap();
    let cold_page = reopened.list_messages(inbox.id, 50, 0).unwrap();
    let cold_search = reopened
        .search_messages(SearchScope::All, "经营分析会", 50)
        .unwrap();
    println!(
        "[M1 PERF] cold open + read + search: {:?} ({} listed, {} searched)",
        t.elapsed(),
        cold_page.len(),
        cold_search.len()
    );
    assert_eq!(cold_page.len(), 50);
    assert!(!cold_search.is_empty());
}
