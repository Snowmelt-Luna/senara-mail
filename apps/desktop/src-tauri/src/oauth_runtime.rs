//! OAuth 2.0 sign-in runtime for Gmail / Google Workspace and Outlook /
//! Microsoft 365.
//!
//! Sign-in opens the system browser (RFC 8252), receives the authorization
//! code on a one-shot loopback listener inside `mail-core::oauth`, exchanges
//! it with PKCE, verifies IMAP access with `AUTHENTICATE XOAUTH2`, and stores
//! the refresh token in the OS keyring. Short-lived access tokens are cached
//! in memory and refreshed automatically before they expire.
//!
//! Client ids come from compiled built-in defaults (a project-owned desktop
//! OAuth app) or, when the user supplies their own, from the `settings` table
//! (`oauth_google_client_id`, `oauth_google_client_secret`,
//! `oauth_microsoft_client_id`). Overrides in settings take precedence.

use std::time::{SystemTime, UNIX_EPOCH};

use mail_core::imap::{ImapConfig, ImapConnection};
use mail_core::oauth::{self, Identity, OAuthError, OAuthProvider, TokenBundle};
use mail_store::{Account, NewAccount, TlsSetting};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;

use crate::credentials;
use crate::state::{AppState, lock_error};

// ---------------------------------------------------------------------------
// Built-in desktop OAuth applications (compiled defaults)
// ---------------------------------------------------------------------------

/// Built-in Google "Desktop app" OAuth client id (empty = not configured;
/// users then supply their own in Settings → OAuth applications).
pub const BUILTIN_GOOGLE_CLIENT_ID: &str = "";
/// Built-in Google "Desktop app" client secret (Google requires it for the
/// token exchange; desktop clients cannot keep secrets confidential).
pub const BUILTIN_GOOGLE_CLIENT_SECRET: &str = "";
/// Built-in Microsoft Entra "Mobile and desktop applications" client id
/// (public client, no secret).
pub const BUILTIN_MICROSOFT_CLIENT_ID: &str = "";

const KEY_GOOGLE_CLIENT_ID: &str = "oauth_google_client_id";
const KEY_GOOGLE_CLIENT_SECRET: &str = "oauth_google_client_secret";
const KEY_MICROSOFT_CLIENT_ID: &str = "oauth_microsoft_client_id";

/// Refresh the access token this many seconds before it actually expires.
const EXPIRY_MARGIN_SECS: i64 = 60;

/// In-memory access-token cache entry (never persisted).
#[derive(Debug, Clone)]
pub struct CachedAccessToken {
    pub access_token: String,
    pub expires_at: i64,
}

/// OAuth application settings exposed to the settings UI.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OAuthConfigDto {
    pub google_client_id: String,
    pub google_client_secret: String,
    pub microsoft_client_id: String,
    /// Whether a compiled built-in client is available for the provider.
    pub builtin_google: bool,
    pub builtin_microsoft: bool,
    /// Whether sign-in can currently be attempted for the provider.
    pub google_ready: bool,
    pub microsoft_ready: bool,
}

/// Input for [`set_oauth_config`]; empty strings clear the override.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OAuthConfigInput {
    #[serde(default)]
    pub google_client_id: String,
    #[serde(default)]
    pub google_client_secret: String,
    #[serde(default)]
    pub microsoft_client_id: String,
}

/// One sign-in provider shown in the account wizard.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OAuthProviderDto {
    pub id: &'static str,
    pub label: &'static str,
    pub description_zh: &'static str,
    pub description_en: &'static str,
    pub configured: bool,
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

fn setting(store: &mail_store::Store, key: &str) -> Option<String> {
    store
        .get_setting(key)
        .ok()
        .flatten()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn builtin_client(provider: OAuthProvider) -> Option<(String, Option<String>)> {
    let non_empty = |value: &str| {
        let trimmed = value.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    };
    match provider {
        OAuthProvider::Google => {
            let id = non_empty(BUILTIN_GOOGLE_CLIENT_ID)?;
            let secret = non_empty(BUILTIN_GOOGLE_CLIENT_SECRET);
            Some((id, secret))
        }
        OAuthProvider::Microsoft => Some((non_empty(BUILTIN_MICROSOFT_CLIENT_ID)?, None)),
    }
}

/// Effective OAuth client for `provider`: settings override, else built-in.
pub fn client_for(
    store: &mail_store::Store,
    provider: OAuthProvider,
) -> Option<(String, Option<String>)> {
    let override_id = match provider {
        OAuthProvider::Google => setting(store, KEY_GOOGLE_CLIENT_ID),
        OAuthProvider::Microsoft => setting(store, KEY_MICROSOFT_CLIENT_ID),
    };
    if let Some(id) = override_id {
        let secret = match provider {
            OAuthProvider::Google => {
                if let Some(secret) = setting(store, KEY_GOOGLE_CLIENT_SECRET) {
                    Some(secret)
                } else if builtin_client(OAuthProvider::Google)
                    .is_some_and(|(builtin_id, _)| builtin_id == id)
                {
                    builtin_client(OAuthProvider::Google).and_then(|(_, secret)| secret)
                } else {
                    None
                }
            }
            OAuthProvider::Microsoft => None,
        };
        return Some((id, secret));
    }
    builtin_client(provider)
}

fn config_dto(store: &mail_store::Store) -> OAuthConfigDto {
    OAuthConfigDto {
        google_client_id: setting(store, KEY_GOOGLE_CLIENT_ID).unwrap_or_default(),
        google_client_secret: setting(store, KEY_GOOGLE_CLIENT_SECRET).unwrap_or_default(),
        microsoft_client_id: setting(store, KEY_MICROSOFT_CLIENT_ID).unwrap_or_default(),
        builtin_google: builtin_client(OAuthProvider::Google).is_some(),
        builtin_microsoft: builtin_client(OAuthProvider::Microsoft).is_some(),
        google_ready: client_for(store, OAuthProvider::Google).is_some(),
        microsoft_ready: client_for(store, OAuthProvider::Microsoft).is_some(),
    }
}

fn provider_description(provider: OAuthProvider) -> (&'static str, &'static str) {
    match provider {
        OAuthProvider::Google => (
            "使用系统浏览器登录 Google 账号并授权 Gmail 收发信，无需应用专用密码。",
            "Sign in with Google in your system browser — no app password needed.",
        ),
        OAuthProvider::Microsoft => (
            "使用系统浏览器登录 Microsoft 账号（Outlook.com / Microsoft 365），无需密码。",
            "Sign in with Microsoft in your system browser (Outlook.com / Microsoft 365) — no password needed.",
        ),
    }
}

fn provider_configured(store: &mail_store::Store, provider: OAuthProvider) -> bool {
    client_for(store, provider).is_some()
}

// ---------------------------------------------------------------------------
// Token access (used by sync, send, drafts and flags)
// ---------------------------------------------------------------------------

/// Return a valid credential for `account`: the OAuth access token (refreshed
/// when close to expiry) or the stored password / authorisation code.
pub async fn secret_for(app: &AppHandle, account: &Account) -> Result<String, String> {
    if account.auth_kind == "oauth2" {
        access_token_for(app, account).await
    } else {
        credentials::load_password(&account.email)?
            .ok_or_else(|| "缺少账号凭据，请重新保存账号".to_string())
    }
}

/// Cached access token for an OAuth account, refreshing from the keyring
/// refresh token when needed.
pub async fn access_token_for(app: &AppHandle, account: &Account) -> Result<String, String> {
    let state = app.state::<AppState>();
    let email_key = account.email.trim().to_ascii_lowercase();
    if let Some(cached) = state
        .oauth_tokens
        .lock()
        .ok()
        .and_then(|map| map.get(&email_key).cloned())
        && cached.expires_at > now_unix() + EXPIRY_MARGIN_SECS
    {
        return Ok(cached.access_token);
    }

    let provider = account
        .oauth_provider
        .as_deref()
        .and_then(OAuthProvider::parse)
        .ok_or_else(|| "账号缺少 OAuth 服务商信息，请在 设置 → 账号 中重新授权".to_string())?;
    let (client_id, client_secret) = {
        let store = state.store.lock().map_err(|_| lock_error())?;
        client_for(&store, provider).ok_or_else(|| missing_client_message(provider))?
    };
    let refresh_token = credentials::load_refresh_token(&account.email)?
        .ok_or_else(|| "缺少 OAuth 刷新令牌，请在 设置 → 账号 中重新授权该账号".to_string())?;
    let bundle = oauth::refresh_access_token(
        provider,
        &client_id,
        client_secret.as_deref(),
        &refresh_token,
    )
    .await
    .map_err(|err| {
        format!(
            "OAuth 登录已失效，请重新授权：{}",
            describe_oauth_error(err)
        )
    })?;

    if let Some(rotated) = bundle.refresh_token.as_deref() {
        let _ = credentials::save_refresh_token(&account.email, rotated);
    }
    let expires_in = bundle
        .expires_in
        .unwrap_or(3600)
        .max(EXPIRY_MARGIN_SECS * 2);
    if let Ok(mut map) = state.oauth_tokens.lock() {
        map.insert(
            email_key,
            CachedAccessToken {
                access_token: bundle.access_token.clone(),
                expires_at: now_unix() + expires_in,
            },
        );
    }
    Ok(bundle.access_token)
}

// ---------------------------------------------------------------------------
// Browser sign-in flow
// ---------------------------------------------------------------------------

fn missing_client_message(provider: OAuthProvider) -> String {
    let name = match provider {
        OAuthProvider::Google => "Google",
        OAuthProvider::Microsoft => "Microsoft",
    };
    format!(
        "尚未配置 {} OAuth Client ID：请到「设置 → OAuth 应用」填入你自己的 Client ID 后重试；也可以改用密码 / 授权码 / 应用专用密码登录。",
        name
    )
}

fn describe_oauth_error(error: OAuthError) -> String {
    match error {
        OAuthError::Cancelled => "已取消登录".to_string(),
        OAuthError::BrowserTimeout => "等待浏览器登录超时，请重试".to_string(),
        OAuthError::StateMismatch => "登录回调校验失败，请重试".to_string(),
        other => other.to_string(),
    }
}

fn to_setting(mode: mail_core::imap::TlsMode) -> TlsSetting {
    match mode {
        mail_core::imap::TlsMode::Implicit => TlsSetting::Implicit,
        mail_core::imap::TlsMode::StartTls => TlsSetting::StartTls,
        mail_core::imap::TlsMode::None => TlsSetting::None,
    }
}

async fn run_flow(
    app: &AppHandle,
    provider: OAuthProvider,
    expected_email: Option<&str>,
) -> Result<(TokenBundle, Identity), String> {
    let (client_id, client_secret) = {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|_| lock_error())?;
        client_for(&store, provider).ok_or_else(|| missing_client_message(provider))?
    };
    let loopback = oauth::Loopback::bind()
        .await
        .map_err(|err| format!("无法启动本地登录回调：{err}"))?;
    let redirect_uri = loopback.redirect_uri();
    let pkce = oauth::generate_pkce().map_err(|err| err.to_string())?;
    let state_value = oauth::generate_state().map_err(|err| err.to_string())?;
    let auth_url = provider.auth_url(&client_id, &redirect_uri, &state_value, &pkce.challenge);
    app.opener()
        .open_url(auth_url, None::<&str>)
        .map_err(|err| format!("无法打开系统浏览器：{err}"))?;

    let code = loopback
        .wait_for_code(&state_value, oauth::BROWSER_TIMEOUT)
        .await
        .map_err(describe_oauth_error)?;
    let bundle = oauth::exchange_code(
        provider,
        &client_id,
        client_secret.as_deref(),
        &code,
        &pkce.verifier,
        &redirect_uri,
    )
    .await
    .map_err(|err| format!("换取登录令牌失败：{}", describe_oauth_error(err)))?;
    let id_token = bundle
        .id_token
        .as_deref()
        .ok_or_else(|| "登录结果缺少身份信息（id_token），请重试".to_string())?;
    let identity = oauth::identity_from_id_token(id_token)
        .ok_or_else(|| "无法从登录结果读取邮箱地址，请重试".to_string())?;
    if let Some(expected) = expected_email
        && !expected.eq_ignore_ascii_case(&identity.email)
    {
        return Err(format!(
            "登录的账号（{}）与待重新授权的账号（{}）不一致，请使用对应账号重新登录",
            identity.email, expected
        ));
    }
    Ok((bundle, identity))
}

async fn finalize_sign_in(
    app: &AppHandle,
    provider: OAuthProvider,
    bundle: TokenBundle,
    identity: Identity,
) -> Result<Account, String> {
    let refresh_token = bundle.refresh_token.clone().ok_or_else(|| {
        "服务商未返回刷新令牌（refresh token），请重试并在授权页允许离线访问".to_string()
    })?;
    let endpoints = provider.endpoints();

    // Verify IMAP access with XOAUTH2 before storing anything.
    let mut probe = ImapConfig::new(
        endpoints.imap_host,
        endpoints.imap_port,
        identity.email.clone(),
        bundle.access_token.clone(),
    )
    .with_oauth2();
    probe.tls = endpoints.imap_tls;
    let conn = ImapConnection::connect(&probe)
        .await
        .map_err(|err| format!("无法登录邮箱：{err}"))?;
    let _ = conn.logout().await;

    credentials::save_refresh_token(&identity.email, &refresh_token)?;
    // Drop any legacy password / authorisation code for the same mailbox.
    let _ = credentials::delete_password(&identity.email);

    let state = app.state::<AppState>();
    let existing = {
        let store = state.store.lock().map_err(|_| lock_error())?;
        store
            .list_accounts()
            .map_err(|err| err.to_string())?
            .into_iter()
            .find(|account| account.email.eq_ignore_ascii_case(&identity.email))
    };
    let display_name = existing
        .as_ref()
        .map(|account| account.display_name.trim().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| identity.display_name.clone());
    let new_account = NewAccount {
        email: identity.email.clone(),
        display_name,
        provider: provider.account_provider().to_string(),
        imap_host: endpoints.imap_host.to_string(),
        imap_port: endpoints.imap_port,
        imap_tls: to_setting(endpoints.imap_tls),
        smtp_host: endpoints.smtp_host.to_string(),
        smtp_port: endpoints.smtp_port,
        smtp_tls: to_setting(endpoints.smtp_tls),
        username: identity.email.clone(),
    };
    let account = {
        let store = state.store.lock().map_err(|_| lock_error())?;
        store
            .upsert_account_with_auth(&new_account, "oauth2", Some(provider.id()))
            .map_err(|err| err.to_string())?
    };
    let expires_in = bundle
        .expires_in
        .unwrap_or(3600)
        .max(EXPIRY_MARGIN_SECS * 2);
    if let Ok(mut map) = state.oauth_tokens.lock() {
        map.insert(
            identity.email.to_ascii_lowercase(),
            CachedAccessToken {
                access_token: bundle.access_token.clone(),
                expires_at: now_unix() + expires_in,
            },
        );
    }
    state.supervisor.start(app, account.id);
    crate::badge::refresh(app);
    Ok(account)
}

// ---------------------------------------------------------------------------
// Tauri commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn get_oauth_config(state: State<'_, AppState>) -> Result<OAuthConfigDto, String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    Ok(config_dto(&store))
}

#[tauri::command]
pub fn set_oauth_config(
    state: State<'_, AppState>,
    input: OAuthConfigInput,
) -> Result<OAuthConfigDto, String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    let pairs = [
        (KEY_GOOGLE_CLIENT_ID, input.google_client_id.trim()),
        (KEY_GOOGLE_CLIENT_SECRET, input.google_client_secret.trim()),
        (KEY_MICROSOFT_CLIENT_ID, input.microsoft_client_id.trim()),
    ];
    for (key, value) in pairs {
        store
            .set_setting(key, value)
            .map_err(|err| err.to_string())?;
    }
    Ok(config_dto(&store))
}

#[tauri::command]
pub fn oauth_providers(state: State<'_, AppState>) -> Result<Vec<OAuthProviderDto>, String> {
    let store = state.store.lock().map_err(|_| lock_error())?;
    Ok(OAuthProvider::ALL
        .iter()
        .copied()
        .map(|provider| {
            let (description_zh, description_en) = provider_description(provider);
            OAuthProviderDto {
                id: provider.id(),
                label: provider.label_zh(),
                description_zh,
                description_en,
                configured: provider_configured(&store, provider),
            }
        })
        .collect())
}

#[tauri::command]
pub async fn start_oauth_login(app: AppHandle, provider: String) -> Result<Account, String> {
    let provider =
        OAuthProvider::parse(&provider).ok_or_else(|| "不支持的登录服务商".to_string())?;
    let (bundle, identity) = run_flow(&app, provider, None).await?;
    finalize_sign_in(&app, provider, bundle, identity).await
}

#[tauri::command]
pub async fn reauth_oauth(app: AppHandle, account_id: i64) -> Result<Account, String> {
    let (account, provider) = {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|_| lock_error())?;
        let account = store
            .get_account(account_id)
            .map_err(|err| err.to_string())?
            .ok_or_else(|| "账号不存在".to_string())?;
        if account.auth_kind != "oauth2" {
            return Err("该账号使用密码 / 授权码登录，无需 OAuth 重新授权".to_string());
        }
        let provider = account
            .oauth_provider
            .as_deref()
            .and_then(OAuthProvider::parse)
            .ok_or_else(|| "账号缺少 OAuth 服务商信息".to_string())?;
        (account, provider)
    };
    let expected = account.email.clone();
    let (bundle, identity) = run_flow(&app, provider, Some(&expected)).await?;
    finalize_sign_in(&app, provider, bundle, identity).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_overrides_take_precedence_over_builtin() {
        let store = mail_store::Store::open_in_memory().unwrap();
        // With empty built-in constants and no override nothing is ready.
        if BUILTIN_GOOGLE_CLIENT_ID.trim().is_empty() {
            assert!(client_for(&store, OAuthProvider::Google).is_none());
            assert!(!config_dto(&store).google_ready);
        }

        store
            .set_setting(KEY_GOOGLE_CLIENT_ID, "  my-id.apps.googleusercontent.com ")
            .unwrap();
        let (id, secret) = client_for(&store, OAuthProvider::Google).unwrap();
        assert_eq!(id, "my-id.apps.googleusercontent.com");
        assert!(secret.is_none());

        store
            .set_setting(KEY_GOOGLE_CLIENT_SECRET, "my-secret")
            .unwrap();
        let (_, secret) = client_for(&store, OAuthProvider::Google).unwrap();
        assert_eq!(secret.as_deref(), Some("my-secret"));
        assert!(config_dto(&store).google_ready);

        // Microsoft ignores a client secret entirely (public client).
        store.set_setting(KEY_MICROSOFT_CLIENT_ID, "ms-id").unwrap();
        let (id, secret) = client_for(&store, OAuthProvider::Microsoft).unwrap();
        assert_eq!(id, "ms-id");
        assert!(secret.is_none());
        let dto = config_dto(&store);
        assert!(dto.microsoft_ready);
        assert_eq!(dto.microsoft_client_id, "ms-id");

        // Clearing the override falls back to the built-in default.
        store.set_setting(KEY_GOOGLE_CLIENT_ID, "").unwrap();
        let fallback = client_for(&store, OAuthProvider::Google);
        assert_eq!(
            fallback.is_some(),
            !BUILTIN_GOOGLE_CLIENT_ID.trim().is_empty()
        );
    }

    #[test]
    fn expired_cache_requires_refresh() {
        let cached = CachedAccessToken {
            access_token: "at".into(),
            expires_at: now_unix() - 1,
        };
        assert!(cached.expires_at <= now_unix() + EXPIRY_MARGIN_SECS);
        let fresh = CachedAccessToken {
            access_token: "at".into(),
            expires_at: now_unix() + EXPIRY_MARGIN_SECS + 5,
        };
        assert!(fresh.expires_at > now_unix() + EXPIRY_MARGIN_SECS);
    }

    #[test]
    fn oauth_errors_map_to_actionable_messages() {
        assert_eq!(describe_oauth_error(OAuthError::Cancelled), "已取消登录");
        assert!(describe_oauth_error(OAuthError::BrowserTimeout).contains("超时"));
        assert!(describe_oauth_error(OAuthError::StateMismatch).contains("校验失败"));
        let missing = missing_client_message(OAuthProvider::Microsoft);
        assert!(missing.contains("OAuth Client ID"));
    }
}
