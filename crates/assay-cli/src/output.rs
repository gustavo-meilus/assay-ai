//! Bounded `--json` stdout envelope enforcing the `<= 400`-token ACI contract.

use serde::Serialize;
use thiserror::Error;

/// Hard token ceiling for every `assay ... --json` stdout response.
pub const MAX_STDOUT_TOKENS: usize = 400;

/// Envelope wrapping machine-consumed CLI JSON outputs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BoundedJsonEnvelope<T> {
    pub command: String,
    pub status: String,
    pub data: T,
}

/// Errors emitted when serializing bounded CLI JSON outputs.
#[derive(Debug, Error)]
pub enum OutputError {
    #[error("failed to serialize JSON output: {0}")]
    Serialize(#[from] serde_json::Error),
    #[error("stdout JSON exceeded {limit} token budget (estimated {estimated} tokens)")]
    TokenBudgetExceeded { estimated: usize, limit: usize },
}

/// Conservative token estimator (`ceil(bytes / 4)`).
#[must_use]
pub const fn estimate_tokens(text: &str) -> usize {
    text.len().div_ceil(4)
}

/// Serializes `value` as compact JSON and rejects outputs exceeding `MAX_STDOUT_TOKENS`.
///
/// # Errors
///
/// Returns `OutputError::Serialize` on JSON encoding failure or
/// `OutputError::TokenBudgetExceeded` when estimated tokens exceed `400`.
pub fn serialize_bounded_json<T: Serialize>(value: &T) -> Result<String, OutputError> {
    let encoded = serde_json::to_string(value)?;
    let estimated = estimate_tokens(&encoded);
    if estimated > MAX_STDOUT_TOKENS {
        return Err(OutputError::TokenBudgetExceeded {
            estimated,
            limit: MAX_STDOUT_TOKENS,
        });
    }
    Ok(encoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_400_token_ceiling() -> Result<(), OutputError> {
        let small = BoundedJsonEnvelope {
            command: "version".to_owned(),
            status: "ok".to_owned(),
            data: serde_json::json!({ "version": "0.1.0" }),
        };
        let encoded = serialize_bounded_json(&small)?;
        assert!(estimate_tokens(&encoded) <= MAX_STDOUT_TOKENS);

        let oversized = BoundedJsonEnvelope {
            command: "dump".to_owned(),
            status: "ok".to_owned(),
            data: "x".repeat(MAX_STDOUT_TOKENS * 4 + 32),
        };
        assert!(matches!(
            serialize_bounded_json(&oversized),
            Err(OutputError::TokenBudgetExceeded { .. })
        ));
        Ok(())
    }
}
