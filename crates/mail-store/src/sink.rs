//! Adapter persisting headers fetched by `mail-core::sync` into this store.
//!
//! `Store` implements [`SyncSink`] so the sync engine can drive it directly
//! through `&mut dyn SyncSink`.

use mail_core::sync::{SyncError, SyncSink, SyncedHeader};

use crate::{NewMessage, Store, StoreError};

impl From<StoreError> for SyncError {
    fn from(error: StoreError) -> Self {
        SyncError::Sink(error.to_string())
    }
}

fn has_flag(flags: &[String], flag: &str) -> bool {
    flags.iter().any(|item| item.eq_ignore_ascii_case(flag))
}

impl SyncSink for Store {
    fn apply_batch(&mut self, folder_id: i64, batch: &[SyncedHeader]) -> Result<usize, SyncError> {
        let messages: Vec<NewMessage> = batch
            .iter()
            .map(|item| NewMessage {
                folder_id,
                uid: item.uid,
                message_id: item.header.message_id.clone(),
                in_reply_to: item.header.in_reply_to.clone(),
                references: item.header.references.clone(),
                subject: item.header.subject.clone(),
                from_name: item.header.from_name.clone(),
                from_addr: item.header.from_addr.clone(),
                to_addrs: item.header.to_addrs.clone(),
                cc_addrs: item.header.cc_addrs.clone(),
                // Fall back to INTERNALDATE when the Date header is missing.
                date_ts: if item.header.date_ts > 0 {
                    item.header.date_ts
                } else {
                    item.internal_date_ts
                },
                internal_date: item.internal_date_ts,
                size: item.size,
                snippet: String::new(),
                has_attachments: false,
                is_read: has_flag(&item.flags, "\\Seen"),
                is_starred: has_flag(&item.flags, "\\Flagged"),
                is_answered: has_flag(&item.flags, "\\Answered"),
                is_draft: has_flag(&item.flags, "\\Draft"),
                flags: item.flags.clone(),
            })
            .collect();
        Ok(self.insert_messages(&messages)?.len())
    }

    fn reset_folder(&mut self, folder_id: i64) -> Result<(), SyncError> {
        self.clear_folder(folder_id)?;
        Ok(())
    }

    fn set_cursor(
        &mut self,
        folder_id: i64,
        uid_validity: Option<u32>,
        last_uid: u32,
    ) -> Result<(), SyncError> {
        self.set_folder_sync_state(folder_id, uid_validity, last_uid)?;
        Ok(())
    }
}
