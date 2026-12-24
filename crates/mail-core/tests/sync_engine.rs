//! Integration tests for the folder sync engine (`mail_core::sync`) against a
//! configurable in-process fake IMAP server.

use std::collections::{BTreeMap, HashMap};
use std::ops::RangeInclusive;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mail_core::imap::{IdleEvent, ImapConfig, ImapConnection, ImapError};
use mail_core::sync::{
    SyncError, SyncFolder, SyncSink, SyncedHeader, sync_folder, sync_folders, wait_for_change,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

const PASSWORD: &str = "auth-code";

struct SyncState {
    messages: BTreeMap<u32, Vec<u8>>,
    uid_validity: u32,
    commands: Vec<String>,
    push_on_idle: bool,
    close_on_fetch: bool,
}

impl Default for SyncState {
    fn default() -> Self {
        Self {
            messages: BTreeMap::new(),
            uid_validity: 99,
            commands: Vec::new(),
            push_on_idle: true,
            close_on_fetch: false,
        }
    }
}

struct FakeSyncServer {
    port: u16,
    state: Arc<Mutex<SyncState>>,
}

fn sample_header(uid: u32) -> Vec<u8> {
    format!(
        "From: Sender {uid} <sender{uid}@example.com>\r\n\
         To: Bob <bob@example.com>, Carol <carol@example.com>\r\n\
         Subject: Sync message {uid}\r\n\
         Date: Wed, 23 Dec 2026 10:{:02}:00 +0800\r\n\
         Message-ID: <m{uid}@example.com>\r\n\
         In-Reply-To: <m0@example.com>\r\n\
         References: <m0@example.com> <m1@example.com>\r\n\r\n",
        uid % 60
    )
    .into_bytes()
}

impl FakeSyncServer {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let state = Arc::new(Mutex::new(SyncState::default()));
        let shared = Arc::clone(&state);
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let state = Arc::clone(&shared);
                tokio::spawn(async move {
                    let _ = handle_connection(socket, state).await;
                });
            }
        });
        Self { port, state }
    }

    fn config(&self) -> ImapConfig {
        ImapConfig::plaintext("127.0.0.1", self.port, "alice@example.com", PASSWORD)
    }

    fn add_range(&self, uids: RangeInclusive<u32>) {
        let mut state = self.state.lock().unwrap();
        for uid in uids {
            state.messages.insert(uid, sample_header(uid));
        }
    }

    fn replace_messages(&self, uids: &[u32]) {
        let mut state = self.state.lock().unwrap();
        state.messages.clear();
        for &uid in uids {
            state.messages.insert(uid, sample_header(uid));
        }
    }

    fn set_uid_validity(&self, value: u32) {
        self.state.lock().unwrap().uid_validity = value;
    }

    fn commands(&self) -> Vec<String> {
        self.state.lock().unwrap().commands.clone()
    }

    fn clear_commands(&self) {
        self.state.lock().unwrap().commands.clear();
    }
}

fn parse_search_start(command: &str) -> Option<u32> {
    // "UID SEARCH UID <start>:*"
    let parts: Vec<&str> = command.split_whitespace().collect();
    let token = parts.get(3)?;
    token.split(':').next()?.parse().ok()
}

fn parse_fetch_set(command: &str) -> Vec<(u32, u32)> {
    // "UID FETCH <set> (...)"
    let Some(set) = command.split_whitespace().nth(2) else {
        return Vec::new();
    };
    set.split(',')
        .filter_map(|part| {
            if let Some((start, end)) = part.split_once(':') {
                Some((start.parse().ok()?, end.parse().ok()?))
            } else {
                let value: u32 = part.parse().ok()?;
                Some((value, value))
            }
        })
        .collect()
}

fn uid_in_set(ranges: &[(u32, u32)], uid: u32) -> bool {
    ranges
        .iter()
        .any(|(start, end)| uid >= *start && uid <= *end)
}

async fn handle_connection(socket: TcpStream, state: Arc<Mutex<SyncState>>) -> std::io::Result<()> {
    let (read_half, mut writer) = socket.into_split();
    let mut reader = BufReader::new(read_half);
    writer
        .write_all(b"* OK [CAPABILITY IMAP4rev1 IDLE] fake sync server ready\r\n")
        .await?;

    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line).await?;
        if read == 0 {
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']).to_string();
        if trimmed.is_empty() {
            continue;
        }
        state.lock().unwrap().commands.push(trimmed.clone());

        let (tag, command) = trimmed.split_once(' ').unwrap_or((trimmed.as_str(), ""));
        let upper = command.to_ascii_uppercase();
        let mut out = String::new();

        if upper.starts_with("LOGIN ") {
            out.push_str(&format!("{tag} OK LOGIN completed\r\n"));
        } else if upper.starts_with("LIST ") {
            out.push_str("* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n");
            out.push_str(&format!("{tag} OK LIST completed\r\n"));
        } else if upper.starts_with("SELECT ") {
            let (count, validity, next) = {
                let st = state.lock().unwrap();
                (
                    st.messages.len(),
                    st.uid_validity,
                    st.messages.keys().next_back().copied().unwrap_or(0) + 1,
                )
            };
            out.push_str(&format!(
                "* {count} EXISTS\r\n* 0 RECENT\r\n\
                 * OK [UIDVALIDITY {validity}] UIDs valid\r\n\
                 * OK [UIDNEXT {next}] Predicted next UID\r\n\
                 * FLAGS (\\Answered \\Flagged \\Deleted \\Seen \\Draft)\r\n\
                 {tag} OK [READ-WRITE] SELECT completed\r\n"
            ));
        } else if upper.starts_with("UID SEARCH") {
            let start = parse_search_start(command).unwrap_or(1);
            let uids = {
                let st = state.lock().unwrap();
                let mut matched: Vec<u32> = st
                    .messages
                    .keys()
                    .copied()
                    .filter(|uid| *uid >= start)
                    .collect();
                if matched.is_empty() {
                    // RFC 3501 §6.4.8 quirk: the highest existing UID may be
                    // returned even when it is below the requested range.
                    if let Some(max) = st.messages.keys().next_back().copied() {
                        matched.push(max);
                    }
                }
                matched
            };
            if uids.is_empty() {
                out.push_str("* SEARCH\r\n");
            } else {
                let list = uids
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(" ");
                out.push_str(&format!("* SEARCH {list}\r\n"));
            }
            out.push_str(&format!("{tag} OK SEARCH completed\r\n"));
        } else if upper.starts_with("UID FETCH") {
            if state.lock().unwrap().close_on_fetch {
                writer.flush().await?;
                return Ok(());
            }
            let ranges = parse_fetch_set(command);
            let messages: Vec<(u32, Vec<u8>)> = {
                let st = state.lock().unwrap();
                st.messages
                    .iter()
                    .filter(|(uid, _)| uid_in_set(&ranges, **uid))
                    .map(|(uid, header)| (*uid, header.clone()))
                    .collect()
            };
            for (index, (uid, header)) in messages.iter().enumerate() {
                let head = format!(
                    "* {} FETCH (UID {uid} FLAGS (\\Seen) RFC822.SIZE {} \
                     INTERNALDATE \"23-Dec-2026 10:00:00 +0800\" BODY[HEADER] {{{}}}\r\n",
                    index + 1,
                    header.len(),
                    header.len()
                );
                writer.write_all(head.as_bytes()).await?;
                writer.write_all(header).await?;
                writer.write_all(b")\r\n").await?;
            }
            writer
                .write_all(format!("{tag} OK FETCH completed\r\n").as_bytes())
                .await?;
            writer.flush().await?;
            continue;
        } else if upper.starts_with("IDLE") {
            writer.write_all(b"+ idling\r\n").await?;
            let (push, count) = {
                let st = state.lock().unwrap();
                (st.push_on_idle, st.messages.len())
            };
            if push {
                writer
                    .write_all(format!("* {count} EXISTS\r\n").as_bytes())
                    .await?;
            }
            let mut done_line = String::new();
            reader.read_line(&mut done_line).await?;
            writer
                .write_all(format!("{tag} OK IDLE terminated\r\n").as_bytes())
                .await?;
            writer.flush().await?;
            continue;
        } else if upper.starts_with("NOOP") {
            out.push_str(&format!("{tag} OK NOOP completed\r\n"));
        } else if upper.starts_with("LOGOUT") {
            out.push_str("* BYE signing off\r\n");
            out.push_str(&format!("{tag} OK LOGOUT completed\r\n"));
            writer.write_all(out.as_bytes()).await?;
            writer.flush().await?;
            break;
        } else {
            out.push_str(&format!("{tag} BAD unknown command\r\n"));
        }

        writer.write_all(out.as_bytes()).await?;
        writer.flush().await?;
    }
    Ok(())
}

#[derive(Default)]
struct MemorySink {
    messages: HashMap<i64, BTreeMap<u32, SyncedHeader>>,
    cursors: HashMap<i64, (Option<u32>, u32)>,
    resets: Vec<i64>,
    batches: Vec<Vec<u32>>,
}

impl SyncSink for MemorySink {
    fn apply_batch(&mut self, folder_id: i64, batch: &[SyncedHeader]) -> Result<usize, SyncError> {
        let entry = self.messages.entry(folder_id).or_default();
        for item in batch {
            entry.insert(item.uid, item.clone());
        }
        self.batches
            .push(batch.iter().map(|item| item.uid).collect());
        Ok(batch.len())
    }

    fn reset_folder(&mut self, folder_id: i64) -> Result<(), SyncError> {
        self.messages.remove(&folder_id);
        self.cursors.insert(folder_id, (None, 0));
        self.resets.push(folder_id);
        Ok(())
    }

    fn set_cursor(
        &mut self,
        folder_id: i64,
        uid_validity: Option<u32>,
        last_uid: u32,
    ) -> Result<(), SyncError> {
        self.cursors.insert(folder_id, (uid_validity, last_uid));
        Ok(())
    }
}

fn folder(id: i64, uid_validity: Option<u32>, last_synced_uid: u32) -> SyncFolder {
    SyncFolder {
        id,
        name: "INBOX".into(),
        uid_validity,
        last_synced_uid,
    }
}

#[tokio::test]
async fn initial_sync_fetches_everything_in_batches() {
    let server = FakeSyncServer::start().await;
    server.add_range(1..=450);
    let mut conn = ImapConnection::connect(&server.config()).await.unwrap();
    let mut sink = MemorySink::default();

    let report = sync_folder(&mut conn, &folder(1, None, 0), &mut sink)
        .await
        .unwrap();

    assert_eq!(report.new_messages, 450);
    assert_eq!(report.batches, 3, "450 messages / batch 200 => 3 fetches");
    assert_eq!(report.last_uid, 450);
    assert_eq!(report.uid_validity, Some(99));
    assert!(!report.reset);
    assert_eq!(sink.messages[&1].len(), 450);
    assert_eq!(sink.cursors[&1], (Some(99), 450));

    // Headers were parsed into the fields the store persists.
    let head = &sink.messages[&1][&42];
    assert_eq!(head.header.subject, "Sync message 42");
    assert_eq!(head.header.from_name, "Sender 42");
    assert_eq!(head.header.from_addr, "sender42@example.com");
    assert_eq!(
        head.header.to_addrs,
        vec![
            "bob@example.com".to_string(),
            "carol@example.com".to_string()
        ]
    );
    assert_eq!(head.header.message_id.as_deref(), Some("m42@example.com"));
    assert_eq!(head.header.in_reply_to.as_deref(), Some("m0@example.com"));
    assert_eq!(
        head.header.references.as_deref(),
        Some("m0@example.com m1@example.com")
    );
    assert!(head.header.date_ts > 0);
    assert_eq!(head.internal_date_ts, 1_797_991_200);
    assert_eq!(head.flags, vec!["\\Seen".to_string()]);

    let commands = server.commands();
    assert!(
        commands.iter().any(|cmd| cmd.contains("UID FETCH 1:200 ")),
        "first batch must be a compressed range: {commands:?}"
    );
    assert!(
        commands
            .iter()
            .any(|cmd| cmd.contains("UID FETCH 401:450 "))
    );

    conn.logout().await.unwrap();
}

#[tokio::test]
async fn incremental_sync_fetches_only_new_uids() {
    let server = FakeSyncServer::start().await;
    server.add_range(1..=450);
    let mut conn = ImapConnection::connect(&server.config()).await.unwrap();
    let mut sink = MemorySink::default();
    sync_folder(&mut conn, &folder(1, None, 0), &mut sink)
        .await
        .unwrap();
    server.clear_commands();

    server.add_range(451..=452);
    let report = sync_folder(&mut conn, &folder(1, Some(99), 450), &mut sink)
        .await
        .unwrap();

    assert_eq!(report.new_messages, 2);
    assert_eq!(report.batches, 1);
    assert_eq!(report.last_uid, 452);
    assert!(report.uid_validity.is_some());
    assert_eq!(sink.messages[&1].len(), 452);
    assert_eq!(sink.cursors[&1], (Some(99), 452));

    let commands = server.commands();
    assert!(
        commands
            .iter()
            .any(|cmd| cmd.contains("UID SEARCH UID 451:*")),
        "{commands:?}"
    );
    assert!(
        commands
            .iter()
            .any(|cmd| cmd.contains("UID FETCH 451:452 ")),
        "{commands:?}"
    );

    conn.logout().await.unwrap();
}

#[tokio::test]
async fn unchanged_folder_is_a_noop_despite_the_search_quirk() {
    let server = FakeSyncServer::start().await;
    server.add_range(1..=5);
    let mut conn = ImapConnection::connect(&server.config()).await.unwrap();
    let mut sink = MemorySink::default();
    server.clear_commands();

    // Cursor already at the highest UID: the server still answers the search
    // with UID 5 (the quirk), which the engine must filter out.
    let report = sync_folder(&mut conn, &folder(1, Some(99), 5), &mut sink)
        .await
        .unwrap();

    assert_eq!(report.new_messages, 0);
    assert_eq!(report.batches, 0);
    assert_eq!(report.last_uid, 5);
    let commands = server.commands();
    assert!(
        commands
            .iter()
            .any(|cmd| cmd.contains("UID SEARCH UID 6:*"))
    );
    assert!(
        !commands.iter().any(|cmd| cmd.contains("UID FETCH")),
        "no fetch when nothing is new: {commands:?}"
    );

    conn.logout().await.unwrap();
}

#[tokio::test]
async fn changed_uid_validity_wipes_the_folder_and_resyncs() {
    let server = FakeSyncServer::start().await;
    server.add_range(1..=3);
    let mut conn = ImapConnection::connect(&server.config()).await.unwrap();
    let mut sink = MemorySink::default();
    sync_folder(&mut conn, &folder(1, None, 0), &mut sink)
        .await
        .unwrap();
    assert_eq!(sink.messages[&1].len(), 3);

    // The server rebuilt the mailbox: new UIDVALIDITY and renumbered UIDs.
    server.set_uid_validity(100);
    server.replace_messages(&[1, 2]);
    let report = sync_folder(&mut conn, &folder(1, Some(99), 3), &mut sink)
        .await
        .unwrap();

    assert!(report.reset);
    assert_eq!(report.uid_validity, Some(100));
    assert_eq!(report.new_messages, 2);
    assert_eq!(report.last_uid, 2);
    assert_eq!(sink.resets, vec![1]);
    let stored: Vec<u32> = sink.messages[&1].keys().copied().collect();
    assert_eq!(stored, vec![1, 2], "stale UIDs must be gone after reset");
    assert_eq!(sink.cursors[&1], (Some(100), 2));

    conn.logout().await.unwrap();
}

#[tokio::test]
async fn empty_folder_sync_persists_validity_without_fetching() {
    let server = FakeSyncServer::start().await;
    let mut conn = ImapConnection::connect(&server.config()).await.unwrap();
    let mut sink = MemorySink::default();
    server.clear_commands();

    let report = sync_folder(&mut conn, &folder(1, None, 0), &mut sink)
        .await
        .unwrap();

    assert_eq!(report.new_messages, 0);
    assert_eq!(report.batches, 0);
    assert_eq!(report.uid_validity, Some(99));
    assert_eq!(report.last_uid, 0);
    assert_eq!(sink.cursors[&1], (Some(99), 0));
    assert!(
        !server
            .commands()
            .iter()
            .any(|cmd| cmd.contains("UID SEARCH") || cmd.contains("UID FETCH"))
    );

    conn.logout().await.unwrap();
}

#[tokio::test]
async fn a_dropped_connection_is_reported_as_reconnectable() {
    let server = FakeSyncServer::start().await;
    server.add_range(1..=3);
    let mut conn = ImapConnection::connect(&server.config()).await.unwrap();
    server.state.lock().unwrap().close_on_fetch = true;
    let mut sink = MemorySink::default();

    let error = sync_folder(&mut conn, &folder(1, None, 0), &mut sink)
        .await
        .unwrap_err();
    assert!(
        matches!(error, SyncError::Imap(ImapError::ConnectionClosed(_))),
        "{error:?}"
    );
    assert!(error.is_reconnectable());
}

#[tokio::test]
async fn sync_folders_processes_each_folder_in_order() {
    let server = FakeSyncServer::start().await;
    server.add_range(1..=2);
    let mut conn = ImapConnection::connect(&server.config()).await.unwrap();
    let mut sink = MemorySink::default();

    let folders = vec![folder(1, None, 0), folder(2, None, 0)];
    let reports = sync_folders(&mut conn, &folders, &mut sink).await.unwrap();

    assert_eq!(reports.len(), 2);
    assert_eq!(reports[0].new_messages, 2);
    assert_eq!(reports[1].new_messages, 2);
    assert_eq!(sink.messages[&1].len(), 2);
    assert_eq!(sink.messages[&2].len(), 2);

    conn.logout().await.unwrap();
}

#[tokio::test]
async fn wait_for_change_returns_when_the_server_pushes_data() {
    let server = FakeSyncServer::start().await;
    server.add_range(1..=3);
    let mut conn = ImapConnection::connect(&server.config()).await.unwrap();
    conn.select("INBOX").await.unwrap();

    let started = Instant::now();
    let (conn, event) = wait_for_change(conn, Duration::from_millis(800), 3)
        .await
        .unwrap();
    assert_eq!(event, IdleEvent::NewData);
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "new data must end the wait immediately"
    );

    conn.logout().await.unwrap();
}

#[tokio::test]
async fn wait_for_change_times_out_after_max_silent_rounds() {
    let server = FakeSyncServer::start().await;
    server.add_range(1..=3);
    server.state.lock().unwrap().push_on_idle = false;
    let mut conn = ImapConnection::connect(&server.config()).await.unwrap();
    conn.select("INBOX").await.unwrap();

    let (conn, event) = wait_for_change(conn, Duration::from_millis(150), 2)
        .await
        .unwrap();
    assert_eq!(event, IdleEvent::Timeout);

    conn.logout().await.unwrap();
}
