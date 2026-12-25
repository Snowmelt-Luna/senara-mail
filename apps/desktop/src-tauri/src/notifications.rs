//! Coalesced desktop notifications for newly arrived inbox mail.
//!
//! One notification per sync pass: a burst of messages becomes a single
//! summary instead of one popup per message, and nothing is shown while the
//! main window is focused.

use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;

use crate::state::AppState;

fn truncate_chars(text: &str, max: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max {
        return collapsed;
    }
    let mut out: String = collapsed.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn sender_label(from_name: &str, from_addr: &str) -> String {
    let name = from_name.trim();
    if name.is_empty() {
        from_addr.trim().to_string()
    } else {
        name.to_string()
    }
}

fn is_chinese(locale: &str) -> bool {
    locale.trim().to_ascii_lowercase().starts_with("zh")
}

/// Resolve the notification language from the persisted UI setting, falling
/// back to `LANG` and then English.
fn ui_locale(app: &AppHandle) -> String {
    let state = app.state::<AppState>();
    state
        .store
        .lock()
        .ok()
        .and_then(|store| store.get_setting("ui_language").ok().flatten())
        .or_else(|| {
            std::env::var("LANG")
                .ok()
                .filter(|value| value.to_ascii_lowercase().starts_with("zh"))
                .map(|_| "zh-CN".to_string())
        })
        .unwrap_or_else(|| "en-US".to_string())
}

/// Build the (title, body) pair for a sync pass that stored `count` new
/// inbox messages. Kept pure so it can be unit tested.
fn compose_payload(
    locale: &str,
    account_label: &str,
    count: usize,
    senders: &[String],
    latest_sender: &str,
    latest_subject: &str,
) -> (String, String) {
    let zh = is_chinese(locale);
    let subject = if latest_subject.trim().is_empty() {
        if zh {
            "（无主题）"
        } else {
            "(no subject)"
        }
        .to_string()
    } else {
        truncate_chars(latest_subject, 48)
    };
    let title = if count <= 1 {
        if zh {
            format!("新邮件 · {account_label}")
        } else {
            format!("New mail · {account_label}")
        }
    } else if zh {
        format!("{account_label} · {count} 封新邮件")
    } else {
        format!("{account_label} · {count} new messages")
    };
    let colon = if zh { "：" } else { ": " };
    let body = if count <= 1 {
        format!("{latest_sender}{colon}{subject}")
    } else {
        let separator = if zh { "、" } else { ", " };
        let names: Vec<&str> = senders.iter().take(3).map(String::as_str).collect();
        let who = if names.is_empty() {
            latest_sender.to_string()
        } else {
            names.join(separator)
        };
        let suffix = if count > names.len() && count > 1 {
            if zh {
                format!(" 等 {count} 封")
            } else {
                format!(" +{} more", count.saturating_sub(names.len()))
            }
        } else {
            String::new()
        };
        format!("{who}{suffix}{colon}{subject}")
    };
    (title, body)
}

/// Show at most one notification for the messages that just arrived in the
/// account's inbox folder.
pub fn notify_new_mail(app: &AppHandle, account_id: i64, inbox_folder_id: i64, new_count: usize) {
    if new_count == 0 {
        return;
    }
    if let Some(window) = app.get_webview_window("main")
        && window.is_focused().unwrap_or(false)
    {
        return;
    }

    let (locale, account_label, senders, latest_sender, latest_subject) = {
        let state = app.state::<AppState>();
        let Ok(store) = state.store.lock() else {
            return;
        };
        let locale = ui_locale(app);
        let account_label = store
            .get_account(account_id)
            .ok()
            .flatten()
            .map(|account| {
                let name = account.display_name.trim();
                if name.is_empty() {
                    account.email
                } else {
                    name.to_string()
                }
            })
            .unwrap_or_default();
        let take = new_count.min(5) as u32;
        let recent = store
            .list_messages(inbox_folder_id, take, 0)
            .unwrap_or_default();
        let mut senders: Vec<String> = Vec::new();
        for message in &recent {
            let label = sender_label(&message.from_name, &message.from_addr);
            if !label.is_empty() && !senders.contains(&label) {
                senders.push(label);
            }
        }
        let latest = recent.first();
        let latest_sender = latest
            .map(|message| sender_label(&message.from_name, &message.from_addr))
            .unwrap_or_default();
        let latest_subject = latest
            .map(|message| message.subject.clone())
            .unwrap_or_default();
        (
            locale,
            account_label,
            senders,
            latest_sender,
            latest_subject,
        )
    };

    let (title, body) = compose_payload(
        &locale,
        &account_label,
        new_count,
        &senders,
        &latest_sender,
        &latest_subject,
    );
    let _ = app.notification().builder().title(title).body(body).show();
}

/// Build the (title, body) pair for a queued send that exhausted its retries.
fn compose_failure_payload(locale: &str, subject: &str, error: &str) -> (String, String) {
    let subject = truncate_chars(subject, 40);
    let error = truncate_chars(error, 80);
    if is_chinese(locale) {
        (
            "发送失败 · 已停止自动重试".to_string(),
            format!("「{subject}」{error}；请重新编辑并手动发送。"),
        )
    } else {
        (
            "Sending failed · retries stopped".to_string(),
            format!("\"{subject}\" {error}; please edit and send manually."),
        )
    }
}

/// Notify the user that a scheduled or undo-window message could not be sent.
pub fn notify_send_failure(app: &AppHandle, subject: &str, error: &str) {
    let locale = ui_locale(app);
    let (title, body) = compose_failure_payload(&locale, subject, error);
    let _ = app.notification().builder().title(title).body(body).show();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_message_uses_sender_and_subject() {
        let senders = vec!["陈启明".to_string()];
        let (title, body) =
            compose_payload("zh-CN", "陈琳", 1, &senders, "陈启明", "Q4 季度经营分析会");
        assert_eq!(title, "新邮件 · 陈琳");
        assert_eq!(body, "陈启明：Q4 季度经营分析会");
    }

    #[test]
    fn burst_is_coalesced_into_one_summary() {
        let senders = vec![
            "陈启明".to_string(),
            "林知夏".to_string(),
            "Maya Patel".to_string(),
            "苏晚晴".to_string(),
        ];
        let (title, body) =
            compose_payload("zh-CN", "陈琳", 6, &senders, "陈启明", "合同修订稿 v3");
        assert_eq!(title, "陈琳 · 6 封新邮件");
        assert_eq!(body, "陈启明、林知夏、Maya Patel 等 6 封：合同修订稿 v3");
        let (en_title, en_body) =
            compose_payload("en-US", "Lin", 4, &senders, "Chen", "Quarterly report");
        assert_eq!(en_title, "Lin · 4 new messages");
        assert_eq!(
            en_body,
            "陈启明, 林知夏, Maya Patel +1 more: Quarterly report"
        );
    }

    #[test]
    fn long_subjects_are_truncated_and_missing_ones_fallback() {
        let long = "这是一封主题非常非常长的邮件用来验证截断逻辑不会让通知变得难以阅读甚至溢出屏幕显示出奇怪的东西这是一封主题非常非常长的邮件用来验证截断逻辑";
        let (_, body) = compose_payload("zh-CN", "陈琳", 1, &[], "陈启明", long);
        assert!(
            body.contains('…'),
            "truncated subject keeps an ellipsis: {body}"
        );
        assert!(body.chars().count() < 70);
        let (_, empty_body) = compose_payload("en-US", "Lin", 1, &[], "Chen", "");
        assert_eq!(empty_body, "Chen: (no subject)");
    }

    #[test]
    fn send_failure_notification_is_localised_and_truncated() {
        let (zh_title, zh_body) =
            compose_failure_payload("zh-CN", "季度报告", "发送失败：SMTP 认证被拒绝");
        assert_eq!(zh_title, "发送失败 · 已停止自动重试");
        assert!(zh_body.contains("季度报告"));
        assert!(zh_body.contains("SMTP 认证被拒绝"));
        let (en_title, en_body) = compose_failure_payload("en-US", "Report", "auth rejected");
        assert_eq!(en_title, "Sending failed · retries stopped");
        assert!(en_body.contains("Report"));
    }
}
