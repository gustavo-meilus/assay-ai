//! Live headless Linux Chromium E2E test for Phase 1B `qa-smoke` and `CDP` daemon.

use std::fs;
use std::process::Command;
use std::time::Instant;

use assay_cli::ledger::store::LedgerStore;
use assay_cli::output::{MAX_STDOUT_TOKENS, estimate_tokens};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const BIN_PATH: &str = env!("CARGO_BIN_EXE_assay");

async fn spawn_five_route_fixture() -> Result<String, std::io::Error> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut req_buf = [0u8; 2048];
            let Ok(n) = stream.read(&mut req_buf).await else {
                continue;
            };
            if n == 0 {
                continue;
            }
            let req_text = String::from_utf8_lossy(&req_buf[..n]);
            let path = req_text
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/");
            let (status, content_type, body) = route_response(path);
            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes()).await;
        }
    });
    Ok(format!("http://127.0.0.1:{}", addr.port()))
}

fn route_response(path: &str) -> (&'static str, &'static str, &'static str) {
    match path {
        "/health" => ("200 OK", "application/json", r#"{"status":"ok"}"#),
        "/" => (
            "200 OK",
            "text/html; charset=utf-8",
            r#"<!doctype html><html><body>
              <h1>Home</h1>
              <a href="/catalog">Catalog</a>
              <a href="/checkout">Checkout</a>
              <script>
                window.__ASSAY_STATE_DIGEST__ = () => ({ auth_role: 'guest', page: 'home' });
                fetch('https://api.stripe.com/v1/charges').catch(() => {});
              </script>
            </body></html>"#,
        ),
        "/catalog" => (
            "200 OK",
            "text/html; charset=utf-8",
            r"<!doctype html><html><body>
              <h1>Catalog $49.99</h1>
              <button>Add to cart</button>
              <button>Add to cart</button>
              <button>Add to cart</button>
            </body></html>",
        ),
        "/checkout" => (
            "200 OK",
            "text/html; charset=utf-8",
            r#"<!doctype html><html><body>
              <h1>Checkout</h1>
              <input id="coupon" data-testid="coupon" type="text" placeholder="Coupon code" />
              <button id="apply" data-testid="apply-coupon" onclick="window.__applied='true'; document.getElementById('msg').textContent='Applied:' + document.getElementById('coupon').value;">Apply Coupon</button>
              <div id="msg"></div>
              <script>
                window.__applied = 'false';
                window.__ASSAY_STATE_DIGEST__ = () => ({ page: 'checkout', coupon_applied: window.__applied });
              </script>
            </body></html>"#,
        ),
        "/broken-api" => (
            "500 Internal Server Error",
            "text/html; charset=utf-8",
            "<!doctype html><html><body><h1>Internal Error</h1></body></html>",
        ),
        "/broken-js" => (
            "200 OK",
            "text/html; charset=utf-8",
            r"<!doctype html><html><body>
              <h1>Broken JS</h1>
              <script>
                window.addEventListener('load', () => {
                  throw new Error('SEEDED_UNCAUGHT_JS_FAULT');
                });
              </script>
            </body></html>",
        ),
        "/transient-spinner" => (
            "200 OK",
            "text/html; charset=utf-8",
            r#"<!doctype html><html><body>
              <h1>Transient Load</h1>
              <button data-testid="run-fast" onclick="const slot=document.getElementById('slot');slot.innerHTML='<div role=progressbar aria-busy=true data-testid=loading-spinner style=display:inline-block;padding:6px;>Loading...</div>';setTimeout(()=>{slot.innerHTML='<span>Loaded</span>';window.__loaded='true';},300);">Run Fast</button>
              <div id="slot"></div>
              <script>
                window.__loaded = 'false';
                window.__ASSAY_STATE_DIGEST__ = () => ({ page: 'transient_spinner', loaded: window.__loaded });
              </script>
            </body></html>"#,
        ),
        "/stalling-spinner" => (
            "200 OK",
            "text/html; charset=utf-8",
            r#"<!doctype html><html><body>
              <h1>Stalling Load</h1>
              <div role="status" aria-busy="true" data-testid="loading-spinner" style="display:inline-block;padding:6px;">Loading report...</div>
            </body></html>"#,
        ),
        "/favicon.ico" => ("204 No Content", "image/x-icon", ""),
        _ => ("404 Not Found", "text/plain", "not found"),
    }
}

fn run_cli(args: &[&str]) -> Result<(i32, String), Box<dyn std::error::Error>> {
    let output = Command::new(BIN_PATH).args(args).output()?;
    let code = output.status.code().unwrap_or(-1);
    let stdout = String::from_utf8(output.stdout)?;
    if code != 0 && code != 3 {
        let stderr = String::from_utf8_lossy(&output.stderr);
        eprintln!("cli stderr (code={code}): {stderr}");
    }
    assert!(
        estimate_tokens(&stdout) <= MAX_STDOUT_TOKENS,
        "CLI output exceeded 400-token ceiling: {stdout}"
    );
    if !stdout.trim().is_empty() {
        let _: serde_json::Value = serde_json::from_str(stdout.trim())?;
    }
    Ok((code, stdout))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn smoke_walk_catches_seeded_faults_and_verifies_ledger()
-> Result<(), Box<dyn std::error::Error>> {
    let base_url = spawn_five_route_fixture().await?;
    let tmp = tempfile::tempdir()?;
    let run_dir = tmp.path().join("run-smoke");

    // 1. Verify sandbox reset runner hits /health cleanly within < 5s.
    let assay_dir = tmp.path().join("assay");
    fs::create_dir_all(&assay_dir)?;
    let cfg_yaml = format!(
        "schema: qa-smoke\nsandbox:\n  baseUrl: {base_url}\n  resetCommand: true\n  healthUrl: {base_url}/health\n  resetTimeoutMs: 5000\n"
    );
    fs::write(assay_dir.join("config.yaml"), cfg_yaml)?;
    let (reset_code, reset_out) = run_cli(&[
        "sandbox",
        "reset",
        "--root",
        &tmp.path().to_string_lossy(),
        "--json",
    ])?;
    assert_eq!(reset_code, 0);
    assert!(reset_out.contains("\"health_status\":200"));

    // 2. Run zero-LLM qa-smoke across all 5 routes under 30s SLA.
    let start = Instant::now();
    let (walk_code, walk_out) = run_cli(&[
        "stg",
        "walk",
        "--base-url",
        &base_url,
        "--routes",
        "/,/catalog,/checkout,/broken-api,/broken-js",
        "--run-dir",
        &run_dir.to_string_lossy(),
        "--session",
        "e2e-smoke",
        "--json",
    ])?;
    let elapsed = start.elapsed();
    assert!(elapsed.as_secs() < 30, "qa-smoke exceeded 30s SLA: {elapsed:?}");
    assert_eq!(walk_code, 3, "expected exit code 3 on seeded Tier-1 faults: {walk_out}");

    let parsed: serde_json::Value = serde_json::from_str(walk_out.trim())?;
    assert_eq!(parsed["data"]["routes_walked"], 5);
    assert_eq!(parsed["data"]["ledger_valid"], true);
    let oracles = parsed["data"]["fault_oracles"]
        .as_array()
        .ok_or("missing fault_oracles array")?;
    assert!(oracles.iter().any(|v| v == "tier1.http_5xx"), "walk={walk_out}");
    assert!(
        oracles.iter().any(|v| v == "tier1.uncaught_js_error"),
        "walk={walk_out}"
    );
    assert!(
        oracles.iter().all(|v| v != "tier1.spinner_timeout"),
        "unexpected spinner_timeout on 5-route smoke walk: {walk_out}"
    );

    // 3. Verify @ref snapshot YAML files and hash-chained ledger.jsonl on disk.
    for idx in 0..5 {
        let snap_path = run_dir.join(format!("artifacts/snap-{idx}.yaml"));
        assert!(snap_path.exists(), "missing snapshot {}", snap_path.display());
        let text = fs::read_to_string(&snap_path)?;
        assert!(text.contains("state_id:"));
        if idx == 1 {
            assert!(text.contains("@e1"), "catalog snapshot missing @e1: {text}");
        }
    }
    let ledger = LedgerStore::new(run_dir.join("ledger.jsonl"));
    let entries = ledger.read_and_verify()?;
    assert!(entries.len() >= 7);

    // 4. Verify live interactive fill + click + 4-stage actionability over Unix socket.
    verify_interactive_checkout(&base_url, &tmp.path().join("run-browser"))?;
    Ok(())
}

fn verify_interactive_checkout(
    base_url: &str,
    interactive_dir: &std::path::Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let dir_str = interactive_dir.to_string_lossy().into_owned();
    let (open_code, open_out) = run_cli(&[
        "browser",
        "open",
        &format!("{base_url}/checkout"),
        "--session",
        "e2e-interactive",
        "--run-dir",
        &dir_str,
        "--json",
    ])?;
    assert_eq!(open_code, 0, "open={open_out}");
    let open_json: serde_json::Value = serde_json::from_str(open_out.trim())?;
    let sock_path = open_json["data"]["socket_path"]
        .as_str()
        .ok_or("missing socket_path")?;
    assert!(!sock_path.starts_with("/mnt/"), "socket leaked to /mnt: {sock_path}");

    let (fill_code, _) = run_cli(&[
        "browser",
        "fill",
        "@e1",
        "SAVE10",
        "--session",
        "e2e-interactive",
        "--run-dir",
        &dir_str,
        "--json",
    ])?;
    assert_eq!(fill_code, 0);

    let (click_code, click_out) = run_cli(&[
        "browser",
        "click",
        "@e2",
        "--session",
        "e2e-interactive",
        "--run-dir",
        &dir_str,
        "--json",
    ])?;
    assert_eq!(click_code, 0, "click={click_out}");
    let click_json: serde_json::Value = serde_json::from_str(click_out.trim())?;
    let snap_rel = click_json["data"]["snapshot_path"]
        .as_str()
        .ok_or("missing snapshot_path")?;
    let snap_text = fs::read_to_string(interactive_dir.join(snap_rel))?;
    assert!(
        snap_text.contains("coupon_applied: 'true'")
            || snap_text.contains("coupon_applied: \"true\""),
        "expected digest flip after fill+click: {snap_text}"
    );

    let (close_code, _) = run_cli(&[
        "browser",
        "close",
        "--session",
        "e2e-interactive",
        "--json",
    ])?;
    assert_eq!(close_code, 0);
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn spinner_telemetry_distinguishes_transient_vs_stalling()
-> Result<(), Box<dyn std::error::Error>> {
    let base_url = spawn_five_route_fixture().await?;
    let tmp = tempfile::tempdir()?;
    verify_transient_spinner(&base_url, tmp.path())?;
    verify_stalling_spinner(&base_url, tmp.path())?;
    Ok(())
}

fn verify_transient_spinner(
    base_url: &str,
    tmp_root: &std::path::Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let tdir_s = tmp_root.join("run-transient").to_string_lossy().into_owned();
    let (open_code, open_out) = run_cli(&[
        "browser",
        "open",
        &format!("{base_url}/transient-spinner"),
        "--session",
        "e2e-spinner-transient",
        "--run-dir",
        &tdir_s,
        "--json",
    ])?;
    assert_eq!(open_code, 0, "open={open_out}");
    let (click_code, click_out) = run_cli(&[
        "browser",
        "click",
        "@e1",
        "--session",
        "e2e-spinner-transient",
        "--run-dir",
        &tdir_s,
        "--json",
    ])?;
    assert_eq!(click_code, 0, "click={click_out}");
    let click_json: serde_json::Value = serde_json::from_str(click_out.trim())?;
    let transient_ms = click_json["data"]["spinner_elapsed_ms"]
        .as_u64()
        .ok_or("missing spinner_elapsed_ms")?;
    assert!(
        transient_ms > 0 && transient_ms < 5_000,
        "expected transient spinner in (0, 5000) ms, got {transient_ms}: {click_out}"
    );
    let _ = run_cli(&[
        "browser",
        "close",
        "--session",
        "e2e-spinner-transient",
        "--json",
    ])?;

    let (tw_code, tw_out) = run_cli(&[
        "stg",
        "walk",
        "--base-url",
        base_url,
        "--routes",
        "/transient-spinner",
        "--run-dir",
        &tmp_root.join("walk-transient").to_string_lossy(),
        "--session",
        "e2e-walk-transient",
        "--json",
    ])?;
    assert_eq!(tw_code, 0, "unexpected fault on /transient-spinner: {tw_out}");
    Ok(())
}

fn verify_stalling_spinner(
    base_url: &str,
    tmp_root: &std::path::Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let sdir_s = tmp_root.join("run-stall").to_string_lossy().into_owned();
    let (sopen_code, sopen_out) = run_cli(&[
        "browser",
        "open",
        &format!("{base_url}/stalling-spinner"),
        "--session",
        "e2e-spinner-stall",
        "--run-dir",
        &sdir_s,
        "--json",
    ])?;
    assert_eq!(sopen_code, 0, "stall open={sopen_out}");
    let sopen_json: serde_json::Value = serde_json::from_str(sopen_out.trim())?;
    let stall_ms = sopen_json["data"]["spinner_elapsed_ms"]
        .as_u64()
        .ok_or("missing stall spinner_elapsed_ms")?;
    assert!(
        stall_ms > 10_000,
        "expected stall spinner > 10000 ms, got {stall_ms}: {sopen_out}"
    );
    let _ = run_cli(&[
        "browser",
        "close",
        "--session",
        "e2e-spinner-stall",
        "--json",
    ])?;

    let (sw_code, sw_out) = run_cli(&[
        "stg",
        "walk",
        "--base-url",
        base_url,
        "--routes",
        "/stalling-spinner",
        "--run-dir",
        &tmp_root.join("walk-stall").to_string_lossy(),
        "--session",
        "e2e-walk-stall",
        "--json",
    ])?;
    assert_eq!(sw_code, 3, "expected exit 3 on stalling spinner: {sw_out}");
    let sw_json: serde_json::Value = serde_json::from_str(sw_out.trim())?;
    let oracles = sw_json["data"]["fault_oracles"]
        .as_array()
        .ok_or("missing fault_oracles")?;
    assert!(
        oracles.iter().any(|v| v == "tier1.spinner_timeout"),
        "expected tier1.spinner_timeout: {sw_out}"
    );
    Ok(())
}
