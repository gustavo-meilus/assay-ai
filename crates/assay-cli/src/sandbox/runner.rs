//! Bounded `< 5s` sandbox reset command runner with `HTTP` health probing.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::process::Command;

/// Default clean-room reset timeout ceiling (`5000 ms`).
pub const DEFAULT_RESET_TIMEOUT_MS: u64 = 5_000;

/// Default production API egress blocklist applied natively via `CDP`.
pub const DEFAULT_EGRESS_BLOCK_PATTERNS: &[&str] = &[
    "https://api.stripe.com/*",
    "https://api.sendgrid.com/*",
    "https://www.google-analytics.com/*",
];

/// Declarative `sandbox:` block loaded from `assay/config.yaml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SandboxConfig {
    pub base_url: String,
    pub reset_command: String,
    pub health_url: String,
    #[serde(default = "default_reset_timeout_ms")]
    pub reset_timeout_ms: u64,
    #[serde(default = "default_egress_block_patterns")]
    pub egress_block_patterns: Vec<String>,
}

const fn default_reset_timeout_ms() -> u64 {
    DEFAULT_RESET_TIMEOUT_MS
}

fn default_egress_block_patterns() -> Vec<String> {
    DEFAULT_EGRESS_BLOCK_PATTERNS
        .iter()
        .map(|s| (*s).to_owned())
        .collect()
}

/// Compact JSON summary returned by `assay sandbox reset --json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResetReport {
    pub ok: bool,
    pub reset_ms: u64,
    pub health_status: u16,
}

/// Failures produced during sandbox reset execution or health probing.
#[derive(Debug, Error)]
pub enum SandboxError {
    #[error("sandbox reset timed out after {0} ms")]
    Timeout(u64),
    #[error("sandbox reset command exited with status {0:?}")]
    CommandFailed(Option<i32>),
    #[error("failed to execute sandbox reset command: {0}")]
    Spawn(#[from] std::io::Error),
    #[error("invalid health URL `{0}`")]
    InvalidHealthUrl(String),
    #[error("sandbox health check failed (last status: {0:?})")]
    Unhealthy(Option<u16>),
}

/// Executes `config.reset_command` and polls `config.health_url` within `reset_timeout_ms`.
///
/// # Errors
///
/// Returns `SandboxError` if the reset command fails, times out, or `health_url` does not
/// return `HTTP 2xx`/`3xx` before the timeout expires.
pub async fn run_sandbox_reset(config: &SandboxConfig) -> Result<ResetReport, SandboxError> {
    let start = Instant::now();
    let total_budget = Duration::from_millis(config.reset_timeout_ms);
    let parsed_url = parse_http_url(&config.health_url)
        .ok_or_else(|| SandboxError::InvalidHealthUrl(config.health_url.clone()))?;

    run_command_with_timeout(&config.reset_command, total_budget, config.reset_timeout_ms).await?;

    let mut last_status: Option<u16> = None;
    loop {
        let elapsed = start.elapsed();
        if elapsed >= total_budget {
            return Err(SandboxError::Unhealthy(last_status));
        }
        let remaining = total_budget.saturating_sub(elapsed);
        let probe_budget = remaining.min(Duration::from_millis(500));
        if let Ok(Ok(status)) =
            tokio::time::timeout(probe_budget, probe_http_health(&parsed_url)).await
        {
            last_status = Some(status);
            if (200..400).contains(&status) {
                let reset_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
                return Ok(ResetReport {
                    ok: true,
                    reset_ms,
                    health_status: status,
                });
            }
        }
        tokio::time::sleep(Duration::from_millis(50).min(remaining)).await;
    }
}

#[derive(Debug, PartialEq, Eq)]
struct ParsedHttpUrl {
    host: String,
    port: u16,
    path: String,
}

fn parse_http_url(url: &str) -> Option<ParsedHttpUrl> {
    let rest = url.strip_prefix("http://")?;
    let (authority, path_part) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h.to_owned(), p.parse::<u16>().ok()?),
        None => (authority.to_owned(), 80),
    };
    if host.is_empty() {
        return None;
    }
    Some(ParsedHttpUrl {
        host,
        port,
        path: path_part.to_owned(),
    })
}

async fn run_command_with_timeout(
    command_line: &str,
    budget: Duration,
    budget_ms: u64,
) -> Result<(), SandboxError> {
    #[cfg(unix)]
    let mut cmd = {
        let mut c = Command::new("sh");
        c.arg("-c").arg(command_line);
        c
    };
    #[cfg(windows)]
    let mut cmd = {
        let mut c = Command::new("cmd");
        c.arg("/C").arg(command_line);
        c
    };
    cmd.kill_on_drop(true);

    let status = tokio::time::timeout(budget, cmd.status())
        .await
        .map_err(|_| SandboxError::Timeout(budget_ms))??;
    if !status.success() {
        return Err(SandboxError::CommandFailed(status.code()));
    }
    Ok(())
}

async fn probe_http_health(url: &ParsedHttpUrl) -> Result<u16, std::io::Error> {
    let addr = format!("{}:{}", url.host, url.port);
    let mut stream = TcpStream::connect(addr).await?;
    let request = format!(
        "GET {} HTTP/1.1\r\nHost: {}:{}\r\nConnection: close\r\n\r\n",
        url.path, url.host, url.port
    );
    stream.write_all(request.as_bytes()).await?;
    let mut buf = [0u8; 256];
    let n = stream.read(&mut buf).await?;
    let header = String::from_utf8_lossy(&buf[..n]);
    let status = header
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(0);
    Ok(status)
}

#[cfg(test)]
mod tests {
    use tokio::net::TcpListener;

    use super::*;

    async fn spawn_status_server(status_line: &'static str) -> Result<String, std::io::Error> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut req = [0u8; 512];
                let _ = socket.read(&mut req).await;
                let resp = format!("{status_line}\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
                let _ = socket.write_all(resp.as_bytes()).await;
            }
        });
        Ok(format!("http://127.0.0.1:{}/health", addr.port()))
    }

    #[tokio::test]
    async fn reset_succeeds_when_command_and_health_pass() -> Result<(), Box<dyn std::error::Error>> {
        let health_url = spawn_status_server("HTTP/1.1 200 OK").await?;
        let cfg = SandboxConfig {
            base_url: health_url.clone(),
            reset_command: "true".to_owned(),
            health_url,
            reset_timeout_ms: 2_000,
            egress_block_patterns: default_egress_block_patterns(),
        };
        let report = run_sandbox_reset(&cfg).await?;
        assert!(report.ok);
        assert_eq!(report.health_status, 200);
        assert!(report.reset_ms < 2_000);
        Ok(())
    }

    #[tokio::test]
    async fn reset_times_out_on_slow_command() -> Result<(), Box<dyn std::error::Error>> {
        let health_url = spawn_status_server("HTTP/1.1 200 OK").await?;
        let cfg = SandboxConfig {
            base_url: health_url.clone(),
            reset_command: "sleep 2".to_owned(),
            health_url,
            reset_timeout_ms: 150,
            egress_block_patterns: default_egress_block_patterns(),
        };
        let res = run_sandbox_reset(&cfg).await;
        assert!(matches!(res, Err(SandboxError::Timeout(150))));
        Ok(())
    }

    #[tokio::test]
    async fn reset_rejects_unhealthy_endpoint() -> Result<(), Box<dyn std::error::Error>> {
        let health_url = spawn_status_server("HTTP/1.1 503 Service Unavailable").await?;
        let cfg = SandboxConfig {
            base_url: health_url.clone(),
            reset_command: "true".to_owned(),
            health_url,
            reset_timeout_ms: 250,
            egress_block_patterns: default_egress_block_patterns(),
        };
        let res = run_sandbox_reset(&cfg).await;
        assert!(matches!(res, Err(SandboxError::Unhealthy(Some(503)))));
        Ok(())
    }
}
