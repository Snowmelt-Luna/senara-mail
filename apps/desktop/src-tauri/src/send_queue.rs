//! Delivery queue for scheduled sends and the undo-send window.
//!
//! A queued message is a JSON `OutgoingInput` in `pending_sends` with a Unix
//! `due_at`. A background tokio task checks every second and delivers due
//! messages through SMTP (then best-effort APPEND to the Sent folder).
//! Cancelling deletes the row before it is due, so the message never leaves
//! the device.

use tauri::{AppHandle, Manager};

use crate::api::{OutgoingInput, build_outgoing};
use crate::state::{AppState, lock_error};
use crate::sync_runtime::{imap_config_for, tls_mode};
use mail_core::imap::ImapConnection;
use mail_core::smtp::{self, SmtpConfig};

/// Maximum delivery attempts before a queued message is dropped and reported.
const MAX_ATTEMPTS: i32 = 5;
/// Exponential-ish backoff in seconds for attempts 1..=5.
const RETRY_DELAYS: [i64; 4] = [10, 30, 120, 600];

/// Seconds to wait before retrying after `attempts` failures.
fn retry_delay(attempts: i32) -> i64 {
    let index = attempts.clamp(0, RETRY_DELAYS.len() as i32 - 1) as usize;
    RETRY_DELAYS[index]
}

pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

/// Queue an outgoing message for delivery at `due_at` (Unix seconds).
pub fn enqueue(app: &AppHandle, input: &OutgoingInput, due_at: i64) -> Result<i64, String> {
    let state = app.state::<AppState>();
    let payload = serde_json::to_string(input).map_err(|err| err.to_string())?;
    let store = state.store.lock().map_err(|_| lock_error())?;
    store
        .add_pending_send(input.account_id, &payload, due_at)
        .map_err(|err| err.to_string())
}

/// Cancel a queued message; returns `false` when it was already delivered.
pub fn cancel(app: &AppHandle, id: i64) -> Result<bool, String> {
    let state = app.state::<AppState>();
    let store = state.store.lock().map_err(|_| lock_error())?;
    store.delete_pending_send(id).map_err(|err| err.to_string())
}

/// Deliver one message immediately through SMTP (used directly when undo is
/// disabled and by the queue worker when a message becomes due).
pub async fn deliver_message(app: &AppHandle, input: &OutgoingInput) -> Result<(), String> {
    let state = app.state::<AppState>();
    let (account, folders) = {
        let store = state.store.lock().map_err(|_| lock_error())?;
        let account = store
            .get_account(input.account_id)
            .map_err(|err| err.to_string())?
            .ok_or_else(|| "账号不存在".to_string())?;
        let folders = store
            .list_folders(input.account_id)
            .map_err(|err| err.to_string())?;
        (account, folders)
    };
    if account.smtp_host.trim().is_empty() {
        return Err("该账号尚未配置 SMTP 服务器".to_string());
    }
    let secret = crate::oauth_runtime::secret_for(app, &account).await?;
    let message = build_outgoing(&account, input)?;

    let smtp_user = if account.username.trim().is_empty() {
        account.email.clone()
    } else {
        account.username.clone()
    };
    let mut config = SmtpConfig::new(
        account.smtp_host.clone(),
        account.smtp_port,
        smtp_user,
        secret.clone(),
    );
    config.tls = tls_mode(account.smtp_tls);
    if account.auth_kind == "oauth2" {
        config = config.with_oauth();
    }
    smtp::send(&config, &message)
        .await
        .map_err(|err| format!("发送失败：{err}"))?;

    // Best-effort copy into the Sent folder (a delivery failure here must not
    // report the send itself as failed).
    if let Some(sent) = folders
        .iter()
        .find(|folder| folder.role.as_deref() == Some("sent"))
        && let Ok(raw_email) = smtp::build_message(&message)
    {
        let raw = raw_email.formatted();
        if let Ok(mut conn) = ImapConnection::connect(&imap_config_for(&account, &secret)).await {
            let _ = conn
                .append_message(&sent.name, Some("(\\Seen)"), None, &raw)
                .await;
            let _ = conn.logout().await;
        }
    }
    Ok(())
}

/// Deliver every due message. Failed deliveries stay queued for the next tick.
pub async fn drain_due(app: &AppHandle) {
    let due: Vec<mail_store::PendingSend> = {
        let state = app.state::<AppState>();
        let Ok(store) = state.store.lock() else {
            return;
        };
        match store.list_due_pending_sends(now_unix()) {
            Ok(items) => items,
            Err(_) => return,
        }
    };
    for item in due {
        let Ok(input) = serde_json::from_str::<OutgoingInput>(&item.payload_json) else {
            let _ = cancel(app, item.id);
            crate::notifications::notify_send_failure(
                app,
                "（无法解析的待发邮件）",
                "待发数据已损坏，请重新编辑并发送",
            );
            continue;
        };
        match deliver_message(app, &input).await {
            Ok(()) => {
                let _ = cancel(app, item.id);
            }
            Err(err) => {
                let attempts = item.attempts.saturating_add(1);
                if attempts >= MAX_ATTEMPTS {
                    // Stop hammering the SMTP server and tell the user clearly.
                    let _ = cancel(app, item.id);
                    crate::notifications::notify_send_failure(app, &input.subject, &err);
                } else {
                    let next_due = now_unix() + retry_delay(item.attempts);
                    let state = app.state::<AppState>();
                    if let Ok(store) = state.store.lock()
                        && let Err(fail) =
                            store.record_pending_send_failure(item.id, &err, next_due)
                    {
                        eprintln!("[senara] failed to record send retry: {fail}");
                    }
                }
            }
        }
    }
}

/// Spawn the background delivery worker (called once during app setup).
pub fn start(app: &AppHandle) {
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(1));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            ticker.tick().await;
            drain_due(&handle).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_backoff_grows_and_is_bounded() {
        assert_eq!(retry_delay(0), 10);
        assert_eq!(retry_delay(1), 30);
        assert_eq!(retry_delay(2), 120);
        assert_eq!(retry_delay(3), 600);
        assert_eq!(retry_delay(99), 600);
        assert!(retry_delay(0) < retry_delay(1));
        assert!(retry_delay(1) < retry_delay(2));
        assert!(retry_delay(2) < retry_delay(3));
    }

    #[test]
    fn outgoing_payload_round_trips_through_queue_json() {
        let input = OutgoingInput {
            account_id: 3,
            from_name: "Alice".into(),
            to: vec!["bob@example.com".into()],
            cc: vec![],
            bcc: vec![],
            subject: "Scheduled".into(),
            text_body: "Later".into(),
            html_body: None,
            in_reply_to: None,
            references: None,
            attachments: vec![crate::api::AttachmentInput {
                filename: "a.txt".into(),
                content_type: "text/plain".into(),
                data_base64: "aGVsbG8=".into(),
            }],
            schedule_at: Some(1_800_000_000),
        };
        let json = serde_json::to_string(&input).unwrap();
        let restored: OutgoingInput = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.account_id, 3);
        assert_eq!(restored.subject, "Scheduled");
        assert_eq!(restored.schedule_at, Some(1_800_000_000));
        assert_eq!(restored.attachments.len(), 1);
    }

    #[test]
    fn pending_sends_are_stored_and_cancelled_in_order() {
        let store = mail_store::Store::open_in_memory().unwrap();
        let acc = store
            .upsert_account(&mail_store::NewAccount {
                email: "a@example.com".into(),
                display_name: "A".into(),
                provider: "generic".into(),
                imap_host: "imap.example.com".into(),
                imap_port: 993,
                imap_tls: mail_store::TlsSetting::Implicit,
                smtp_host: "smtp.example.com".into(),
                smtp_port: 465,
                smtp_tls: mail_store::TlsSetting::Implicit,
                username: "a@example.com".into(),
            })
            .unwrap();
        let first = store.add_pending_send(acc.id, "{}", 100).unwrap();
        let second = store.add_pending_send(acc.id, "{}", 200).unwrap();
        assert_eq!(store.list_due_pending_sends(150).unwrap().len(), 1);
        assert_eq!(store.list_due_pending_sends(250).unwrap().len(), 2);
        assert!(store.delete_pending_send(first).unwrap());
        assert_eq!(store.list_pending_sends().unwrap()[0].id, second);
    }
}
