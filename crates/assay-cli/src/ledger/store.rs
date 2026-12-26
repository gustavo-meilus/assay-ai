//! Atomic temp-file-rename JSON writer and lock-guarded `ledger.jsonl` store.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use assay_core::ledger::{
    GENESIS_HASH, LedgerEntry, LedgerError, LedgerPayload, append_entry, verify_hash_chain,
};
use serde::Serialize;
use thiserror::Error;

const LOCK_MAX_RETRIES: usize = 50;
const LOCK_RETRY_DELAY_MS: u64 = 10;

/// Failures produced by atomic JSON writes or hash-chained `JSONL` ledger operations.
#[derive(Debug, Error)]
pub enum StoreError {
    #[error("filesystem I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("ledger integrity error: {0}")]
    Ledger(#[from] LedgerError),
    #[error("timed out acquiring ledger lock at `{0}`")]
    LockTimeout(PathBuf),
}

/// Writes `value` atomically to `path` via sibling temp file, `sync_all`, and rename.
///
/// # Errors
///
/// Returns `StoreError` if creating the parent directory, serializing, syncing, or
/// renaming fails.
pub fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), StoreError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("data.json");
    let tmp_path = path.with_file_name(format!("{file_name}.tmp.{}.{nanos}", std::process::id()));

    let encoded = serde_json::to_vec_pretty(value)?;
    let write_res = (|| -> Result<(), io::Error> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        file.write_all(&encoded)?;
        file.sync_all()?;
        fs::rename(&tmp_path, path)
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(StoreError::Io(err));
    }
    Ok(())
}

/// Lock-guarded, append-only `SHA-256` hash-chained `ledger.jsonl` store.
#[derive(Debug, Clone)]
pub struct LedgerStore {
    ledger_path: PathBuf,
}

impl LedgerStore {
    /// Creates a store handle targeting `ledger_path`.
    #[must_use]
    pub fn new(ledger_path: impl Into<PathBuf>) -> Self {
        Self {
            ledger_path: ledger_path.into(),
        }
    }

    /// Returns the filesystem path of the backing `ledger.jsonl` file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.ledger_path
    }

    /// Appends one hash-chained event under an exclusive lock file and fsyncs it.
    ///
    /// # Errors
    ///
    /// Returns `StoreError` if lock acquisition, tail reading, hashing, or syncing fails.
    pub fn append_event(
        &self,
        event_kind: &str,
        state_id: Option<String>,
        artifact_path: Option<String>,
        detail: String,
    ) -> Result<LedgerEntry, StoreError> {
        if let Some(parent) = self.ledger_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let lock_path = self.ledger_path.with_extension("jsonl.lock");
        let _guard = FileLockGuard::acquire(&lock_path)?;

        let (next_seq, prev_hash) = read_tail_anchor(&self.ledger_path)?;
        let payload = LedgerPayload {
            seq: next_seq,
            timestamp_utc: format_rfc3339_utc(SystemTime::now()),
            event_kind: event_kind.to_owned(),
            state_id,
            artifact_path,
            detail,
        };
        let entry = append_entry(&prev_hash, payload)?;
        let mut line = serde_json::to_string(&entry)?;
        line.push('\n');

        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.ledger_path)?;
        file.write_all(line.as_bytes())?;
        file.sync_all()?;
        Ok(entry)
    }

    /// Reads all entries from `ledger.jsonl` and verifies the full `SHA-256` hash chain.
    ///
    /// # Errors
    ///
    /// Returns `StoreError` on I/O, JSON decoding, sequence, chain, or hash mismatch errors.
    pub fn read_and_verify(&self) -> Result<Vec<LedgerEntry>, StoreError> {
        if !self.ledger_path.exists() {
            return Ok(Vec::new());
        }
        let file = File::open(&self.ledger_path)?;
        let reader = BufReader::new(file);
        let mut entries = Vec::new();
        for line_result in reader.lines() {
            let line = line_result?;
            if line.trim().is_empty() {
                continue;
            }
            entries.push(serde_json::from_str::<LedgerEntry>(&line)?);
        }
        verify_hash_chain(&entries)?;
        Ok(entries)
    }
}

struct FileLockGuard {
    path: PathBuf,
}

impl FileLockGuard {
    fn acquire(path: &Path) -> Result<Self, StoreError> {
        for _ in 0..LOCK_MAX_RETRIES {
            match OpenOptions::new().write(true).create_new(true).open(path) {
                Ok(mut lock_file) => {
                    let _ = writeln!(lock_file, "{}", std::process::id());
                    return Ok(Self {
                        path: path.to_path_buf(),
                    });
                }
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
                    thread::sleep(Duration::from_millis(LOCK_RETRY_DELAY_MS));
                }
                Err(err) => return Err(StoreError::Io(err)),
            }
        }
        Err(StoreError::LockTimeout(path.to_path_buf()))
    }
}

impl Drop for FileLockGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn read_tail_anchor(path: &Path) -> Result<(u64, String), StoreError> {
    if !path.exists() {
        return Ok((0, GENESIS_HASH.to_owned()));
    }
    let file = File::open(path)?;
    let reader = BufReader::new(file);
    let mut last_line: Option<String> = None;
    for line_result in reader.lines() {
        let line = line_result?;
        if !line.trim().is_empty() {
            last_line = Some(line);
        }
    }
    let Some(tail) = last_line else {
        return Ok((0, GENESIS_HASH.to_owned()));
    };
    let entry: LedgerEntry = serde_json::from_str(&tail)?;
    Ok((entry.payload.seq + 1, entry.entry_hash))
}

/// Pure-std UTC epoch-to-RFC-3339 formatter using Howard Hinnant's civil date algorithm.
fn format_rfc3339_utc(now: SystemTime) -> String {
    let secs = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let days = secs / 86_400;
    let sod = secs % 86_400;
    let hour = sod / 3_600;
    let minute = (sod % 3_600) / 60;
    let second = sod % 60;

    let z = days.cast_signed() + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(month <= 2);

    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_json_write_and_ledger_chain_verification() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let json_path = dir.path().join("nested").join("stg.json");
        write_json_atomic(&json_path, &serde_json::json!({ "ok": true, "routes": 5 }))?;
        let parsed: serde_json::Value = serde_json::from_str(&fs::read_to_string(&json_path)?)?;
        assert_eq!(parsed["routes"], 5);

        let store = LedgerStore::new(dir.path().join("ledger.jsonl"));
        let e0 = store.append_event("walk_start", None, None, "start smoke".to_owned())?;
        let e1 = store.append_event(
            "transition",
            Some("abc123".to_owned()),
            Some("artifacts/snap-0.yaml".to_owned()),
            "open /".to_owned(),
        )?;
        assert_eq!(e0.payload.seq, 0);
        assert_eq!(e1.payload.seq, 1);
        assert_eq!(e1.prev_hash, e0.entry_hash);

        let verified = store.read_and_verify()?;
        assert_eq!(verified.len(), 2);

        let tampered = fs::read_to_string(store.path())?.replace("open /", "forged");
        fs::write(store.path(), tampered)?;
        assert!(matches!(
            store.read_and_verify(),
            Err(StoreError::Ledger(LedgerError::HashMismatch { index: 1, .. }))
        ));
        Ok(())
    }

    #[test]
    fn rfc3339_formatter_matches_epoch_and_known_date() {
        assert_eq!(format_rfc3339_utc(UNIX_EPOCH), "1970-01-01T00:00:00Z");
        let known = UNIX_EPOCH + Duration::from_hours(490_752);
        assert_eq!(format_rfc3339_utc(known), "2025-12-26T00:00:00Z");
    }
}
