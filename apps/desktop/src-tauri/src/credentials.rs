//! OS keyring access for account credentials.
//!
//! Secrets are stored in the platform credential store (Windows Credential
//! Manager, macOS Keychain, Secret Service on Linux) and keyed by account
//! e-mail address. They never touch the SQLite database or logs:
//! - password / authorisation-code accounts: entry keyed by the e-mail;
//! - OAuth accounts: the long-lived refresh token, keyed `oauth:<email>`
//!   (the short-lived access token only lives in memory).

/// Service name used for the password / authorisation code entry (unchanged
/// from v1.0 so existing accounts keep working after upgrading).
const SERVICE: &str = "com.senaramail.app";

/// Prefix for OAuth refresh-token entries.
const REFRESH_PREFIX: &str = "oauth:";

fn entry(key: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, key).map_err(|err| format!("系统凭据库不可用：{err}"))
}

fn save_secret(key: &str, secret: &str) -> Result<(), String> {
    entry(key)?
        .set_password(secret)
        .map_err(|err| format!("无法保存凭据：{err}"))
}

fn load_secret(key: &str) -> Result<Option<String>, String> {
    match entry(key)?.get_password() {
        Ok(secret) => Ok(Some(secret)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(err) => Err(format!("无法读取凭据：{err}")),
    }
}

fn delete_secret(key: &str) -> Result<(), String> {
    match entry(key)?.delete_credential() {
        Ok(()) => Ok(()),
        Err(keyring::Error::NoEntry) => Ok(()),
        Err(err) => Err(format!("无法删除凭据：{err}")),
    }
}

fn refresh_key(email: &str) -> String {
    format!("{REFRESH_PREFIX}{}", email.trim().to_ascii_lowercase())
}

/// Store (or replace) the password / authorisation code for `email`.
pub fn save_password(email: &str, password: &str) -> Result<(), String> {
    save_secret(email, password)
}

/// Load the stored credential. `Ok(None)` means no entry exists for `email`.
pub fn load_password(email: &str) -> Result<Option<String>, String> {
    load_secret(email)
}

/// Remove the stored credential. Deleting a missing entry is not an error.
pub fn delete_password(email: &str) -> Result<(), String> {
    delete_secret(email)
}

/// Store (or replace) the OAuth refresh token for `email`.
pub fn save_refresh_token(email: &str, token: &str) -> Result<(), String> {
    save_secret(&refresh_key(email), token)
}

/// Load the OAuth refresh token for `email`, if the account has authorised.
pub fn load_refresh_token(email: &str) -> Result<Option<String>, String> {
    load_secret(&refresh_key(email))
}

/// Remove the stored OAuth refresh token for `email`.
pub fn delete_refresh_token(email: &str) -> Result<(), String> {
    delete_secret(&refresh_key(email))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_tokens_use_a_separate_namespaced_key() {
        assert_eq!(refresh_key("Alice@Example.com"), "oauth:alice@example.com");
        assert_ne!(refresh_key("alice@example.com"), "alice@example.com");
    }
}
