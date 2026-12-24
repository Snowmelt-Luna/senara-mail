//! Folder synchronisation over an established IMAP session.
//!
//! The engine is storage-agnostic: it pulls headers from IMAP and hands them
//! to a [`SyncSink`] (implemented by the desktop layer on top of `mail-store`).
//!
//! Strategy per folder:
//! 1. `SELECT` the folder and compare `UIDVALIDITY` with the stored value; a
//!    change invalidates every stored UID, so the sink resets the folder and
//!    the sync restarts from UID 0.
//! 2. `UID SEARCH UID <cursor+1>:*` to find new messages. Servers may return
//!    the highest existing UID even when it is below the requested start
//!    (RFC 3501 §6.4.8 note), so results are filtered client-side.
//! 3. `UID FETCH ... BODY.PEEK[HEADER]` in batches of [`HEADER_BATCH_SIZE`],
//!    parsing each header with [`crate::mime`] and persisting the batch
//!    through the sink. The cursor advances after every batch, so an
//!    interrupted sync resumes where it stopped.

use std::fmt::Write as _;
use std::time::Duration;

use crate::imap::{IdleEvent, ImapConnection, ImapError};
use crate::mime::{ParsedHeader, parse_header};

/// Maximum number of UIDs requested in one `UID FETCH`.
pub const HEADER_BATCH_SIZE: usize = 200;

/// One IDLE round lasts at most this long before being renewed. RFC 2177
/// requires clients to re-issue IDLE at least every 29 minutes.
pub const IDLE_ROUND: Duration = Duration::from_secs(24 * 60);

/// A message header ready to be persisted by a [`SyncSink`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncedHeader {
    pub uid: u32,
    /// IMAP flags in wire notation (e.g. `\Seen`).
    pub flags: Vec<String>,
    pub size: u32,
    /// Parsed `INTERNALDATE` in Unix seconds (`0` when unavailable).
    pub internal_date_ts: i64,
    pub header: ParsedHeader,
}

/// Sync state of a folder as known locally.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncFolder {
    pub id: i64,
    /// Decoded mailbox name used for `SELECT`.
    pub name: String,
    pub uid_validity: Option<u32>,
    /// Highest UID that has been fully stored locally.
    pub last_synced_uid: u32,
}

/// Outcome of syncing one folder.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SyncReport {
    pub folder_id: i64,
    pub uid_validity: Option<u32>,
    /// Number of headers handed to the sink (new or re-stored).
    pub new_messages: usize,
    /// Final cursor after this sync.
    pub last_uid: u32,
    /// `true` when the folder was wiped because `UIDVALIDITY` changed.
    pub reset: bool,
    /// Number of `UID FETCH` batches issued.
    pub batches: usize,
}

/// Local storage handed to the sync engine.
///
/// `Send` is required so the sync futures can be spawned on a multi-threaded
/// runtime by the desktop shell.
pub trait SyncSink: Send {
    /// Persist a batch of headers for `folder_id`, upserting by `(folder, uid)`.
    /// Returns how many rows were written.
    fn apply_batch(&mut self, folder_id: i64, batch: &[SyncedHeader]) -> Result<usize, SyncError>;

    /// Drop every stored message of the folder and reset its cursor to zero.
    fn reset_folder(&mut self, folder_id: i64) -> Result<(), SyncError>;

    /// Persist the sync cursor for the folder.
    fn set_cursor(
        &mut self,
        folder_id: i64,
        uid_validity: Option<u32>,
        last_uid: u32,
    ) -> Result<(), SyncError>;
}

/// Errors surfaced by the sync engine.
#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error(transparent)]
    Imap(#[from] ImapError),
    #[error("local store error: {0}")]
    Sink(String),
}

impl SyncError {
    /// Whether retrying on a freshly dialled connection makes sense.
    pub fn is_reconnectable(&self) -> bool {
        match self {
            SyncError::Imap(err) => err.is_reconnectable(),
            SyncError::Sink(_) => false,
        }
    }
}

/// Compress sorted UIDs into an IMAP sequence set (`1:3,7,9:10`).
pub fn format_uid_set(uids: &[u32]) -> String {
    let mut out = String::new();
    let mut iter = uids.iter().copied().peekable();
    while let Some(start) = iter.next() {
        let mut end = start;
        while let Some(&next) = iter.peek() {
            if end.checked_add(1) == Some(next) {
                end = next;
                iter.next();
            } else {
                break;
            }
        }
        if !out.is_empty() {
            out.push(',');
        }
        if start == end {
            let _ = write!(out, "{start}");
        } else {
            let _ = write!(out, "{start}:{end}");
        }
    }
    out
}

/// `SELECT <folder.name>` and bring the folder up to date.
pub async fn sync_folder(
    conn: &mut ImapConnection,
    folder: &SyncFolder,
    sink: &mut dyn SyncSink,
) -> Result<SyncReport, SyncError> {
    let status = conn.select(&folder.name).await?;

    let mut report = SyncReport {
        folder_id: folder.id,
        uid_validity: status.uid_validity.or(folder.uid_validity),
        last_uid: folder.last_synced_uid,
        ..SyncReport::default()
    };

    let uid_validity = report.uid_validity;
    let mut cursor = folder.last_synced_uid;

    // A changed UIDVALIDITY invalidates every stored UID for this folder.
    if let (Some(server), Some(stored)) = (status.uid_validity, folder.uid_validity)
        && server != stored
    {
        sink.reset_folder(folder.id)?;
        cursor = 0;
        report.reset = true;
    }

    if status.exists == 0 {
        sink.set_cursor(folder.id, uid_validity, cursor)?;
        report.last_uid = cursor;
        return Ok(report);
    }

    // Observe UIDVALIDITY / cursor before fetching so an interruption keeps them.
    sink.set_cursor(folder.id, uid_validity, cursor)?;

    let start = cursor.saturating_add(1);
    let found = conn.uid_search(&format!("UID {start}:*")).await?;
    let mut pending: Vec<u32> = found.into_iter().filter(|uid| *uid > cursor).collect();
    pending.sort_unstable();
    pending.dedup();

    for chunk in pending.chunks(HEADER_BATCH_SIZE) {
        let fetched = conn.fetch_headers(&format_uid_set(chunk)).await?;
        if fetched.is_empty() {
            // A connection dropped mid-response ends the FETCH stream cleanly
            // with no items; make sure the session is still alive before
            // treating the chunk as expunged.
            conn.noop().await?;
        }
        let mut batch: Vec<SyncedHeader> = fetched
            .into_iter()
            .map(|item| SyncedHeader {
                uid: item.uid,
                flags: item.flags,
                size: item.size.unwrap_or(0),
                internal_date_ts: item.internal_date.unwrap_or(0),
                header: parse_header(&item.header),
            })
            .filter(|item| item.uid > cursor)
            .collect();
        batch.sort_by_key(|item| item.uid);

        if batch.is_empty() {
            // The UIDs vanished between SEARCH and FETCH (expunged); move the
            // cursor past them so the next search does not repeat the chunk.
            if let Some(&last_requested) = chunk.last()
                && last_requested > cursor
            {
                cursor = last_requested;
                sink.set_cursor(folder.id, uid_validity, cursor)?;
            }
            continue;
        }

        let stored = sink.apply_batch(folder.id, &batch)?;
        report.new_messages += stored;
        report.batches += 1;

        // Advance only across the contiguous prefix that actually came back, so
        // a short response resumes from the first missing UID next time.
        let mut advanced = cursor;
        for requested in chunk {
            if batch.iter().any(|item| item.uid == *requested) {
                advanced = *requested;
            } else {
                break;
            }
        }
        if advanced > cursor {
            cursor = advanced;
            sink.set_cursor(folder.id, uid_validity, cursor)?;
        }
    }

    report.last_uid = cursor;
    Ok(report)
}

/// Sync folders in order, stopping at the first error so the caller can
/// reconnect and resume (already-persisted batches are not lost).
pub async fn sync_folders(
    conn: &mut ImapConnection,
    folders: &[SyncFolder],
    sink: &mut dyn SyncSink,
) -> Result<Vec<SyncReport>, SyncError> {
    let mut reports = Vec::with_capacity(folders.len());
    for folder in folders {
        reports.push(sync_folder(conn, folder, sink).await?);
    }
    Ok(reports)
}

/// Keep issuing IDLE rounds on the selected mailbox until the server reports
/// new data or `max_rounds` silent rounds have elapsed.
///
/// Returns the session (to be reused for the next sync or IDLE) and the last
/// [`IdleEvent`] observed.
pub async fn wait_for_change(
    mut conn: ImapConnection,
    round_timeout: Duration,
    max_rounds: u32,
) -> Result<(ImapConnection, IdleEvent), ImapError> {
    let rounds = max_rounds.max(1);
    let mut last_event = IdleEvent::Timeout;
    for _ in 0..rounds {
        let (session, event) = conn.idle_round(round_timeout).await?;
        conn = session;
        last_event = event;
        if matches!(event, IdleEvent::NewData) {
            return Ok((conn, event));
        }
    }
    Ok((conn, last_event))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uid_sets_are_compressed_into_ranges() {
        assert_eq!(format_uid_set(&[1, 2, 3, 7, 9, 10]), "1:3,7,9:10");
        assert_eq!(format_uid_set(&[5]), "5");
        assert_eq!(format_uid_set(&[]), "");
        assert_eq!(
            format_uid_set(&[u32::MAX - 1, u32::MAX]),
            format!("{}:{}", u32::MAX - 1, u32::MAX)
        );
    }

    #[test]
    fn i_reconnectable_classification() {
        let closed = SyncError::Imap(ImapError::ConnectionClosed("gone".into()));
        assert!(closed.is_reconnectable());
        let sink = SyncError::Sink("disk full".into());
        assert!(!sink.is_reconnectable());
        let auth = SyncError::Imap(ImapError::AuthFailed("bad".into()));
        assert!(!auth.is_reconnectable());
    }
}
