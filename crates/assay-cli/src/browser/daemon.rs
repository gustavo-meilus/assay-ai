//! Per-session headless `chromiumoxide` `CDP` daemon, client IPC, and `AXTree` snapshots.
//!
//! Linux/WSL2 Unix domain sockets live exclusively under `$XDG_RUNTIME_DIR/assay`
//! or `/tmp/assay-<uid>` (never under `/mnt/`). Windows uses authenticated loopback
//! `TCP` validated with constant-time bearer token checks.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use assay_core::model::{NetworkConsoleSummary, RawAffordance, StateNode};
use assay_core::stg::normalize_and_hash_state;
use chromiumoxide::browser::{Browser, BrowserConfig};
use chromiumoxide::cdp::browser_protocol::input::{
    DispatchKeyEventParams, DispatchKeyEventType,
};
use chromiumoxide::cdp::browser_protocol::network::{
    BlockPattern, BlockedReason, EnableParams as NetworkEnableParams, EventLoadingFailed,
    EventResponseReceived, SetBlockedUrLsParams,
};
use chromiumoxide::cdp::js_protocol::runtime::{
    ConsoleApiCalledType, EnableParams as RuntimeEnableParams, EventConsoleApiCalled,
    EventExceptionThrown,
};
use chromiumoxide::layout::Point;
use chromiumoxide::page::Page;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::time::sleep;

use crate::browser::actionability::{ActionabilityConfig, wait_until_actionable};
use crate::browser::spinner::{SpinnerConfig, SpinnerTracker};
use crate::endpoint::{resolve_linux_socket_path, verify_bearer_token};
use crate::sandbox::runner::DEFAULT_EGRESS_BLOCK_PATTERNS;

/// Default daemon inactivity timeout (`900 s` = `15 min`).
pub const DEFAULT_IDLE_TIMEOUT_SECS: u64 = 900;

/// Maximum time the client waits for a freshly spawned daemon socket to appear.
const DAEMON_START_TIMEOUT_MS: u64 = 12_000;

/// Maximum wait after navigation or interaction for network/JS events to settle.
const ACTION_SETTLE_MS: u64 = 200;

/// Failures produced by browser discovery, daemon startup, IPC, or `CDP` actions.
#[derive(Debug, Error)]
pub enum BrowserError {
    #[error("no Linux/system Chromium binary found (set ASSAY_BROWSER_BIN)")]
    BrowserNotFound,
    #[error("invalid daemon endpoint: {0}")]
    Endpoint(#[from] crate::endpoint::EndpointError),
    #[error("filesystem or IPC I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("CDP error: {0}")]
    Cdp(String),
    #[error("actionability failed: {0}")]
    Actionability(#[from] crate::browser::actionability::ActionabilityFailure),
    #[error("unknown element ref `{0}` in current snapshot")]
    UnknownRef(String),
    #[error("daemon returned error: {0}")]
    Remote(String),
    #[error("timed out waiting for daemon socket `{0}`")]
    StartTimeout(PathBuf),
    #[error("unauthorized daemon IPC request")]
    Unauthorized,
}

/// Interactive control entry serialized inside snapshot YAML files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefEntry {
    #[serde(rename = "ref")]
    pub ref_id: String,
    pub role: String,
    pub label: String,
    pub enabled: bool,
    pub selected_or_checked: Option<bool>,
    pub expanded: Option<bool>,
    pub selector: String,
}

/// YAML snapshot written to `<run-dir>/artifacts/snap-<n>.yaml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotFile {
    pub route: String,
    pub state_id: String,
    pub digest: BTreeMap<String, String>,
    pub vision_fallback_recommended: bool,
    pub refs: Vec<RefEntry>,
}

/// Compact metadata returned over IPC (kept well under the `400`-token CLI ceiling).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionResponseData {
    pub state_id: String,
    pub route: String,
    pub snapshot_path: String,
    pub ref_count: usize,
    pub blocked_egress_count: u32,
    pub telemetry: NetworkConsoleSummary,
    #[serde(skip)]
    pub state_node: Option<StateNode>,
}

/// Full IPC result including normalized `StateNode` for internal `stg walk` callers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IpcActionPayload {
    pub state_id: String,
    pub route: String,
    pub snapshot_path: String,
    pub ref_count: usize,
    pub blocked_egress_count: u32,
    pub telemetry: NetworkConsoleSummary,
    pub state_node: StateNode,
}

/// Line-delimited JSON request sent from stateless CLI invocations to the daemon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum IpcRequest {
    Ping {
        #[serde(default)]
        auth_token: Option<String>,
    },
    Open {
        url: String,
        #[serde(default)]
        auth_token: Option<String>,
    },
    Snapshot {
        #[serde(default)]
        auth_token: Option<String>,
    },
    Click {
        target: String,
        #[serde(default)]
        auth_token: Option<String>,
    },
    Fill {
        target: String,
        value: String,
        #[serde(default)]
        auth_token: Option<String>,
    },
    Press {
        target: String,
        key: String,
        #[serde(default)]
        auth_token: Option<String>,
    },
    ResetPage {
        #[serde(default)]
        auth_token: Option<String>,
    },
    Close {
        #[serde(default)]
        auth_token: Option<String>,
    },
}

impl IpcRequest {
    #[must_use]
    pub fn auth_token(&self) -> Option<&str> {
        match self {
            Self::Ping { auth_token }
            | Self::Open { auth_token, .. }
            | Self::Snapshot { auth_token }
            | Self::Click { auth_token, .. }
            | Self::Fill { auth_token, .. }
            | Self::Press { auth_token, .. }
            | Self::ResetPage { auth_token }
            | Self::Close { auth_token } => auth_token.as_deref(),
        }
    }
}

/// Line-delimited JSON response returned by the daemon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum IpcResponse {
    Ok {
        payload: Option<Box<IpcActionPayload>>,
    },
    Error {
        message: String,
    },
}

/// Runtime options passed when launching the per-session daemon process.
#[derive(Debug, Clone)]
pub struct DaemonOptions {
    pub session: String,
    pub run_dir: PathBuf,
    pub idle_timeout: Duration,
    pub block_urls: Vec<String>,
}

/// Constant-time helper checking IPC bearer authentication when required.
#[must_use]
pub fn validate_ipc_auth(expected: Option<&str>, presented: Option<&str>) -> bool {
    let Some(expected_token) = expected else {
        return true;
    };
    let Some(presented_token) = presented else {
        return false;
    };
    verify_bearer_token(expected_token, presented_token)
}

/// Resolves the current process's Linux `UID` without `unsafe` or `libc`.
#[must_use]
pub fn current_uid() -> u32 {
    if let Ok(raw) = fs::read_to_string("/proc/self/status") {
        for line in raw.lines() {
            if let Some(rest) = line.strip_prefix("Uid:")
                && let Some(first) = rest.split_whitespace().next()
                && let Ok(uid) = first.parse::<u32>()
            {
                return uid;
            }
        }
    }
    env::var("UID")
        .ok()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(1000)
}

/// Resolves the safe Linux/WSL2 Unix socket path for `session`.
///
/// # Errors
///
/// Returns `BrowserError::Endpoint` if `session` is invalid or `XDG_RUNTIME_DIR`
/// points under `/mnt/`.
pub fn session_socket_path(session: &str) -> Result<PathBuf, BrowserError> {
    let xdg = env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    let filtered_xdg = xdg.as_deref().filter(|p| {
        let s = p.to_string_lossy();
        s != "/mnt" && !s.starts_with("/mnt/")
    });
    let path = resolve_linux_socket_path(session, filtered_xdg, current_uid())?;
    Ok(path)
}

/// Discovers a local Chromium or Google Chrome executable in priority order:
/// `ASSAY_BROWSER_BIN` -> `~/.cache/assay/browsers` -> `~/.cache/ms-playwright/chromium-*` -> `PATH`.
#[must_use]
pub fn discover_browser_binary() -> Option<PathBuf> {
    if let Some(explicit) = env::var_os("ASSAY_BROWSER_BIN") {
        let candidate = PathBuf::from(explicit);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
        if let Some(found) = find_under_cache(&home.join(".cache/assay/browsers")) {
            return Some(found);
        }
        if let Some(found) = find_under_cache(&home.join(".cache/ms-playwright")) {
            return Some(found);
        }
    }

    for candidate in [
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
        "/usr/bin/google-chrome",
        "/usr/bin/google-chrome-stable",
        "/snap/bin/chromium",
    ] {
        let path = PathBuf::from(candidate);
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

/// Detects optional user-space WSL2 Chromium shared libraries under `~/.cache/assay/syslibs`.
#[must_use]
pub fn detect_user_syslibs_dir() -> Option<PathBuf> {
    let home = env::var_os("HOME").map(PathBuf::from)?;
    let dir = home.join(".cache/assay/syslibs/usr/lib/x86_64-linux-gnu");
    dir.is_dir().then_some(dir)
}

/// Sends `request` to an existing per-session daemon, auto-spawning one when needed.
///
/// # Errors
///
/// Returns `BrowserError` if spawning, connecting, or executing the command fails.
pub async fn send_or_spawn_daemon(
    session: &str,
    run_dir: &Path,
    request: &IpcRequest,
    block_urls: &[String],
) -> Result<IpcResponse, BrowserError> {
    #[cfg(unix)]
    {
        let sock_path = session_socket_path(session)?;
        if let Ok(resp) = send_unix_request(&sock_path, request).await {
            return Ok(resp);
        }
        if matches!(request, IpcRequest::Close { .. }) {
            return Ok(IpcResponse::Ok { payload: None });
        }
        spawn_daemon_process(session, run_dir, block_urls)?;
        let deadline = Instant::now() + Duration::from_millis(DAEMON_START_TIMEOUT_MS);
        loop {
            if sock_path.exists()
                && let Ok(resp) = send_unix_request(&sock_path, request).await
            {
                return Ok(resp);
            }
            if Instant::now() >= deadline {
                return Err(BrowserError::StartTimeout(sock_path));
            }
            sleep(Duration::from_millis(100)).await;
        }
    }
    #[cfg(windows)]
    {
        let _ = (session, run_dir, request, block_urls);
        Err(BrowserError::Cdp(
            "Windows live daemon launch is deferred pending Windows host validation.".to_owned(),
        ))
    }
}

/// Runs the persistent headless `chromiumoxide` daemon loop until `Close` or idle timeout.
///
/// # Errors
///
/// Returns `BrowserError` if browser launch, `CDP` setup, or IPC binding fails.
#[cfg(unix)]
pub async fn run_daemon(options: DaemonOptions) -> Result<(), BrowserError> {
    let sock_path = session_socket_path(&options.session)?;
    if let Some(parent) = sock_path.parent() {
        fs::create_dir_all(parent)?;
        set_dir_owner_only(parent);
    }
    let _ = fs::remove_file(&sock_path);

    let (mut browser, handler_task, page, telemetry, profile_dir) =
        spawn_and_configure_browser(&options).await?;

    let listener = tokio::net::UnixListener::bind(&sock_path)?;
    let mut state = DaemonState {
        page,
        telemetry,
        spinner_tracker: SpinnerTracker::default(),
        run_dir: options.run_dir.clone(),
        snap_seq: 0,
        last_refs: BTreeMap::new(),
        last_digest: BTreeMap::new(),
    };

    let idle_timeout = options.idle_timeout;
    let deadline = tokio::time::sleep(idle_timeout);
    tokio::pin!(deadline);

    loop {
        tokio::select! {
            () = &mut deadline => {
                break;
            }
            accepted = listener.accept() => {
                deadline.as_mut().reset(tokio::time::Instant::now() + idle_timeout);
                let Ok((stream, _)) = accepted else {
                    continue;
                };
                let should_close = handle_unix_client(stream, &mut state).await;
                if should_close {
                    break;
                }
            }
        }
    }

    let _ = browser.close().await;
    let _ = handler_task.await;
    let _ = fs::remove_file(&sock_path);
    let _ = fs::remove_dir_all(&profile_dir);
    Ok(())
}

/// Windows stub matching the Linux daemon entry signature.
///
/// # Errors
///
/// Returns `BrowserError::Cdp` until Windows runtime validation is executed.
#[cfg(windows)]
pub async fn run_daemon(_options: DaemonOptions) -> Result<(), BrowserError> {
    Err(BrowserError::Cdp(
        "Windows daemon execution requires Windows host validation.".to_owned(),
    ))
}

#[derive(Default)]
struct TelemetryBuffer {
    http_statuses: Vec<u16>,
    unexpected_4xx_count: u32,
    uncaught_js_errors: Vec<String>,
    console_errors: Vec<String>,
    blocked_egress_count: u32,
    network_changed: bool,
}

impl TelemetryBuffer {
    fn reset(&mut self) {
        self.http_statuses.clear();
        self.unexpected_4xx_count = 0;
        self.uncaught_js_errors.clear();
        self.console_errors.clear();
        self.blocked_egress_count = 0;
        self.network_changed = false;
    }
}

struct DaemonState {
    page: Page,
    telemetry: Arc<Mutex<TelemetryBuffer>>,
    spinner_tracker: SpinnerTracker,
    run_dir: PathBuf,
    snap_seq: u64,
    last_refs: BTreeMap<String, String>,
    last_digest: BTreeMap<String, String>,
}

async fn spawn_and_configure_browser(
    options: &DaemonOptions,
) -> Result<
    (
        Browser,
        tokio::task::JoinHandle<()>,
        Page,
        Arc<Mutex<TelemetryBuffer>>,
        PathBuf,
    ),
    BrowserError,
> {
    let chrome = discover_browser_binary().ok_or(BrowserError::BrowserNotFound)?;
    let profile_dir = env::temp_dir().join(format!(
        "assay-profile-{}-{}",
        options.session,
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&profile_dir);
    fs::create_dir_all(&profile_dir)?;

    let mut builder = BrowserConfig::builder()
        .chrome_executable(chrome)
        .user_data_dir(&profile_dir)
        .no_sandbox()
        .arg("--headless=new")
        .arg("--disable-gpu")
        .arg("--disable-dev-shm-usage")
        .arg("--disable-background-networking")
        .arg("--no-first-run")
        .arg("--no-default-browser-check");

    if let Some(syslibs) = detect_user_syslibs_dir() {
        let current = env::var("LD_LIBRARY_PATH").unwrap_or_default();
        let merged = if current.is_empty() {
            syslibs.to_string_lossy().into_owned()
        } else {
            format!("{}:{current}", syslibs.to_string_lossy())
        };
        builder = builder.env("LD_LIBRARY_PATH", merged);
    }

    let config = builder.build().map_err(BrowserError::Cdp)?;
    let (browser, mut handler) = Browser::launch(config)
        .await
        .map_err(|err| BrowserError::Cdp(err.to_string()))?;

    let handler_task = tokio::spawn(async move {
        while let Some(event) = handler.next().await {
            if event.is_err() {
                break;
            }
        }
    });

    let page = browser
        .new_page("about:blank")
        .await
        .map_err(|err| BrowserError::Cdp(err.to_string()))?;

    page.execute(NetworkEnableParams::default())
        .await
        .map_err(|err| BrowserError::Cdp(err.to_string()))?;
    page.execute(RuntimeEnableParams::default())
        .await
        .map_err(|err| BrowserError::Cdp(err.to_string()))?;

    let mut block_patterns: Vec<String> = DEFAULT_EGRESS_BLOCK_PATTERNS
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    for custom in &options.block_urls {
        if !block_patterns.contains(custom) {
            block_patterns.push(custom.clone());
        }
    }
    let blocked_params = SetBlockedUrLsParams::builder()
        .url_patterns(
            block_patterns
                .into_iter()
                .map(|pattern| BlockPattern::new(pattern, true)),
        )
        .build();
    page.execute(blocked_params)
        .await
        .map_err(|err| BrowserError::Cdp(err.to_string()))?;

    let telemetry = Arc::new(Mutex::new(TelemetryBuffer::default()));
    attach_telemetry_listeners(&page, &telemetry).await?;

    Ok((browser, handler_task, page, telemetry, profile_dir))
}

async fn attach_telemetry_listeners(
    page: &Page,
    telemetry: &Arc<Mutex<TelemetryBuffer>>,
) -> Result<(), BrowserError> {
    let mut responses = page
        .event_listener::<EventResponseReceived>()
        .await
        .map_err(|err| BrowserError::Cdp(err.to_string()))?;
    let tel_resp = Arc::clone(telemetry);
    tokio::spawn(async move {
        while let Some(ev) = responses.next().await {
            let status = u16::try_from(ev.response.status).unwrap_or(0);
            if let Ok(mut buf) = tel_resp.lock() {
                buf.network_changed = true;
                buf.http_statuses.push(status);
                if (400..500).contains(&status) && !ev.response.url.ends_with("/favicon.ico") {
                    buf.unexpected_4xx_count += 1;
                }
            }
        }
    });

    let mut failed = page
        .event_listener::<EventLoadingFailed>()
        .await
        .map_err(|err| BrowserError::Cdp(err.to_string()))?;
    let tel_fail = Arc::clone(telemetry);
    tokio::spawn(async move {
        while let Some(ev) = failed.next().await {
            if ev.blocked_reason == Some(BlockedReason::Inspector)
                && let Ok(mut buf) = tel_fail.lock()
            {
                buf.blocked_egress_count += 1;
            }
        }
    });

    let mut exceptions = page
        .event_listener::<EventExceptionThrown>()
        .await
        .map_err(|err| BrowserError::Cdp(err.to_string()))?;
    let tel_exc = Arc::clone(telemetry);
    tokio::spawn(async move {
        while let Some(ev) = exceptions.next().await {
            let detail = ev
                .exception_details
                .exception
                .as_ref()
                .and_then(|o| o.description.clone())
                .unwrap_or_else(|| ev.exception_details.text.clone());
            if let Ok(mut buf) = tel_exc.lock() {
                buf.uncaught_js_errors.push(detail);
            }
        }
    });

    let mut console = page
        .event_listener::<EventConsoleApiCalled>()
        .await
        .map_err(|err| BrowserError::Cdp(err.to_string()))?;
    let tel_con = Arc::clone(telemetry);
    tokio::spawn(async move {
        while let Some(ev) = console.next().await {
            if matches!(ev.r#type, ConsoleApiCalledType::Error)
                && let Ok(mut buf) = tel_con.lock()
            {
                buf.console_errors.push(format!("console.error ({})", ev.args.len()));
            }
        }
    });

    Ok(())
}

#[cfg(unix)]
async fn handle_unix_client(stream: tokio::net::UnixStream, state: &mut DaemonState) -> bool {
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();
    let Ok(Some(line)) = lines.next_line().await else {
        return false;
    };
    let req: IpcRequest = match serde_json::from_str(&line) {
        Ok(parsed) => parsed,
        Err(err) => {
            let resp = IpcResponse::Error {
                message: err.to_string(),
            };
            let _ = write_json_line(&mut writer, &resp).await;
            return false;
        }
    };

    if matches!(req, IpcRequest::Ping { .. }) {
        let _ = write_json_line(&mut writer, &IpcResponse::Ok { payload: None }).await;
        return false;
    }
    if matches!(req, IpcRequest::ResetPage { .. }) {
        let resp = match reset_page_state(state).await {
            Ok(()) => IpcResponse::Ok { payload: None },
            Err(err) => IpcResponse::Error {
                message: err.to_string(),
            },
        };
        let _ = write_json_line(&mut writer, &resp).await;
        return false;
    }
    if matches!(req, IpcRequest::Close { .. }) {
        let _ = write_json_line(&mut writer, &IpcResponse::Ok { payload: None }).await;
        return true;
    }

    let resp = match execute_request(state, req).await {
        Ok(payload) => IpcResponse::Ok {
            payload: Some(Box::new(payload)),
        },
        Err(err) => IpcResponse::Error {
            message: err.to_string(),
        },
    };
    let _ = write_json_line(&mut writer, &resp).await;
    false
}

async fn reset_page_state(state: &mut DaemonState) -> Result<(), BrowserError> {
    let _ = state
        .page
        .evaluate("(() => { try { localStorage.clear(); sessionStorage.clear(); } catch (_) {} })()")
        .await;
    state
        .page
        .goto("about:blank")
        .await
        .map_err(|err| BrowserError::Cdp(err.to_string()))?;
    if let Ok(mut buf) = state.telemetry.lock() {
        buf.reset();
    }
    state.spinner_tracker.reset();
    state.last_refs.clear();
    state.last_digest.clear();
    Ok(())
}

async fn execute_request(
    state: &mut DaemonState,
    req: IpcRequest,
) -> Result<IpcActionPayload, BrowserError> {
    if let Ok(mut buf) = state.telemetry.lock() {
        buf.reset();
    }
    let prev_refs = state.last_refs.clone();
    let prev_digest = state.last_digest.clone();

    match req {
        IpcRequest::Open { url, .. } => {
            state.spinner_tracker.reset();
            state
                .page
                .goto(url)
                .await
                .map_err(|err| BrowserError::Cdp(err.to_string()))?;
        }
        IpcRequest::Click { target, .. } => {
            let selector = resolve_target_selector(&target, &state.last_refs)?;
            let (cx, cy) =
                wait_until_actionable(&state.page, &selector, &ActionabilityConfig::default())
                    .await?;
            state
                .page
                .click(Point::new(cx, cy))
                .await
                .map_err(|err| BrowserError::Cdp(err.to_string()))?;
        }
        IpcRequest::Fill { target, value, .. } => {
            let selector = resolve_target_selector(&target, &state.last_refs)?;
            let (cx, cy) =
                wait_until_actionable(&state.page, &selector, &ActionabilityConfig::default())
                    .await?;
            let _ = state.page.click(Point::new(cx, cy)).await;
            fill_element_value(&state.page, &selector, &value).await?;
        }
        IpcRequest::Press { target, key, .. } => {
            let selector = resolve_target_selector(&target, &state.last_refs)?;
            let (cx, cy) =
                wait_until_actionable(&state.page, &selector, &ActionabilityConfig::default())
                    .await?;
            let _ = state.page.click(Point::new(cx, cy)).await;
            dispatch_key_press(&state.page, &key).await?;
        }
        IpcRequest::Snapshot { .. }
        | IpcRequest::Ping { .. }
        | IpcRequest::ResetPage { .. }
        | IpcRequest::Close { .. } => {}
    }

    sleep(Duration::from_millis(ACTION_SETTLE_MS)).await;
    capture_snapshot(state, &prev_refs, &prev_digest).await
}

fn resolve_target_selector(
    target: &str,
    last_refs: &BTreeMap<String, String>,
) -> Result<String, BrowserError> {
    if target.starts_with('@') {
        return last_refs
            .get(target)
            .cloned()
            .ok_or_else(|| BrowserError::UnknownRef(target.to_owned()));
    }
    Ok(target.to_owned())
}

async fn fill_element_value(page: &Page, selector: &str, value: &str) -> Result<(), BrowserError> {
    let enc_sel = serde_json::to_string(selector)?;
    let enc_val = serde_json::to_string(value)?;
    let js = format!(
        r"(() => {{
  const el = document.querySelector({enc_sel});
  if (!el) return false;
  el.focus();
  const proto = Object.getPrototypeOf(el);
  const desc = Object.getOwnPropertyDescriptor(proto, 'value');
  if (desc && desc.set) {{ desc.set.call(el, {enc_val}); }} else {{ el.value = {enc_val}; }}
  el.dispatchEvent(new Event('input', {{ bubbles: true }}));
  el.dispatchEvent(new Event('change', {{ bubbles: true }}));
  return true;
}})()"
    );
    page.evaluate(js)
        .await
        .map_err(|err| BrowserError::Cdp(err.to_string()))?;
    Ok(())
}

async fn dispatch_key_press(page: &Page, key: &str) -> Result<(), BrowserError> {
    let down = DispatchKeyEventParams::builder()
        .r#type(DispatchKeyEventType::KeyDown)
        .key(key)
        .build()
        .map_err(BrowserError::Cdp)?;
    let up = DispatchKeyEventParams::builder()
        .r#type(DispatchKeyEventType::KeyUp)
        .key(key)
        .build()
        .map_err(BrowserError::Cdp)?;
    page.execute(down)
        .await
        .map_err(|err| BrowserError::Cdp(err.to_string()))?;
    page.execute(up)
        .await
        .map_err(|err| BrowserError::Cdp(err.to_string()))?;
    Ok(())
}

#[derive(Deserialize)]
struct DomExtraction {
    route: String,
    active_overlay: Option<String>,
    digest: BTreeMap<String, String>,
    has_canvas: bool,
    refs: Vec<RefEntry>,
}

async fn capture_snapshot(
    state: &mut DaemonState,
    prev_refs: &BTreeMap<String, String>,
    prev_digest: &BTreeMap<String, String>,
) -> Result<IpcActionPayload, BrowserError> {
    let spinner_elapsed_ms = state
        .spinner_tracker
        .measure_page(&state.page, SpinnerConfig::default())
        .await?;
    let extracted: DomExtraction = extract_ax_and_digest(&state.page).await?;
    let raw_affordances: Vec<RawAffordance> = extracted
        .refs
        .iter()
        .map(|entry| RawAffordance {
            role: entry.role.clone(),
            label: entry.label.clone(),
            enabled: entry.enabled,
            selected_or_checked: entry.selected_or_checked,
            expanded: entry.expanded,
        })
        .collect();

    let node = normalize_and_hash_state(
        &extracted.route,
        extracted.active_overlay.as_deref(),
        &raw_affordances,
        &extracted.digest,
    );

    let new_refs: BTreeMap<String, String> = extracted
        .refs
        .iter()
        .map(|r| (r.ref_id.clone(), r.selector.clone()))
        .collect();
    let has_unlabeled = extracted.refs.iter().any(|r| r.label.trim().is_empty());
    let snapshot_file = SnapshotFile {
        route: node.normalized_route.clone(),
        state_id: node.id.0.clone(),
        digest: node.digest.clone(),
        vision_fallback_recommended: extracted.has_canvas || has_unlabeled,
        refs: extracted.refs,
    };

    let artifacts_dir = state.run_dir.join("artifacts");
    fs::create_dir_all(&artifacts_dir)?;
    let snap_name = format!("snap-{}.yaml", state.snap_seq);
    state.snap_seq += 1;
    let snap_path = artifacts_dir.join(&snap_name);
    let yaml = serde_yaml::to_string(&snapshot_file)
        .map_err(|err| BrowserError::Cdp(err.to_string()))?;
    fs::write(&snap_path, yaml)?;

    let (http_statuses, unexpected_4xx_count, uncaught_js_errors, console_errors, blocked_egress, net_changed) =
        drain_telemetry(&state.telemetry);

    let telemetry = NetworkConsoleSummary {
        http_statuses,
        unexpected_4xx_count,
        uncaught_js_errors,
        console_errors,
        dom_changed: new_refs != *prev_refs,
        network_changed: net_changed,
        digest_changed: node.digest != *prev_digest,
        spinner_elapsed_ms,
    };

    state.last_refs = new_refs;
    state.last_digest = node.digest.clone();

    Ok(IpcActionPayload {
        state_id: node.id.0.clone(),
        route: node.normalized_route.clone(),
        snapshot_path: format!("artifacts/{snap_name}"),
        ref_count: snapshot_file.refs.len(),
        blocked_egress_count: blocked_egress,
        telemetry,
        state_node: node,
    })
}

fn drain_telemetry(
    telemetry: &Arc<Mutex<TelemetryBuffer>>,
) -> (Vec<u16>, u32, Vec<String>, Vec<String>, u32, bool) {
    let Ok(buf) = telemetry.lock() else {
        return (Vec::new(), 0, Vec::new(), Vec::new(), 0, false);
    };
    (
        buf.http_statuses.clone(),
        buf.unexpected_4xx_count,
        buf.uncaught_js_errors.clone(),
        buf.console_errors.clone(),
        buf.blocked_egress_count,
        buf.network_changed,
    )
}

async fn extract_ax_and_digest(page: &Page) -> Result<DomExtraction, BrowserError> {
    let js = r#"(() => {
  const path = window.location.pathname || '/';
  const overlayEl = document.querySelector('[role="dialog"], dialog[open]');
  const activeOverlay = overlayEl ? (overlayEl.getAttribute('aria-label') || overlayEl.tagName.toLowerCase()) : null;
  let digest = {};
  try {
    if (typeof window.__ASSAY_STATE_DIGEST__ === 'function') {
      const raw = window.__ASSAY_STATE_DIGEST__() || {};
      for (const [k, v] of Object.entries(raw)) { digest[String(k)] = String(v); }
    }
  } catch (_) { digest = {}; }
  const selectorCss = (el, idx) => {
    const testId = el.getAttribute('data-testid');
    if (testId) return `[data-testid="${testId.replace(/"/g, '\\"')}"]`;
    if (el.id) return `#${CSS.escape(el.id)}`;
    return `[data-assay-ref="@e${idx}"]`;
  };
  const getLabel = (el) => {
    const aria = el.getAttribute('aria-label');
    if (aria && aria.trim()) return aria.trim();
    const labelledBy = el.getAttribute('aria-labelledby');
    if (labelledBy) {
      const target = document.getElementById(labelledBy);
      if (target && target.innerText.trim()) return target.innerText.trim();
    }
    if (el.id) {
      const lbl = document.querySelector(`label[for="${CSS.escape(el.id)}"]`);
      if (lbl && lbl.innerText.trim()) return lbl.innerText.trim();
    }
    const text = (el.innerText || el.value || '').trim();
    if (text) return text.slice(0, 80);
    for (const attr of ['data-testid', 'name', 'placeholder', 'title', 'id']) {
      const v = el.getAttribute(attr);
      if (v && v.trim()) return v.trim();
    }
    return '';
  };
  const roleOf = (el) => {
    const explicit = el.getAttribute('role');
    if (explicit) return explicit.toLowerCase();
    const tag = el.tagName.toLowerCase();
    if (tag === 'a') return 'link';
    if (tag === 'input') return el.type === 'checkbox' ? 'checkbox' : 'textbox';
    if (tag === 'textarea') return 'textbox';
    if (tag === 'select') return 'combobox';
    return tag;
  };
  const query = 'button, a[href], input:not([type="hidden"]), select, textarea, [role="button"], [role="link"], [role="textbox"], [role="checkbox"], [role="tab"], [role="menuitem"]';
  const els = Array.from(document.querySelectorAll(query));
  const refs = [];
  let idx = 1;
  for (const el of els) {
    const refId = `@e${idx}`;
    el.setAttribute('data-assay-ref', refId);
    const expandedAttr = el.getAttribute('aria-expanded');
    const expanded = expandedAttr === 'true' ? true : (expandedAttr === 'false' ? false : null);
    const checked = el.tagName.toLowerCase() === 'input' && (el.type === 'checkbox' || el.type === 'radio') ? !!el.checked : null;
    refs.push({
      ref: refId,
      role: roleOf(el),
      label: getLabel(el),
      enabled: !el.disabled && el.getAttribute('aria-disabled') !== 'true',
      selected_or_checked: checked,
      expanded,
      selector: selectorCss(el, idx),
    });
    idx += 1;
  }
  const hasCanvas = document.querySelector('canvas') !== null;
  return { route: path, active_overlay: activeOverlay, digest, has_canvas: hasCanvas, refs };
})()"#;

    let evaluated = page
        .evaluate(js)
        .await
        .map_err(|err| BrowserError::Cdp(err.to_string()))?;
    let value: serde_json::Value = evaluated
        .into_value()
        .map_err(|err| BrowserError::Cdp(err.to_string()))?;
    Ok(serde_json::from_value(value)?)
}

#[cfg(unix)]
async fn send_unix_request(
    sock_path: &Path,
    request: &IpcRequest,
) -> Result<IpcResponse, BrowserError> {
    let stream = tokio::net::UnixStream::connect(sock_path).await?;
    let (reader, mut writer) = stream.into_split();
    write_json_line(&mut writer, request).await?;
    let mut lines = BufReader::new(reader).lines();
    let Some(line) = lines.next_line().await? else {
        return Err(BrowserError::Remote("daemon closed connection".to_owned()));
    };
    Ok(serde_json::from_str(&line)?)
}

async fn write_json_line<W: AsyncWriteExt + Unpin, T: Serialize>(
    writer: &mut W,
    value: &T,
) -> Result<(), BrowserError> {
    let mut encoded = serde_json::to_string(value)?;
    encoded.push('\n');
    writer.write_all(encoded.as_bytes()).await?;
    writer.flush().await?;
    Ok(())
}

fn spawn_daemon_process(
    session: &str,
    run_dir: &Path,
    block_urls: &[String],
) -> Result<(), BrowserError> {
    let exe = env::current_exe()?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("internal-daemon")
        .arg("--session")
        .arg(session)
        .arg("--run-dir")
        .arg(run_dir)
        .arg("--idle-timeout-secs")
        .arg(DEFAULT_IDLE_TIMEOUT_SECS.to_string());
    for pattern in block_urls {
        cmd.arg("--block-url").arg(pattern);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd.spawn()?;
    Ok(())
}

fn find_under_cache(root: &Path) -> Option<PathBuf> {
    if !root.is_dir() {
        return None;
    }
    let mut dirs = Vec::new();
    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            }
        }
    }
    dirs.sort();
    dirs.reverse();
    for dir in dirs {
        for candidate in [
            dir.join("chrome-linux64/chrome"),
            dir.join("chrome-linux64/chrome-headless-shell"),
            dir.join("chrome"),
        ] {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(unix)]
fn set_dir_owner_only(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipc_auth_validation_enforces_constant_time_bearer_check() {
        assert!(validate_ipc_auth(None, None));
        assert!(validate_ipc_auth(Some("tok-abc"), Some("tok-abc")));
        assert!(!validate_ipc_auth(Some("tok-abc"), None));
        assert!(!validate_ipc_auth(Some("tok-abc"), Some("tok-abd")));
    }

    #[test]
    fn session_socket_path_never_lands_under_mnt() -> Result<(), BrowserError> {
        let sock = session_socket_path("phase1b-test")?;
        let text = sock.to_string_lossy();
        assert!(!text.starts_with("/mnt/"));
        assert!(text.ends_with("phase1b-test.sock"));
        Ok(())
    }
}
