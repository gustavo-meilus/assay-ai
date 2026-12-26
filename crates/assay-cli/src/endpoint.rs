//! Cross-platform CDP daemon IPC endpoint abstractions.
//!
//! Linux/WSL2 Unix domain sockets are strictly placed under `$XDG_RUNTIME_DIR/assay`
//! or `/tmp/assay-<uid>` and never under `/mnt/` (`DrvFs`). Windows loopback TCP IPC
//! uses per-session bearer token authentication verified via constant-time comparison.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Transport endpoint used by the stateless CLI to talk to a per-session CDP daemon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "transport", rename_all = "snake_case")]
pub enum DaemonEndpoint {
    UnixSocket { path: PathBuf },
    WindowsLoopbackTcp { port: u16, token_file: PathBuf },
}

/// Errors produced when validating or resolving daemon IPC endpoints.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum EndpointError {
    #[error("session name `{0}` contains invalid characters")]
    InvalidSessionName(String),
    #[error("socket base directory `{0}` is under /mnt and disallowed on WSL2 DrvFs")]
    DisallowedDrvFsPath(String),
}

/// Resolves a safe Linux/WSL2 Unix domain socket path for `session`.
///
/// Prefers `xdg_runtime_dir/assay` when provided, otherwise `/tmp/assay-<uid>`.
/// Rejects empty/unsafe session names and any `/mnt/` directory prefix.
///
/// # Errors
///
/// Returns `EndpointError::InvalidSessionName` for invalid session identifiers or
/// `EndpointError::DisallowedDrvFsPath` when `xdg_runtime_dir` points under `/mnt/`.
pub fn resolve_linux_socket_path(
    session: &str,
    xdg_runtime_dir: Option<&Path>,
    uid: u32,
) -> Result<PathBuf, EndpointError> {
    if !is_valid_session_name(session) {
        return Err(EndpointError::InvalidSessionName(session.to_owned()));
    }

    let base_dir = if let Some(xdg) = xdg_runtime_dir {
        let as_str = xdg.to_string_lossy();
        if as_str == "/mnt" || as_str.starts_with("/mnt/") {
            return Err(EndpointError::DisallowedDrvFsPath(as_str.into_owned()));
        }
        xdg.join("assay")
    } else {
        PathBuf::from(format!("/tmp/assay-{uid}"))
    };

    Ok(base_dir.join(format!("{session}.sock")))
}

/// Formats an HTTP/IPC bearer authorization header for Windows loopback TCP sessions.
#[must_use]
pub fn format_bearer_header(token: &str) -> String {
    format!("Bearer {token}")
}

/// Constant-time comparison verifying a presented loopback TCP session token.
#[must_use]
pub fn verify_bearer_token(expected: &str, presented: &str) -> bool {
    let expected_bytes = expected.as_bytes();
    let presented_bytes = presented.as_bytes();
    if expected_bytes.is_empty() || expected_bytes.len() != presented_bytes.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (&a, &b) in expected_bytes.iter().zip(presented_bytes.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

fn is_valid_session_name(session: &str) -> bool {
    !session.is_empty()
        && session.len() <= 64
        && session
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_socket_uses_xdg_or_tmp_and_rejects_mnt() -> Result<(), EndpointError> {
        let xdg = resolve_linux_socket_path("exp-1", Some(Path::new("/run/user/1000")), 1000)?;
        assert_eq!(xdg, PathBuf::from("/run/user/1000/assay/exp-1.sock"));

        let fallback = resolve_linux_socket_path("exp_2", None, 1000)?;
        assert_eq!(fallback, PathBuf::from("/tmp/assay-1000/exp_2.sock"));

        let rejected =
            resolve_linux_socket_path("exp-1", Some(Path::new("/mnt/c/Disk/github")), 1000);
        assert!(matches!(rejected, Err(EndpointError::DisallowedDrvFsPath(_))));

        assert!(matches!(
            resolve_linux_socket_path("../escape", None, 1000),
            Err(EndpointError::InvalidSessionName(_))
        ));
        Ok(())
    }

    #[test]
    fn windows_loopback_bearer_verification_works_on_linux() {
        let endpoint = DaemonEndpoint::WindowsLoopbackTcp {
            port: 49152,
            token_file: PathBuf::from("C:/Users/dev/AppData/Local/assay/exp1.token"),
        };
        assert!(matches!(endpoint, DaemonEndpoint::WindowsLoopbackTcp { port: 49152, .. }));
        assert_eq!(format_bearer_header("tok123"), "Bearer tok123");
        assert!(verify_bearer_token("secret-token-abc", "secret-token-abc"));
        assert!(!verify_bearer_token("secret-token-abc", "secret-token-abd"));
        assert!(!verify_bearer_token("secret-token-abc", "short"));
        assert!(!verify_bearer_token("", ""));
    }
}
