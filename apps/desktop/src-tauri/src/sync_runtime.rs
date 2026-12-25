//! Background synchronisation: one tokio task per account.
//!
//! A task owns one IMAP session at a time and cycles:
//! connect → `LIST` folders → sync every folder → `IDLE` on INBOX → resync.
//! Reconnectable failures emit `offline` and redial with exponential backoff;
//! authentication / configuration failures emit `error` and stop the task
//! until the account is saved again.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use mail_core::imap::{IdleEvent, ImapConfig, ImapConnection, ImapError, TlsMode};
use mail_core::sync::{IDLE_ROUND, SyncError, SyncFolder, sync_folder};
use mail_store::{Account, NewFolder, TlsSetting};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::watch;

use crate::state::{AppState, SharedSink};

/// Emitted whenever the sync state of an account changes.
pub const EVENT_SYNC_STATE: &str = "senara://sync-state";
/// Emitted after a sync pass stored new messages.
pub const EVENT_MAIL_UPDATED: &str = "senara://mail-updated";

const BACKOFF_START: Duration = Duration::from_secs(5);
const BACKOFF_MAX: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStateEvent {
    pub account_id: i64,
    /// connecting | syncing | idle | offline | error | stopped
    pub state: String,
    pub folder: Option<String>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailUpdatedEvent {
    pub account_id: i64,
    pub folder_id: i64,
    pub new_messages: usize,
}

/// Owns the per-account sync tasks.
#[derive(Default)]
pub struct SyncSupervisor {
    tasks: Mutex<HashMap<i64, watch::Sender<bool>>>,
}

impl SyncSupervisor {
    /// Start (or restart) the sync task for one account.
    pub fn start(&self, app: &AppHandle, account_id: i64) {
        self.stop(account_id);
        let (stop_tx, stop_rx) = watch::channel(false);
        if let Ok(mut tasks) = self.tasks.lock() {
            tasks.insert(account_id, stop_tx);
        }
        let handle = app.clone();
        tauri::async_runtime::spawn(async move {
            account_loop(handle, account_id, stop_rx).await;
        });
    }

    /// Ask the task for `account_id` to stop; it exits at the next checkpoint.
    pub fn stop(&self, account_id: i64) {
        if let Ok(mut tasks) = self.tasks.lock()
            && let Some(tx) = tasks.remove(&account_id)
        {
            let _ = tx.send(true);
        }
    }
}

enum Flow {
    Stopped,
}

enum SessionError {
    Imap(ImapError),
    /// Transient server/configuration condition that should be retried with backoff.
    Retryable(String),
    Fatal(String),
}

impl From<ImapError> for SessionError {
    fn from(error: ImapError) -> Self {
        SessionError::Imap(error)
    }
}

impl From<SyncError> for SessionError {
    fn from(error: SyncError) -> Self {
        match error {
            SyncError::Imap(imap) => SessionError::Imap(imap),
            SyncError::Sink(message) => SessionError::Fatal(format!("本地存储错误：{message}")),
        }
    }
}

impl SessionError {
    fn is_fatal(&self) -> bool {
        match self {
            SessionError::Fatal(_) => true,
            SessionError::Retryable(_) => false,
            SessionError::Imap(error) => !error.is_reconnectable(),
        }
    }
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SessionError::Imap(error) => write!(f, "{error}"),
            SessionError::Retryable(message) | SessionError::Fatal(message) => f.write_str(message),
        }
    }
}

fn stop_requested(stop: &watch::Receiver<bool>) -> bool {
    *stop.borrow()
}

async fn account_loop(app: AppHandle, account_id: i64, mut stop: watch::Receiver<bool>) {
    let mut backoff = BACKOFF_START;
    loop {
        if stop_requested(&stop) {
            emit_state(&app, account_id, "stopped", None, None);
            break;
        }

        let mut healthy = false;
        match run_session(&app, account_id, &mut stop, &mut healthy).await {
            Ok(Flow::Stopped) => {
                emit_state(&app, account_id, "stopped", None, None);
                break;
            }
            Err(error) => {
                if stop_requested(&stop) {
                    emit_state(&app, account_id, "stopped", None, None);
                    break;
                }
                let fatal = error.is_fatal();
                emit_state(
                    &app,
                    account_id,
                    if fatal { "error" } else { "offline" },
                    None,
                    Some(error.to_string()),
                );
                if fatal {
                    break;
                }
            }
        }

        if healthy {
            backoff = BACKOFF_START;
        }
        tokio::select! {
            _ = stop.changed() => {
                emit_state(&app, account_id, "stopped", None, None);
                break;
            }
            _ = tokio::time::sleep(backoff) => {}
        }
        backoff = (backoff * 2).min(BACKOFF_MAX);
    }
}

async fn run_session(
    app: &AppHandle,
    account_id: i64,
    stop: &mut watch::Receiver<bool>,
    healthy: &mut bool,
) -> Result<Flow, SessionError> {
    let account = {
        let state = app.state::<AppState>();
        let store = state
            .store
            .lock()
            .map_err(|_| SessionError::Fatal("local store lock poisoned".to_string()))?;
        store
            .get_account(account_id)
            .map_err(|err| SessionError::Fatal(format!("无法读取账号：{err}")))?
            .ok_or_else(|| SessionError::Fatal("账号不存在".to_string()))?
    };
    let secret = crate::oauth_runtime::secret_for(app, &account)
        .await
        .map_err(SessionError::Fatal)?;

    emit_state(app, account_id, "connecting", None, None);
    let mut conn = ImapConnection::connect(&imap_config_for(&account, &secret)).await?;

    let mut first_pass = true;
    loop {
        if stop_requested(stop) {
            let _ = conn.logout().await;
            return Ok(Flow::Stopped);
        }

        if first_pass {
            // Refresh the folder list from the server before the first sync.
            let mailboxes = conn.list_mailboxes().await?;
            let state = app.state::<AppState>();
            {
                let store = state
                    .store
                    .lock()
                    .map_err(|_| SessionError::Fatal("local store lock poisoned".to_string()))?;
                for mailbox in mailboxes
                    .iter()
                    .filter(|mailbox| mailbox.selectable && !mailbox.name.is_empty())
                {
                    let role = detect_role(&mailbox.name, &mailbox.attributes);
                    store
                        .upsert_folder(&NewFolder {
                            account_id,
                            name: mailbox.name.clone(),
                            raw_name: mailbox.raw_name.clone(),
                            delimiter: mailbox.delimiter.clone(),
                            role,
                            selectable: mailbox.selectable,
                        })
                        .map_err(|err| SessionError::Fatal(format!("无法保存文件夹：{err}")))?;
                }
            }
            first_pass = false;
        }

        // Fresh folder rows (and cursors) for this pass.
        let folders = {
            let state = app.state::<AppState>();
            let store = state
                .store
                .lock()
                .map_err(|_| SessionError::Fatal("local store lock poisoned".to_string()))?;
            store
                .list_folders(account_id)
                .map_err(|err| SessionError::Fatal(format!("无法读取文件夹：{err}")))?
        };
        let mut ordered: Vec<_> = folders
            .into_iter()
            .filter(|folder| folder.selectable)
            .collect();
        // Sync INBOX last so the session ends with INBOX selected for IDLE.
        ordered.sort_by_key(|folder| i32::from(folder.role.as_deref() == Some("inbox")));

        let mut inbox_new = 0usize;
        let mut inbox_folder_id: Option<i64> = None;
        let mut any_new = false;
        for folder in &ordered {
            if stop_requested(stop) {
                let _ = conn.logout().await;
                return Ok(Flow::Stopped);
            }
            emit_state(app, account_id, "syncing", Some(folder.name.clone()), None);
            let sync_input = SyncFolder {
                id: folder.id,
                name: folder.name.clone(),
                uid_validity: folder.uid_validity,
                last_synced_uid: folder.last_synced_uid,
            };
            let state = app.state::<AppState>();
            let mut sink = SharedSink::new(&state.store);
            let report = sync_folder(&mut conn, &sync_input, &mut sink).await?;
            if report.new_messages > 0 {
                any_new = true;
                emit_mail_updated(app, account_id, folder.id, report.new_messages);
                if folder.role.as_deref() == Some("inbox") {
                    inbox_new += report.new_messages;
                    inbox_folder_id = Some(folder.id);
                }
            }
        }

        // One coalesced notification per sync pass (never one per message) and
        // a single badge refresh once the pass has settled.
        if any_new {
            if let Some(folder_id) = inbox_folder_id {
                crate::notifications::notify_new_mail(app, account_id, folder_id, inbox_new);
            }
            crate::badge::refresh(app);
        }

        let Some(idle_folder) = ordered
            .iter()
            .find(|folder| folder.role.as_deref() == Some("inbox"))
            .or_else(|| ordered.first())
        else {
            emit_state(
                app,
                account_id,
                "offline",
                None,
                Some("服务器暂无可选文件夹".to_string()),
            );
            let _ = conn.logout().await;
            return Err(SessionError::Retryable(
                "服务器暂无可选文件夹，稍后自动重试".to_string(),
            ));
        };

        conn.select(&idle_folder.name).await?;
        *healthy = true;
        emit_state(
            app,
            account_id,
            "idle",
            Some(idle_folder.name.clone()),
            None,
        );

        // Wait for server activity; the round expires after IDLE_ROUND and
        // triggers a periodic resync. A stop request drops the idle future
        // (and with it the connection).
        let idle_result: Option<Result<(ImapConnection, IdleEvent), ImapError>> = {
            let idle_future = conn.idle_round(IDLE_ROUND);
            tokio::pin!(idle_future);
            tokio::select! {
                biased;
                _ = stop.changed() => None,
                result = &mut idle_future => Some(result),
            }
        };
        match idle_result {
            None => {
                emit_state(app, account_id, "stopped", None, None);
                return Ok(Flow::Stopped);
            }
            // New data or an expired round both lead to a fresh sync pass.
            Some(Ok((session, _event))) => conn = session,
            Some(Err(error)) => return Err(SessionError::Imap(error)),
        }
    }
}

fn emit_state(
    app: &AppHandle,
    account_id: i64,
    state: &str,
    folder: Option<String>,
    message: Option<String>,
) {
    let _ = app.emit(
        EVENT_SYNC_STATE,
        SyncStateEvent {
            account_id,
            state: state.to_string(),
            folder,
            message,
        },
    );
}

fn emit_mail_updated(app: &AppHandle, account_id: i64, folder_id: i64, new_messages: usize) {
    let _ = app.emit(
        EVENT_MAIL_UPDATED,
        MailUpdatedEvent {
            account_id,
            folder_id,
            new_messages,
        },
    );
}

/// Map a stored TLS setting to the IMAP kernel transport mode.
pub fn tls_mode(setting: TlsSetting) -> TlsMode {
    match setting {
        TlsSetting::Implicit => TlsMode::Implicit,
        TlsSetting::StartTls => TlsMode::StartTls,
        TlsSetting::None => TlsMode::None,
    }
}

/// Build the IMAP connection config for an account. `secret` is the password
/// / authorisation code, or the OAuth access token for `oauth2` accounts
/// (selected via `AUTHENTICATE XOAUTH2`).
pub fn imap_config_for(account: &Account, secret: &str) -> ImapConfig {
    let mut config = ImapConfig::new(
        account.imap_host.clone(),
        account.imap_port,
        account.username.clone(),
        secret,
    );
    config.tls = tls_mode(account.imap_tls);
    if account.auth_kind == "oauth2" {
        config = config.with_oauth2();
    }
    config
}

/// Guess a folder role from its IMAP attributes and its (localised) name.
pub fn detect_role(name: &str, attributes: &[String]) -> Option<String> {
    let lower_name = name.trim().to_ascii_lowercase();
    if lower_name == "inbox" {
        return Some("inbox".to_string());
    }

    let attrs: Vec<String> = attributes
        .iter()
        .map(|attr| attr.to_ascii_lowercase())
        .collect();
    let has_attr = |needle: &str| attrs.iter().any(|attr| attr.contains(needle));
    if has_attr("sent") {
        return Some("sent".to_string());
    }
    if has_attr("draft") {
        return Some("drafts".to_string());
    }
    if has_attr("trash") {
        return Some("trash".to_string());
    }
    if has_attr("archive") {
        return Some("archive".to_string());
    }
    if has_attr("junk") || has_attr("spam") {
        return Some("spam".to_string());
    }
    if has_attr("all") {
        return Some("all".to_string());
    }

    let contains_any = |needles: &[&str]| needles.iter().any(|needle| lower_name.contains(needle));
    if contains_any(&["sent", "已发送", "发件箱"]) {
        Some("sent".to_string())
    } else if contains_any(&["draft", "草稿"]) {
        Some("drafts".to_string())
    } else if contains_any(&["trash", "deleted", "已删除", "废纸篓", "回收站"]) {
        Some("trash".to_string())
    } else if contains_any(&["archive", "归档"]) {
        Some("archive".to_string())
    } else if contains_any(&["junk", "spam", "垃圾邮件", "广告邮件"]) {
        Some("spam".to_string())
    } else if contains_any(&["all mail", "所有邮件"]) {
        Some("all".to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attrs(list: &[&str]) -> Vec<String> {
        list.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn roles_come_from_attributes_then_localised_names() {
        assert_eq!(detect_role("INBOX", &[]).as_deref(), Some("inbox"));
        assert_eq!(detect_role("inbox", &[]).as_deref(), Some("inbox"));
        assert_eq!(
            detect_role("Sent Items", &attrs(&["Sent"])).as_deref(),
            Some("sent")
        );
        assert_eq!(
            detect_role("Drafts", &attrs(&["Draft"])).as_deref(),
            Some("drafts")
        );
        assert_eq!(
            detect_role("Deleted", &attrs(&["Trash"])).as_deref(),
            Some("trash")
        );
        assert_eq!(detect_role("归档", &[]).as_deref(), Some("archive"));
        assert_eq!(detect_role("已发送", &[]).as_deref(), Some("sent"));
        assert_eq!(detect_role("草稿箱", &[]).as_deref(), Some("drafts"));
        assert_eq!(detect_role("已删除", &[]).as_deref(), Some("trash"));
        assert_eq!(detect_role("垃圾邮件", &[]).as_deref(), Some("spam"));
        assert_eq!(detect_role("Junk E-mail", &[]).as_deref(), Some("spam"));
        assert_eq!(detect_role("所有邮件", &[]).as_deref(), Some("all"));
        assert_eq!(detect_role("Projects", &attrs(&["HasNoChildren"])), None);
    }

    #[test]
    fn imap_config_mirrors_account_tls_setting() {
        let mut account = Account {
            id: 1,
            email: "alice@example.com".into(),
            display_name: "Alice".into(),
            provider: "generic".into(),
            imap_host: "imap.example.com".into(),
            imap_port: 143,
            imap_tls: TlsSetting::StartTls,
            smtp_host: String::new(),
            smtp_port: 465,
            smtp_tls: TlsSetting::Implicit,
            username: "alice@example.com".into(),
            auth_kind: "password".into(),
            oauth_provider: None,
            created_at: 0,
            updated_at: 0,
        };
        let config = imap_config_for(&account, "secret");
        assert_eq!(config.tls, TlsMode::StartTls);
        assert_eq!(config.auth, mail_core::imap::ImapAuthMode::Password);
        assert_eq!(config.port, 143);
        assert!(!format!("{config:?}").contains("secret"));

        account.auth_kind = "oauth2".into();
        account.oauth_provider = Some("google".into());
        let config = imap_config_for(&account, "access-token");
        assert_eq!(config.auth, mail_core::imap::ImapAuthMode::OAuth2);

        account.imap_tls = TlsSetting::Implicit;
        assert_eq!(imap_config_for(&account, "secret").tls, TlsMode::Implicit);
        account.imap_tls = TlsSetting::None;
        assert_eq!(imap_config_for(&account, "secret").tls, TlsMode::None);
    }

    #[test]
    fn transient_server_conditions_are_retried_not_fatal() {
        let retryable = SessionError::Retryable("服务器暂无可选文件夹".into());
        assert!(!retryable.is_fatal());
        assert!(retryable.to_string().contains("文件夹"));
        assert!(SessionError::Fatal("本地存储错误".into()).is_fatal());
        assert!(SessionError::Imap(ImapError::AuthFailed("bad".into())).is_fatal());
    }
}
