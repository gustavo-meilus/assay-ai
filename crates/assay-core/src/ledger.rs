//! Tamper-evident `SHA-256` hash-chained ledger builder and streaming verifier.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

/// Initial `prev_hash` anchored by entry sequence `0`.
pub const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// Structured event payload stored inside a `ledger.jsonl` entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerPayload {
    pub seq: u64,
    pub timestamp_utc: String,
    pub event_kind: String,
    pub state_id: Option<String>,
    pub artifact_path: Option<String>,
    pub detail: String,
}

/// Immutable hash-chained `JSONL` record written exclusively by the `assay` binary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerEntry {
    pub prev_hash: String,
    pub payload: LedgerPayload,
    pub entry_hash: String,
}

/// Integrity failures reported when appending to or verifying a ledger chain.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum LedgerError {
    #[error("failed to serialize canonical ledger payload: {0}")]
    Serialization(String),
    #[error("ledger chain break at index {index}: expected prev_hash `{expected}`, got `{actual}`")]
    ChainBreak {
        index: usize,
        expected: String,
        actual: String,
    },
    #[error("ledger entry hash mismatch at index {index}: expected `{expected}`, got `{actual}`")]
    HashMismatch {
        index: usize,
        expected: String,
        actual: String,
    },
    #[error("ledger sequence discontinuity at index {index}: expected seq {expected}, got {actual}")]
    SequenceMismatch {
        index: usize,
        expected: u64,
        actual: u64,
    },
}

/// Computes a new hash-chained `LedgerEntry` anchored to `prev_hash`.
///
/// # Errors
///
/// Returns `LedgerError::Serialization` if canonical JSON serialization fails.
pub fn append_entry(prev_hash: &str, payload: LedgerPayload) -> Result<LedgerEntry, LedgerError> {
    let entry_hash = compute_entry_hash(prev_hash, &payload)?;
    Ok(LedgerEntry {
        prev_hash: prev_hash.to_owned(),
        payload,
        entry_hash,
    })
}

/// Verifies continuity, sequence ordering, and `SHA-256` integrity across `entries`.
///
/// # Errors
///
/// Returns the first `LedgerError` encountered in chain order.
///
/// # Complexity
///
/// Worst-case time `O(M * B)` and auxiliary space `O(B)` across `M = entries.len()`
/// entries with maximum serialized payload size `B` bytes.
pub fn verify_hash_chain(entries: &[LedgerEntry]) -> Result<(), LedgerError> {
    let mut expected_prev = GENESIS_HASH;
    for (idx, entry) in entries.iter().enumerate() {
        let expected_seq = idx as u64;
        if entry.payload.seq != expected_seq {
            return Err(LedgerError::SequenceMismatch {
                index: idx,
                expected: expected_seq,
                actual: entry.payload.seq,
            });
        }
        if entry.prev_hash != expected_prev {
            return Err(LedgerError::ChainBreak {
                index: idx,
                expected: expected_prev.to_owned(),
                actual: entry.prev_hash.clone(),
            });
        }
        let recomputed = compute_entry_hash(&entry.prev_hash, &entry.payload)?;
        if entry.entry_hash != recomputed {
            return Err(LedgerError::HashMismatch {
                index: idx,
                expected: recomputed,
                actual: entry.entry_hash.clone(),
            });
        }
        expected_prev = &entry.entry_hash;
    }
    Ok(())
}

fn compute_entry_hash(prev_hash: &str, payload: &LedgerPayload) -> Result<String, LedgerError> {
    let canonical = serde_json::to_vec(payload)
        .map_err(|err| LedgerError::Serialization(err.to_string()))?;
    let mut hasher = Sha256::new();
    hasher.update(prev_hash.as_bytes());
    hasher.update(b"\n");
    hasher.update(canonical);
    Ok(hex_lower(&hasher.finalize()))
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payload(seq: u64, detail: &str) -> LedgerPayload {
        LedgerPayload {
            seq,
            timestamp_utc: "2026-12-26T14:00:00Z".to_owned(),
            event_kind: "transition".to_owned(),
            state_id: Some("state-0".to_owned()),
            artifact_path: Some("artifacts/snap-0.yaml".to_owned()),
            detail: detail.to_owned(),
        }
    }

    #[test]
    fn valid_chain_passes_and_tampering_is_detected() -> Result<(), LedgerError> {
        let e0 = append_entry(GENESIS_HASH, payload(0, "open /"))?;
        let e1 = append_entry(&e0.entry_hash, payload(1, "click @e1"))?;
        let mut chain = vec![e0, e1];

        verify_hash_chain(&chain)?;

        chain[1].payload.detail = "tampered".to_owned();
        assert!(matches!(
            verify_hash_chain(&chain),
            Err(LedgerError::HashMismatch { index: 1, .. })
        ));
        Ok(())
    }

    #[test]
    fn broken_prev_hash_is_detected() -> Result<(), LedgerError> {
        let e0 = append_entry(GENESIS_HASH, payload(0, "open /"))?;
        let e1 = append_entry("deadbeef", payload(1, "click @e1"))?;
        assert!(matches!(
            verify_hash_chain(&[e0, e1]),
            Err(LedgerError::ChainBreak { index: 1, .. })
        ));
        Ok(())
    }
}
