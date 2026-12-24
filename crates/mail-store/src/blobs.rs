//! Content-addressed attachment blob store on the local filesystem.
//!
//! Layout: `<blob_dir>/<sha256[..2]>/<sha256>`. Writes go to a unique temp file
//! first and are then renamed into place, so concurrent writers of the same
//! content converge on one file without exposing partial bytes. Identical
//! content is stored once regardless of how many messages reference it.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use crate::StoreError;

/// Result of storing a blob: its digest, hex, and relative path under the blob
/// directory (`<prefix>/<sha256>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobRef {
    pub sha256: String,
    pub rel_path: String,
    pub size: u64,
}

/// Lower-case hex SHA-256 digest of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn relative_path(sha256: &str) -> Result<PathBuf, StoreError> {
    let valid = sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_hexdigit());
    if !valid {
        return Err(StoreError::InvalidBlobKey(sha256.to_string()));
    }
    Ok(PathBuf::from(&sha256[..2]).join(sha256.to_ascii_lowercase()))
}

/// Absolute path of a blob previously stored under `sha256`.
pub fn blob_path(blob_dir: &Path, sha256: &str) -> Result<PathBuf, StoreError> {
    Ok(blob_dir.join(relative_path(sha256)?))
}

fn unique_suffix() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{}-{seq}-{nanos}", std::process::id())
}

/// Store `bytes` under its SHA-256 digest and return the content address.
/// If the blob already exists it is reused without rewriting.
pub fn store_blob(blob_dir: &Path, bytes: &[u8]) -> Result<BlobRef, StoreError> {
    let sha256 = sha256_hex(bytes);
    let rel = relative_path(&sha256)?;
    let target = blob_dir.join(&rel);

    if !target.exists() {
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = target.with_extension(format!("tmp-{}", unique_suffix()));
        fs::write(&tmp, bytes)?;
        if let Err(err) = fs::rename(&tmp, &target) {
            let _ = fs::remove_file(&tmp);
            // A concurrent writer may have finished first; that is fine as
            // long as the final blob exists now.
            if !target.exists() {
                return Err(err.into());
            }
        }
    }

    Ok(BlobRef {
        sha256,
        rel_path: rel.to_string_lossy().replace('\\', "/"),
        size: bytes.len() as u64,
    })
}

/// Delete every blob whose digest is not in `referenced`. Returns the number of
/// files removed. Empty prefix directories are cleaned up as well.
pub fn prune_orphan_blobs(
    blob_dir: &Path,
    referenced: &HashSet<String>,
) -> Result<usize, StoreError> {
    let referenced: HashSet<String> = referenced
        .iter()
        .map(|sha| sha.to_ascii_lowercase())
        .collect();
    if !blob_dir.exists() {
        return Ok(0);
    }

    let mut removed = 0usize;
    for prefix_entry in fs::read_dir(blob_dir)? {
        let prefix_entry = prefix_entry?;
        let prefix_path = prefix_entry.path();
        if !prefix_path.is_dir() {
            continue;
        }
        let mut kept_any = false;
        for blob_entry in fs::read_dir(&prefix_path)? {
            let blob_entry = blob_entry?;
            let path = blob_entry.path();
            if !path.is_file() {
                continue;
            }
            let name = blob_entry
                .file_name()
                .to_string_lossy()
                .to_ascii_lowercase();
            if name.contains(".tmp-") {
                // Leftover temp file from an interrupted write.
                if fs::remove_file(&path).is_ok() {
                    removed += 1;
                }
                continue;
            }
            if referenced.contains(&name) {
                kept_any = true;
            } else if fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
        if !kept_any {
            let _ = fs::remove_dir(&prefix_path);
        }
    }
    Ok(removed)
}
