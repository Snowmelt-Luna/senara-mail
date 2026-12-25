//! Shared application state and the lock-per-call `SyncSink` adapter.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use mail_core::sync::{SyncError, SyncSink, SyncedHeader};
use mail_store::Store;

use crate::oauth_runtime::CachedAccessToken;
use crate::sync_runtime::SyncSupervisor;

pub struct AppState {
    pub store: Mutex<Store>,
    #[allow(dead_code)]
    pub data_dir: PathBuf,
    pub blob_dir: PathBuf,
    pub supervisor: SyncSupervisor,
    /// Serialises on-demand IMAP body fetches so rapid message browsing does
    /// not open many concurrent connections and trip provider rate limits.
    pub body_fetch: tokio::sync::Mutex<()>,
    /// In-memory OAuth access tokens keyed by lower-cased account e-mail.
    /// Never persisted: long-lived refresh tokens live in the OS keyring.
    pub oauth_tokens: Mutex<HashMap<String, CachedAccessToken>>,
}

/// User-facing error when the local store mutex is poisoned.
pub fn lock_error() -> String {
    "本地存储暂时不可用，请稍后重试".to_string()
}

/// `SyncSink` over the shared store: locks the mutex for the duration of each
/// individual sink call only, so the guard is never held across an await point.
pub struct SharedSink<'a> {
    store: &'a Mutex<Store>,
}

impl<'a> SharedSink<'a> {
    pub fn new(store: &'a Mutex<Store>) -> Self {
        Self { store }
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'a, Store>, SyncError> {
        self.store
            .lock()
            .map_err(|_| SyncError::Sink("local store lock poisoned".to_string()))
    }
}

impl SyncSink for SharedSink<'_> {
    fn apply_batch(&mut self, folder_id: i64, batch: &[SyncedHeader]) -> Result<usize, SyncError> {
        SyncSink::apply_batch(&mut *self.lock()?, folder_id, batch)
    }

    fn reset_folder(&mut self, folder_id: i64) -> Result<(), SyncError> {
        SyncSink::reset_folder(&mut *self.lock()?, folder_id)
    }

    fn set_cursor(
        &mut self,
        folder_id: i64,
        uid_validity: Option<u32>,
        last_uid: u32,
    ) -> Result<(), SyncError> {
        SyncSink::set_cursor(&mut *self.lock()?, folder_id, uid_validity, last_uid)
    }
}
