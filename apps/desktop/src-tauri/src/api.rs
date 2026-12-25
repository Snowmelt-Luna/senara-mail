//! Tauri IPC commands exposed to the frontend.

use std::collections::HashMap;

use base64::Engine as _;
use mail_core::imap::preset::{EndpointTls, ProviderInfo, ProviderPreset};
use mail_core::imap::{FlagMode, ImapConfig, ImapConnection};
use mail_core::mime::parse_message;
use mail_core::smtp::{self, OutgoingAttachment, OutgoingMessage};
use mail_store::{
    Account, Attachment, FlagPatch, Folder, FolderUnread, Message, MessageBody, NewAccount,
    SearchScope, TlsSetting,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::credentials;
use crate::state::{AppState, lock_error};
use crate::sync_runtime::{imap_config_for, tls_mode};

fn parse_tls(raw: &str) -> TlsSetting {
    match raw.trim().to_ascii_lowercase().as_str() {
        "starttls" => TlsSetting::StartTls,
        "none" => TlsSetting::None,
        _ => TlsSetting::Implicit,
    }
}

fn default_provider() -> String {
    "generic".to_string()
}

fn default_imap_port() -> u16 {
    993
}

fn default_smtp_port() -> u16 {
    465
}

fn default_tls() -> String {
    "implicit".to_string()
}

/// Account creation payload from the "add account" wizard.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountInput {
    pub email: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default = "default_provider")]
    pub provider: String,
    pub imap_host: String,
    #[serde(default = "default_imap_port")]
    pub imap_port: u16,
    #[serde(default = "default_tls")]
    pub imap_tls: String,
    #[serde(default)]
    pub smtp_host: String,
    #[serde(default = "default_smtp_port")]
    pub smtp_port: u16,
    #[serde(default = "default_tls")]
    pub smtp_tls: String,
    #[serde(default)]
    pub username: String,
    pub password: String,
}

/// Partial flag changes requested by the reading pane.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlagPatchInput {
    pub is_read: Option<bool>,
    pub is_starred: Option<bool>,
    pub is_answered: Option<bool>,
    pub is_deleted: Option<bool>,
}

#[tauri::command]
pub fn list_accounts(state: State<'_, AppState>) -> Result<Vec<Account>, String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    store.list_accounts().map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn add_account(app: AppHandle, input: AccountInput) -> Result<Account, String> {
    let email = input.email.trim().to_ascii_lowercase();
    if email.is_empty() || !email.contains('@') {
        return Err("请输入有效的邮箱地址".to_string());
    }
    let imap_host = input.imap_host.trim().to_string();
    if imap_host.is_empty() {
        return Err("请填写 IMAP 服务器地址".to_string());
    }
    if input.password.is_empty() {
        return Err("请填写密码或授权码".to_string());
    }

    let imap_tls = parse_tls(&input.imap_tls);
    let username = if input.username.trim().is_empty() {
        email.clone()
    } else {
        input.username.trim().to_string()
    };

    // Verify server reachability and credentials before writing anything.
    let mut probe = ImapConfig::new(
        imap_host.clone(),
        input.imap_port,
        username.clone(),
        input.password.clone(),
    );
    probe.tls = tls_mode(imap_tls);
    let conn = ImapConnection::connect(&probe)
        .await
        .map_err(|err| format!("无法登录邮箱：{err}"))?;
    let _ = conn.logout().await;

    credentials::save_password(&email, &input.password)?;
    // Switching this mailbox to password auth supersedes any OAuth session.
    let _ = credentials::delete_refresh_token(&email);
    let state = app.state::<AppState>();
    if let Ok(mut tokens) = state.oauth_tokens.lock() {
        tokens.remove(&email.to_ascii_lowercase());
    }
    let account = {
        let store = state.store.lock().map_err(|_| lock_error())?;
        store
            .upsert_account(&NewAccount {
                email,
                display_name: input.display_name.trim().to_string(),
                provider: input.provider.trim().to_string(),
                imap_host,
                imap_port: input.imap_port,
                imap_tls,
                smtp_host: input.smtp_host.trim().to_string(),
                smtp_port: input.smtp_port,
                smtp_tls: parse_tls(&input.smtp_tls),
                username,
            })
            .map_err(|err| err.to_string())?
    };

    state.supervisor.start(&app, account.id);
    Ok(account)
}

#[tauri::command]
pub fn remove_account(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: i64,
) -> Result<(), String> {
    state.supervisor.stop(account_id);
    let account = {
        let store = state.store.lock().map_err(|_| lock_error())?;
        store
            .get_account(account_id)
            .map_err(|err| err.to_string())?
    };
    let Some(account) = account else {
        return Err("账号不存在".to_string());
    };
    let _ = credentials::delete_password(&account.email);
    let _ = credentials::delete_refresh_token(&account.email);
    if let Ok(mut tokens) = state.oauth_tokens.lock() {
        tokens.remove(&account.email.to_ascii_lowercase());
    }
    {
        let store = state.store.lock().map_err(|_| lock_error())?;
        store
            .delete_account(account_id)
            .map_err(|err| err.to_string())?;
    }
    crate::badge::refresh(&app);
    Ok(())
}

#[tauri::command]
pub fn list_folders(state: State<'_, AppState>, account_id: i64) -> Result<Vec<Folder>, String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    store
        .list_folders(account_id)
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub fn list_messages(
    state: State<'_, AppState>,
    folder_id: i64,
    limit: Option<u32>,
    offset: Option<u32>,
) -> Result<Vec<Message>, String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    store
        .list_messages(
            folder_id,
            limit.unwrap_or(100).min(500),
            offset.unwrap_or(0),
        )
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub fn list_thread_messages(
    state: State<'_, AppState>,
    thread_id: i64,
) -> Result<Vec<Message>, String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    store
        .list_thread_messages(thread_id, 200)
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub fn get_message(state: State<'_, AppState>, message_id: i64) -> Result<Option<Message>, String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    store.get_message(message_id).map_err(|err| err.to_string())
}

/// Return the cached body, fetching and parsing it from the server on demand.
#[tauri::command]
pub async fn get_message_body(
    app: AppHandle,
    message_id: i64,
) -> Result<Option<MessageBody>, String> {
    let state = app.state::<AppState>();
    let (message, folder, account) = {
        let store = state.store.lock().map_err(|_| lock_error())?;
        let Some(message) = store
            .get_message(message_id)
            .map_err(|err| err.to_string())?
        else {
            return Ok(None);
        };
        if message.body_fetched
            && let Some(body) = store.get_body(message_id).map_err(|err| err.to_string())?
        {
            return Ok(Some(body));
        }
        let folder = store
            .get_folder(message.folder_id)
            .map_err(|err| err.to_string())?;
        let account = store
            .get_account(message.account_id)
            .map_err(|err| err.to_string())?;
        (message, folder, account)
    };
    let (Some(folder), Some(account)) = (folder, account) else {
        return Err("本地缺少这封邮件所在的文件夹信息".to_string());
    };

    // Serialise on-demand fetches so rapid browsing cannot open a burst of
    // IMAP connections, and re-check the cache in case the previous fetch
    // already saved this body while we waited.
    let _fetch_guard = state.body_fetch.lock().await;
    {
        let store = state.store.lock().map_err(|_| lock_error())?;
        let fresh = store
            .get_message(message_id)
            .map_err(|err| err.to_string())?;
        if fresh.as_ref().is_some_and(|item| item.body_fetched)
            && let Some(body) = store.get_body(message_id).map_err(|err| err.to_string())?
        {
            return Ok(Some(body));
        }
    }

    let secret = crate::oauth_runtime::secret_for(&app, &account).await?;

    let mut conn = ImapConnection::connect(&imap_config_for(&account, &secret))
        .await
        .map_err(|err| format!("连接失败：{err}"))?;
    conn.select(&folder.name)
        .await
        .map_err(|err| format!("选择文件夹失败：{err}"))?;
    let raw = conn
        .fetch_raw(message.uid)
        .await
        .map_err(|err| format!("拉取正文失败：{err}"))?;
    let _ = conn.logout().await;
    let Some(raw) = raw else {
        return Err("服务器上找不到这封邮件（可能已被移动或删除）".to_string());
    };

    let parsed = parse_message(&raw);
    let state = app.state::<AppState>();
    let blob_dir = state.blob_dir.clone();
    let store = state.store.lock().map_err(|_| lock_error())?;
    store
        .save_raw_source(message_id, &raw)
        .map_err(|err| err.to_string())?;
    store
        .save_parsed_body(message_id, &parsed, &blob_dir)
        .map_err(|err| err.to_string())?;
    store.get_body(message_id).map_err(|err| err.to_string())
}

#[tauri::command]
pub fn search_messages(
    state: State<'_, AppState>,
    query: String,
    account_id: Option<i64>,
    folder_id: Option<i64>,
    limit: Option<u32>,
) -> Result<Vec<Message>, String> {
    let scope = if let Some(folder_id) = folder_id {
        SearchScope::Folder(folder_id)
    } else if let Some(account_id) = account_id {
        SearchScope::Account(account_id)
    } else {
        SearchScope::All
    };
    let store = state.store.lock().map_err(|_| lock_error())?;
    store
        .search_messages(scope, &query, limit.unwrap_or(200).min(500))
        .map_err(|err| err.to_string())
}

/// Update flags locally, then push the change to the server best-effort.
#[tauri::command]
pub async fn set_message_flags(
    app: AppHandle,
    message_id: i64,
    patch: FlagPatchInput,
) -> Result<bool, String> {
    let state = app.state::<AppState>();
    let (message, folder, account) = {
        let store = state.store.lock().map_err(|_| lock_error())?;
        let updated = store
            .apply_flag_patch(
                message_id,
                &FlagPatch {
                    is_read: patch.is_read,
                    is_starred: patch.is_starred,
                    is_answered: patch.is_answered,
                    is_deleted: patch.is_deleted,
                    flags: None,
                },
            )
            .map_err(|err| err.to_string())?;
        if !updated {
            return Ok(false);
        }
        let message = store
            .get_message(message_id)
            .map_err(|err| err.to_string())?;
        let folder = message
            .as_ref()
            .and_then(|item| store.get_folder(item.folder_id).ok().flatten());
        let account = message
            .as_ref()
            .and_then(|item| store.get_account(item.account_id).ok().flatten());
        (message, folder, account)
    };

    if let (Some(message), Some(folder), Some(account)) = (message, folder, account)
        && let Ok(secret) = crate::oauth_runtime::secret_for(&app, &account).await
        && let Ok(mut conn) = ImapConnection::connect(&imap_config_for(&account, &secret)).await
        && conn.select(&folder.name).await.is_ok()
    {
        let mut add: Vec<&str> = Vec::new();
        let mut remove: Vec<&str> = Vec::new();
        match patch.is_read {
            Some(true) => add.push("\\Seen"),
            Some(false) => remove.push("\\Seen"),
            None => {}
        }
        match patch.is_starred {
            Some(true) => add.push("\\Flagged"),
            Some(false) => remove.push("\\Flagged"),
            None => {}
        }
        match patch.is_answered {
            Some(true) => add.push("\\Answered"),
            Some(false) => remove.push("\\Answered"),
            None => {}
        }
        let uid_set = message.uid.to_string();
        if !add.is_empty() {
            let _ = conn.store_flags(&uid_set, FlagMode::Add, &add).await;
        }
        if !remove.is_empty() {
            let _ = conn.store_flags(&uid_set, FlagMode::Remove, &remove).await;
        }
        let _ = conn.logout().await;
    }
    crate::badge::refresh(&app);
    Ok(true)
}

/// Unread message counts per folder (sidebar badges and tray counter).
#[tauri::command]
pub fn unread_counts(state: State<'_, AppState>) -> Result<Vec<FolderUnread>, String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    store.unread_counts().map_err(|err| err.to_string())
}

/// Persist the interface language so desktop notifications match the UI.
#[tauri::command]
pub fn set_ui_language(state: State<'_, AppState>, locale: String) -> Result<(), String> {
    let normalized = if locale.trim().to_ascii_lowercase().starts_with("zh") {
        "zh-CN"
    } else {
        "en-US"
    };
    let store = state.store.lock().map_err(|_| lock_error())?;
    store
        .set_setting("ui_language", normalized)
        .map_err(|err| err.to_string())
}

/// Restart the sync task for one account (e.g. the user pressed "refresh").
#[tauri::command]
pub fn sync_account(app: AppHandle, account_id: i64) {
    let state = app.state::<AppState>();
    state.supervisor.start(&app, account_id);
}

/// Provider preset for the "add account" wizard (single source of truth: `mail-core`).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderPresetDto {
    pub id: String,
    pub label_zh: String,
    pub label_en: String,
    pub imap_host: String,
    pub imap_port: u16,
    pub imap_tls: String,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub smtp_tls: String,
    pub auth_note_zh: String,
    pub auth_note_en: String,
    /// Web page where the user creates an authorisation code / app password
    /// (empty for custom IMAP).
    pub auth_help_url: String,
}

/// Where to obtain an authorisation code / app password for a preset.
fn auth_help_url(preset: ProviderPreset) -> &'static str {
    match preset {
        ProviderPreset::Qq => "https://help.mail.qq.com/detail/106/985",
        ProviderPreset::Net163 => "https://mail.163.com/",
        ProviderPreset::Net126 => "https://mail.126.com/",
        ProviderPreset::Gmail => "https://myaccount.google.com/apppasswords",
        ProviderPreset::Icloud => "https://account.apple.com/account/manage",
        ProviderPreset::Generic => "",
    }
}

fn preset_id(preset: ProviderPreset) -> &'static str {
    match preset {
        ProviderPreset::Qq => "qq",
        ProviderPreset::Net163 => "net163",
        ProviderPreset::Net126 => "net126",
        ProviderPreset::Gmail => "gmail",
        ProviderPreset::Icloud => "icloud",
        ProviderPreset::Generic => "generic",
    }
}

fn endpoint_tls(tls: EndpointTls) -> &'static str {
    match tls {
        EndpointTls::Implicit => "implicit",
        EndpointTls::StartTls => "starttls",
    }
}

fn preset_dto(preset: ProviderPreset) -> ProviderPresetDto {
    let ProviderInfo {
        label_zh,
        label_en,
        imap,
        smtp,
        auth_note_zh,
        auth_note_en,
        ..
    } = preset.info();
    ProviderPresetDto {
        id: preset_id(preset).to_string(),
        label_zh: label_zh.to_string(),
        label_en: label_en.to_string(),
        imap_host: imap.host.to_string(),
        imap_port: imap.port,
        imap_tls: endpoint_tls(imap.tls).to_string(),
        smtp_host: smtp.host.to_string(),
        smtp_port: smtp.port,
        smtp_tls: endpoint_tls(smtp.tls).to_string(),
        auth_note_zh: auth_note_zh.to_string(),
        auth_note_en: auth_note_en.to_string(),
        auth_help_url: auth_help_url(preset).to_string(),
    }
}

/// Every preset offered by the wizard, in display order.
#[tauri::command]
pub fn provider_presets() -> Vec<ProviderPresetDto> {
    ProviderPreset::ALL
        .iter()
        .copied()
        .map(preset_dto)
        .collect()
}

/// Pick the preset that matches an e-mail domain (used for the wizard default).
#[tauri::command]
pub fn guess_provider(email: String) -> ProviderPresetDto {
    preset_dto(ProviderPreset::guess_from_email(&email))
}

/// Attachment rows recorded for a message (metadata only, no bytes).
#[tauri::command]
pub fn list_attachments(
    state: State<'_, AppState>,
    message_id: i64,
) -> Result<Vec<Attachment>, String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    store
        .list_attachments(message_id)
        .map_err(|err| err.to_string())
}

/// Decoded bytes of one attachment as base64 (for `cid:` inline images).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentData {
    pub content_type: String,
    pub data_base64: String,
}

#[tauri::command]
pub fn get_attachment_data(
    state: State<'_, AppState>,
    message_id: i64,
    attachment_id: i64,
) -> Result<Option<AttachmentData>, String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    let Some(attachment) = store
        .list_attachments(message_id)
        .map_err(|err| err.to_string())?
        .into_iter()
        .find(|item| item.id == attachment_id)
    else {
        return Ok(None);
    };
    let path = mail_store::blob_path(&state.blob_dir, &attachment.sha256)
        .map_err(|err| err.to_string())?;
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.to_string()),
    };
    Ok(Some(AttachmentData {
        content_type: attachment.content_type,
        data_base64: base64::engine::general_purpose::STANDARD.encode(bytes),
    }))
}

/// Compose payload from the writing pane.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutgoingInput {
    pub account_id: i64,
    #[serde(default)]
    pub from_name: String,
    #[serde(default)]
    pub to: Vec<String>,
    #[serde(default)]
    pub cc: Vec<String>,
    #[serde(default)]
    pub bcc: Vec<String>,
    pub subject: String,
    #[serde(default)]
    pub text_body: String,
    #[serde(default)]
    pub html_body: Option<String>,
    #[serde(default)]
    pub in_reply_to: Option<String>,
    #[serde(default)]
    pub references: Option<String>,
    #[serde(default)]
    pub attachments: Vec<AttachmentInput>,
    /// Unix seconds for scheduled delivery (null = immediate / undo window).
    #[serde(default)]
    pub schedule_at: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentInput {
    pub filename: String,
    #[serde(default)]
    pub content_type: String,
    pub data_base64: String,
}

pub fn build_outgoing(account: &Account, input: &OutgoingInput) -> Result<OutgoingMessage, String> {
    let mut attachments = Vec::with_capacity(input.attachments.len());
    for attachment in &input.attachments {
        let data = base64::engine::general_purpose::STANDARD
            .decode(attachment.data_base64.trim())
            .map_err(|err| format!("附件 {} 解码失败：{err}", attachment.filename))?;
        let content_type = if attachment.content_type.trim().is_empty() {
            "application/octet-stream".to_string()
        } else {
            attachment.content_type.trim().to_string()
        };
        attachments.push(OutgoingAttachment {
            filename: attachment.filename.clone(),
            content_type,
            data,
        });
    }
    let from_name = if input.from_name.trim().is_empty() {
        account.display_name.clone()
    } else {
        input.from_name.trim().to_string()
    };
    Ok(OutgoingMessage {
        from_name,
        from_addr: account.email.clone(),
        to: input.to.clone(),
        cc: input.cc.clone(),
        bcc: input.bcc.clone(),
        subject: input.subject.clone(),
        text_body: input.text_body.clone(),
        html_body: input.html_body.clone(),
        in_reply_to: input.in_reply_to.clone(),
        references: input.references.clone(),
        attachments,
    })
}

/// Send a message through the account's SMTP server, then keep a copy in the
/// server-side Sent folder when one exists (best effort).
/// Result of `send_message`: when `queued_id` is set the message is stored
/// locally and will be delivered at its due time unless cancelled (undo send).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendResult {
    pub queued_id: Option<i64>,
    pub undo_seconds: u32,
}

#[tauri::command]
pub async fn send_message(
    app: AppHandle,
    input: OutgoingInput,
    undo_seconds: Option<u32>,
) -> Result<SendResult, String> {
    let now = crate::send_queue::now_unix();
    let undo_seconds = undo_seconds.unwrap_or(0);
    if let Some(schedule_at) = input.schedule_at {
        if schedule_at <= now {
            return Err("定时发送时间必须晚于当前时间".to_string());
        }
        let id = crate::send_queue::enqueue(&app, &input, schedule_at)?;
        return Ok(SendResult {
            queued_id: Some(id),
            undo_seconds: 0,
        });
    }
    if undo_seconds > 0 {
        let id = crate::send_queue::enqueue(&app, &input, now + i64::from(undo_seconds))?;
        return Ok(SendResult {
            queued_id: Some(id),
            undo_seconds,
        });
    }
    crate::send_queue::deliver_message(&app, &input).await?;
    Ok(SendResult {
        queued_id: None,
        undo_seconds: 0,
    })
}

#[tauri::command]
pub fn cancel_pending_send(app: AppHandle, id: i64) -> Result<bool, String> {
    crate::send_queue::cancel(&app, id)
}

/// Composer extras (signatures, templates, undo window) stored as JSON in `settings`.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComposeSettings {
    #[serde(default)]
    pub signatures: Vec<mail_store::Signature>,
    #[serde(default)]
    pub templates: Vec<mail_store::MessageTemplate>,
    #[serde(default)]
    pub default_signature_id: Option<String>,
    #[serde(default = "default_undo_seconds")]
    pub undo_seconds: u32,
}

fn default_undo_seconds() -> u32 {
    5
}

#[tauri::command]
pub fn get_compose_settings(state: State<'_, AppState>) -> Result<ComposeSettings, String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    let read = |key: &str| -> Result<Option<String>, String> {
        store.get_setting(key).map_err(|err| err.to_string())
    };
    let signatures = read("signatures")?
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    let templates = read("templates")?
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    let default_signature_id = read("default_signature_id")?.filter(|s| !s.is_empty());
    let undo_seconds = read("undo_seconds")?
        .and_then(|raw| raw.parse::<u32>().ok())
        .unwrap_or_else(default_undo_seconds);
    Ok(ComposeSettings {
        signatures,
        templates,
        default_signature_id,
        undo_seconds,
    })
}

#[tauri::command]
pub fn set_compose_settings(
    state: State<'_, AppState>,
    settings: ComposeSettings,
) -> Result<(), String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    store
        .set_setting(
            "signatures",
            &serde_json::to_string(&settings.signatures).map_err(|e| e.to_string())?,
        )
        .map_err(|err| err.to_string())?;
    store
        .set_setting(
            "templates",
            &serde_json::to_string(&settings.templates).map_err(|e| e.to_string())?,
        )
        .map_err(|err| err.to_string())?;
    store
        .set_setting(
            "default_signature_id",
            settings.default_signature_id.as_deref().unwrap_or(""),
        )
        .map_err(|err| err.to_string())?;
    store
        .set_setting("undo_seconds", &settings.undo_seconds.to_string())
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub fn list_contacts(
    state: State<'_, AppState>,
    limit: Option<u32>,
) -> Result<Vec<(String, String)>, String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    store
        .list_contacts(limit.unwrap_or(100).min(500))
        .map_err(|err| err.to_string())
}

/// Save the compose content as a draft in the server-side Drafts folder.
#[tauri::command]
pub async fn save_draft(app: AppHandle, input: OutgoingInput) -> Result<(), String> {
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
    let drafts = folders
        .iter()
        .find(|folder| folder.role.as_deref() == Some("drafts"))
        .ok_or_else(|| "未找到草稿箱文件夹".to_string())?;
    let secret = crate::oauth_runtime::secret_for(&app, &account).await?;
    let message = build_outgoing(&account, &input)?;
    let raw_email = smtp::build_draft(&message).map_err(|err| format!("无法生成草稿：{err}"))?;
    let raw = raw_email.formatted();

    let mut conn = ImapConnection::connect(&imap_config_for(&account, &secret))
        .await
        .map_err(|err| format!("连接失败：{err}"))?;
    conn.append_message(&drafts.name, Some("(\\Draft \\Seen)"), None, &raw)
        .await
        .map_err(|err| format!("保存草稿失败：{err}"))?;
    let _ = conn.logout().await;
    Ok(())
}

/// All enhancement switches (each can be turned off with no residue).
#[tauri::command]
pub fn get_features(state: State<'_, AppState>) -> Result<HashMap<String, bool>, String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    mail_store::flags::get_flags(&store).map_err(|err| err.to_string())
}

#[tauri::command]
pub fn set_feature(
    state: State<'_, AppState>,
    key: String,
    enabled: bool,
) -> Result<HashMap<String, bool>, String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    mail_store::flags::set_flag(&store, &key, enabled).map_err(|err| err.to_string())?;
    mail_store::flags::get_flags(&store).map_err(|err| err.to_string())
}

/// Incoming rules and block/allow lists (applied on insert when `rules` is on).
#[tauri::command]
pub fn list_rules(state: State<'_, AppState>) -> Result<Vec<mail_store::Rule>, String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    store.list_rules().map_err(|err| err.to_string())
}

#[tauri::command]
pub fn add_rule(
    state: State<'_, AppState>,
    input: mail_store::NewRule,
) -> Result<mail_store::Rule, String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    store.add_rule(&input).map_err(|err| err.to_string())
}

#[tauri::command]
pub fn set_rule_enabled(
    state: State<'_, AppState>,
    rule_id: i64,
    enabled: bool,
) -> Result<bool, String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    store
        .set_rule_enabled(rule_id, enabled)
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub fn delete_rule(state: State<'_, AppState>, rule_id: i64) -> Result<bool, String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    store.delete_rule(rule_id).map_err(|err| err.to_string())
}

#[tauri::command]
pub fn get_pattern_list(state: State<'_, AppState>, key: String) -> Result<Vec<String>, String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    store.get_pattern_list(&key).map_err(|err| err.to_string())
}

#[tauri::command]
pub fn set_pattern_list(
    state: State<'_, AppState>,
    key: String,
    patterns: Vec<String>,
) -> Result<(), String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    store
        .set_pattern_list(&key, &patterns)
        .map_err(|err| err.to_string())
}

/// Saved searches / smart folders and custom single-key shortcuts.
#[tauri::command]
pub fn list_saved_searches(
    state: State<'_, AppState>,
) -> Result<Vec<mail_store::SavedSearch>, String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    store.list_saved_searches().map_err(|err| err.to_string())
}

#[tauri::command]
pub fn add_saved_search(
    state: State<'_, AppState>,
    name: String,
    query: String,
) -> Result<mail_store::SavedSearch, String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    store
        .add_saved_search(&name, &query)
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub fn delete_saved_search(state: State<'_, AppState>, id: i64) -> Result<bool, String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    store.delete_saved_search(id).map_err(|err| err.to_string())
}

#[tauri::command]
pub fn get_shortcuts(state: State<'_, AppState>) -> Result<HashMap<String, String>, String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    Ok(store
        .get_setting("shortcuts")
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default())
}

#[tauri::command]
pub fn set_shortcuts(
    state: State<'_, AppState>,
    shortcuts: HashMap<String, String>,
) -> Result<(), String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    store
        .set_setting(
            "shortcuts",
            &serde_json::to_string(&shortcuts).map_err(|e| e.to_string())?,
        )
        .map_err(|err| err.to_string())
}

/// Exported file payload (UTF-8 bytes base64-encoded for IPC).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    pub filename: String,
    pub mime: String,
    pub data_base64: String,
}

fn safe_export_stem(subject: &str, id: i64) -> String {
    let stem: String = subject
        .chars()
        .map(|ch| {
            if ch.is_alphanumeric() || matches!(ch, '-' | '_' | ' ') {
                ch
            } else {
                '_'
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .trim_matches('_')
        .chars()
        .take(48)
        .collect::<String>()
        .trim_end_matches('_')
        .to_string();
    if stem.is_empty() {
        format!("message-{id}")
    } else {
        stem
    }
}

/// Export one message as `.eml`, `.html` or `.md` (PDF is produced via print).
#[tauri::command]
pub fn export_message(
    state: State<'_, AppState>,
    message_id: i64,
    format: String,
) -> Result<ExportResult, String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    let message = store
        .get_message(message_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| "邮件不存在".to_string())?;
    let body = store.get_body(message_id).map_err(|err| err.to_string())?;
    let raw = store
        .get_raw_source(message_id)
        .map_err(|err| err.to_string())?;
    let stem = safe_export_stem(&message.subject, message_id);
    let from = if message.from_name.trim().is_empty() {
        message.from_addr.clone()
    } else {
        format!("{} <{}>", message.from_name, message.from_addr)
    };
    let to = message.to_addrs.join(", ");
    let date = message.date_ts.max(message.internal_date);

    let (filename, mime, bytes) = match format.to_ascii_lowercase().as_str() {
        "eml" => {
            let content = if let Some(raw) = raw {
                raw
            } else {
                let plain = body
                    .as_ref()
                    .and_then(|item| item.text_plain.as_deref())
                    .map(str::to_string)
                    .or_else(|| {
                        body.as_ref()
                            .and_then(|item| item.html_clean.as_deref())
                            .map(mail_core::html::html_to_plain)
                    })
                    .unwrap_or_default();
                let mut out = format!(
                    "From: {from}\r\nTo: {to}\r\nSubject: {}\r\nDate: {date}\r\n",
                    message.subject
                );
                if let Some(id) = &message.message_id {
                    out.push_str(&format!("Message-ID: <{id}>\r\n"));
                }
                out.push_str(
                    "MIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\n",
                );
                out.push_str(&plain);
                out.into_bytes()
            };
            (format!("{stem}.eml"), "message/rfc822".to_string(), content)
        }
        "html" => {
            let inner = body
                .as_ref()
                .and_then(|item| item.html_clean.as_deref())
                .map(str::to_string)
                .unwrap_or_else(|| {
                    let plain = body
                        .as_ref()
                        .and_then(|item| item.text_plain.as_deref())
                        .unwrap_or("");
                    format!("<pre>{}</pre>", mail_core::html::escape_text(plain))
                });
            let html = format!(
                "<!doctype html><html lang=\"zh\"><head><meta charset=\"utf-8\">                 <title>{subject}</title><style>body{{background:#fbf9f4;color:#1e1c19;                 font-family:serif;max-width:720px;margin:40px auto;padding:0 24px;line-height:1.75}}                 header{{border-bottom:1px solid #ddd4c4;padding-bottom:12px;margin-bottom:24px;                 font-family:sans-serif;font-size:13px;color:#5e584f}}h1{{font-size:22px;font-weight:400;                 margin:0 0 8px}}</style></head><body><header><h1>{subject}</h1>                 <div>From: {from}</div><div>To: {to}</div></header>{inner}</body></html>",
                subject = mail_core::html::escape_text(&message.subject),
                from = mail_core::html::escape_text(&from),
                to = mail_core::html::escape_text(&to),
            );
            (
                format!("{stem}.html"),
                "text/html; charset=utf-8".to_string(),
                html.into_bytes(),
            )
        }
        "md" => {
            let plain = body
                .as_ref()
                .and_then(|item| item.text_plain.as_deref())
                .map(str::to_string)
                .unwrap_or_else(|| {
                    body.as_ref()
                        .and_then(|item| item.html_clean.as_deref())
                        .map(mail_core::html::html_to_plain)
                        .unwrap_or_default()
                });
            let md = format!(
                "# {}\n\n- From: {from}\n- To: {to}\n- Date: {date}\n\n{plain}\n",
                message.subject
            );
            (
                format!("{stem}.md"),
                "text/markdown; charset=utf-8".to_string(),
                md.into_bytes(),
            )
        }
        _ => return Err("不支持的导出格式".to_string()),
    };
    Ok(ExportResult {
        filename,
        mime,
        data_base64: base64::engine::general_purpose::STANDARD.encode(bytes),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_stem_keeps_unicode_and_strips_path_separators() {
        assert_eq!(
            safe_export_stem("Q4 季度经营分析会：材料与议程", 7),
            "Q4-季度经营分析会_材料与议程"
        );
        assert_eq!(safe_export_stem("../etc/passwd", 7), "etc_passwd");
        assert_eq!(safe_export_stem("///", 42), "message-42");
        assert_eq!(safe_export_stem("合同修订稿 v3", 9), "合同修订稿-v3");
        assert_eq!(safe_export_stem(&"财".repeat(60), 9).chars().count(), 48);
    }
}
