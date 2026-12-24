//! OS keyring access for account credentials.
//!
//! Secrets are stored in the platform credential store (Windows Credential
//! Manager, macOS Keychain, Secret Service on Linux) and keyed by account
//! e-mail. They never touch the SQLite database or logs.

/// Service name used for every credential entry.
const SERVICE: &str = "com.senaramail.app";

/// Store (or replace) the password / authorisation code for `email`.
pub fn save_password(email: &str, password: &str) -> Result<(), String> {
    let entry =
        keyring::Entry::new(SERVICE, email).map_err(|err| format!("系统凭据库不可用：{err}"))?;
    entry
        .set_password(password)
        .map_err(|err| format!("无法保存凭据：{err}"))
}

/// Load the stored credential. `Ok(None)` means no entry exists for `email`.
pub fn load_password(email: &str) -> Result<Option<String>, String> {
    let entry =
        keyring::Entry::new(SERVICE, email).map_err(|err| format!("系统凭据库不可用：{err}"))?;
    match entry.get_password() {
        Ok(password) => Ok(Some(password)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(err) => Err(format!("无法读取凭据：{err}")),
    }
}

/// Remove the stored credential. Deleting a missing entry is not an error.
pub fn delete_password(email: &str) -> Result<(), String> {
    let entry =
        keyring::Entry::new(SERVICE, email).map_err(|err| format!("系统凭据库不可用：{err}"))?;
    match entry.delete_credential() {
        Ok(()) => Ok(()),
        Err(keyring::Error::NoEntry) => Ok(()),
        Err(err) => Err(format!("无法删除凭据：{err}")),
    }
}
