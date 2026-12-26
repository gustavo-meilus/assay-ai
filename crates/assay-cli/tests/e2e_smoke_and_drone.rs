//! Live headless Linux Chromium E2E proof for Phase 3 (`qa-exploratory`).
//!
//! Run explicitly with:
//! `cargo test --workspace --test e2e_smoke_and_drone -- --ignored --nocapture`

use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use assay_cli::ledger::store::LedgerStore;
use assay_cli::output::{MAX_STDOUT_TOKENS, estimate_tokens};
use assay_core::model::{StepAction, TransitionStep};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tree_sitter::Parser;

const BIN_PATH: &str = env!("CARGO_BIN_EXE_assay");

async fn spawn_phase3_fixture() -> Result<String, std::io::Error> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let flaky_hits = Arc::new(AtomicUsize::new(0));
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
            let (status, content_type, body) = route_response(path, &flaky_hits);
            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes()).await;
        }
    });
    Ok(format!("http://127.0.0.1:{}", addr.port()))
}

fn route_response(path: &str, flaky_hits: &AtomicUsize) -> (&'static str, &'static str, &'static str) {
    match path {
        "/health" => ("200 OK", "application/json", r#"{"status":"ok"}"#),
        "/reset" => ("200 OK", "application/json", r#"{"reset":true}"#),
        "/shop" => (
            "200 OK",
            "text/html; charset=utf-8",
            r#"<!doctype html><html><body>
              <h1>Shop</h1>
              <button data-testid="noise-1" onclick="this.dataset.hit='1'">Info 1</button>
              <button data-testid="noise-2" onclick="this.dataset.hit='1'">Info 2</button>
              <button data-testid="noise-3" onclick="this.dataset.hit='1'">Info 3</button>
              <button data-testid="noise-4" onclick="this.dataset.hit='1'">Info 4</button>
              <button data-testid="noise-5" onclick="this.dataset.hit='1'">Info 5</button>
              <button data-testid="noise-6" onclick="this.dataset.hit='1'">Info 6</button>
              <input data-testid="promo-input" type="text" placeholder="Promo" />
              <button data-testid="apply-promo" onclick="if (document.querySelector('[data-testid=promo-input]').value === 'VIP50') { window.__discount = 'stale_overcharge'; document.getElementById('msg').textContent = 'Order Confirmed'; }">Apply</button>
              <div id="msg"></div>
              <script>
                window.__discount = 'none';
                window.__ASSAY_STATE_DIGEST__ = () => ({ page: 'shop', discount_state: window.__discount });
              </script>
            </body></html>"#,
        ),
        "/base-shop" => (
            "200 OK",
            "text/html; charset=utf-8",
            r#"<!doctype html><html><body>
              <h1>Shop</h1>
              <input data-testid="promo-input" type="text" placeholder="Promo" />
              <button data-testid="apply-promo" onclick="if (document.querySelector('[data-testid=promo-input]').value === 'VIP50') { window.__discount = 'applied_50'; document.getElementById('msg').textContent = 'Order Confirmed'; }">Apply</button>
              <div id="msg"></div>
              <script>
                window.__discount = 'none';
                window.__ASSAY_STATE_DIGEST__ = () => ({ page: 'shop', discount_state: window.__discount });
              </script>
            </body></html>"#,
        ),
        "/flaky" => {
            let hit = flaky_hits.fetch_add(1, Ordering::SeqCst);
            if hit.is_multiple_of(3) {
                (
                    "500 Internal Server Error",
                    "text/html; charset=utf-8",
                    "<!doctype html><html><body><h1>Flaky 500</h1></body></html>",
                )
            } else {
                (
                    "200 OK",
                    "text/html; charset=utf-8",
                    "<!doctype html><html><body><h1>Flaky OK</h1></body></html>",
                )
            }
        }
        "/favicon.ico" => ("204 No Content", "image/x-icon", ""),
        _ => ("404 Not Found", "text/plain", "not found"),
    }
}

fn run_cli(args: &[&str]) -> Result<(i32, String), Box<dyn std::error::Error>> {
    let output = Command::new(BIN_PATH).args(args).output()?;
    let code = output.status.code().unwrap_or(-1);
    let stdout = String::from_utf8(output.stdout)?;
    assert!(
        estimate_tokens(&stdout) <= MAX_STDOUT_TOKENS,
        "CLI stdout exceeded 400 tokens: {stdout}"
    );
    if !stdout.trim().is_empty() {
        let _: serde_json::Value = serde_json::from_str(stdout.trim())?;
    }
    Ok((code, stdout))
}

fn write_config_and_predicates(
    root: &Path,
    base_url: &str,
) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    let assay_dir = root.join("assay");
    fs::create_dir_all(&assay_dir)?;
    let cfg = format!(
        "schema: qa-exploratory\nsandbox:\n  baseUrl: {base_url}\n  resetCommand: true\n  healthUrl: {base_url}/health\n  resetTimeoutMs: 5000\n"
    );
    fs::write(assay_dir.join("config.yaml"), cfg)?;
    let preds = root.join("predicates.yaml");
    fs::write(
        &preds,
        "\
- kind: digest_not_equals
  oracle_id: tier2.no_stale_overcharge
  key: discount_state
  forbidden: stale_overcharge
",
    )?;
    Ok(preds)
}

fn nine_step_aliasing_steps() -> Vec<TransitionStep> {
    let mut steps = vec![TransitionStep {
        step_index: 0,
        action: StepAction::Open {
            url: "/shop".to_owned(),
        },
        expected_route: Some("/shop".to_owned()),
    }];
    for idx in 1..=6u32 {
        steps.push(TransitionStep {
            step_index: idx,
            action: StepAction::Click {
                target: format!("[data-testid=\"noise-{idx}\"]"),
            },
            expected_route: None,
        });
    }
    steps.push(TransitionStep {
        step_index: 7,
        action: StepAction::Fill {
            target: "[data-testid=\"promo-input\"]".to_owned(),
            value: "VIP50".to_owned(),
        },
        expected_route: None,
    });
    steps.push(TransitionStep {
        step_index: 8,
        action: StepAction::Click {
            target: "[data-testid=\"apply-promo\"]".to_owned(),
        },
        expected_route: None,
    });
    steps
}

fn assert_valid_ts_syntax(ts_code: &str) -> Result<(), Box<dyn std::error::Error>> {
    let mut parser = Parser::new();
    let lang = tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into();
    parser.set_language(&lang)?;
    let tree = parser
        .parse(ts_code, None)
        .ok_or("tree-sitter failed to parse graduated .spec.ts")?;
    assert!(!tree.root_node().has_error(), "syntax error in spec:\n{ts_code}");
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires live headless Linux Chromium inside WSL2"]
async fn e2e_drone_confirms_shrinks_graduates_and_quarantines_flake()
-> Result<(), Box<dyn std::error::Error>> {
    let base_url = spawn_phase3_fixture().await?;
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let run_dir = root.join("assay/runs/exp-1");
    fs::create_dir_all(&run_dir)?;
    let preds_path = write_config_and_predicates(root, &base_url)?;
    let root_s = root.to_string_lossy().into_owned();
    let run_s = run_dir.to_string_lossy().into_owned();
    let preds_s = preds_path.to_string_lossy().into_owned();

    // 1. Snapshot STG frontier (K <= 10, max_states_per_route == 15).
    let (snap_code, snap_out) = run_cli(&[
        "stg",
        "snapshot",
        "--run-dir",
        &run_s,
        "--url",
        &format!("{base_url}/shop"),
        "--session",
        "p3-snap",
        "--impact-route",
        "/shop",
        "--limit",
        "10",
        "--json",
    ])?;
    assert_eq!(snap_code, 0, "snap={snap_out}");
    let snap_json: serde_json::Value = serde_json::from_str(snap_out.trim())?;
    assert_eq!(snap_json["data"]["max_states_per_route"], 15);
    let top_edges = snap_json["data"]["top_edges"]
        .as_array()
        .ok_or("missing top_edges")?;
    assert!(!top_edges.is_empty() && top_edges.len() <= 10);
    let _ = run_cli(&["browser", "close", "--session", "p3-snap", "--json"])?;

    // 2. Record & verify 9-step state-aliasing lead (3/3 confirm + shrink <= 4 + counterfactual).
    verify_aliasing_confirm_shrink_and_graduate(&base_url, root, &run_dir, &root_s, &run_s, &preds_s)?;

    // 3. Record & verify 1-in-3 stochastic flake -> FLAKY_SUSPECT, rejected by graduate.
    verify_flaky_quarantine(&base_url, root, &run_dir, &root_s, &run_s)?;

    // 4. Verify full SHA-256 hash chain on ledger.jsonl after all Drone + graduate appends.
    let entries = LedgerStore::new(run_dir.join("ledger.jsonl")).read_and_verify()?;
    assert!(entries.len() >= 10, "expected >= 10 ledger entries, got {}", entries.len());
    eprintln!("ledger verified entries: {}", entries.len());
    Ok(())
}

fn verify_aliasing_confirm_shrink_and_graduate(
    base_url: &str,
    root: &Path,
    run_dir: &Path,
    root_s: &str,
    run_s: &str,
    preds_s: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let aliasing_steps_path = root.join("aliasing-steps.json");
    fs::write(
        &aliasing_steps_path,
        serde_json::to_string(&nine_step_aliasing_steps())?,
    )?;
    let (rec_code, rec_out) = run_cli(&[
        "lead",
        "record",
        "--lead-id",
        "lead-aliasing",
        "--oracle-id",
        "tier2.no_stale_overcharge",
        "--ledger-seq",
        "1",
        "--steps-file",
        &aliasing_steps_path.to_string_lossy(),
        "--run-dir",
        run_s,
        "--json",
    ])?;
    assert_eq!(rec_code, 0, "lead={rec_out}");
    assert!(rec_out.contains("UNVERIFIED_LEAD"));

    let (dv_code, dv_out) = run_cli(&[
        "drone",
        "verify",
        "lead-aliasing",
        "--run-dir",
        run_s,
        "--root",
        root_s,
        "--predicates",
        preds_s,
        "--base-counterfactual-url",
        &format!("{base_url}/base-shop"),
        "--json",
    ])?;
    assert_eq!(dv_code, 0, "drone={dv_out}");
    let dv_json: serde_json::Value = serde_json::from_str(dv_out.trim())?;
    eprintln!("aliasing verdict: {dv_out}");
    assert_eq!(dv_json["data"]["disposition"], "confirmed");
    assert_eq!(dv_json["data"]["replays_failed"], 3);
    assert_eq!(dv_json["data"]["replays_total"], 3);
    assert_eq!(dv_json["data"]["original_steps"], 9);
    let shrunk = dv_json["data"]["shrunk_steps"]
        .as_u64()
        .ok_or("missing shrunk_steps")?;
    let probes = dv_json["data"]["probes_used"]
        .as_u64()
        .ok_or("missing probes_used")?;
    assert!(shrunk <= 4, "expected <= 4 shrunk steps, got {shrunk}");
    assert!(probes <= 16, "expected <= 16 probes, got {probes}");
    assert_eq!(dv_json["data"]["counterfactual_regressed_on_pr"], true);
    assert_eq!(dv_json["data"]["ledger_valid"], true);

    let verdict_path = run_dir.join("verdicts/lead-aliasing.json");
    let (grad_code, grad_out) = run_cli(&[
        "graduate",
        &verdict_path.to_string_lossy(),
        "--format",
        "both",
        "--root",
        root_s,
        "--run-dir",
        run_s,
        "--json",
    ])?;
    assert_eq!(grad_code, 0, "graduate={grad_out}");
    let spec_ts = fs::read_to_string(root.join("tests/generated/lead-aliasing.spec.ts"))?;
    assert_valid_ts_syntax(&spec_ts)?;
    assert!(spec_ts.contains("tier2.no_stale_overcharge"));
    let assay_yaml = fs::read_to_string(root.join("tests/generated/lead-aliasing.assay.yaml"))?;
    let yaml_doc: serde_yaml::Value = serde_yaml::from_str(&assay_yaml)?;
    assert_eq!(yaml_doc["replays"], "3/3");
    let yaml_steps = yaml_doc["steps"].as_sequence().ok_or("missing yaml steps")?;
    assert!(yaml_steps.len() <= 4, "expected <= 4 steps in yaml, got {}", yaml_steps.len());
    Ok(())
}

fn verify_flaky_quarantine(
    _base_url: &str,
    root: &Path,
    run_dir: &Path,
    root_s: &str,
    run_s: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let flaky_steps_path = root.join("flaky-steps.json");
    let flaky_steps = vec![TransitionStep {
        step_index: 0,
        action: StepAction::Open {
            url: "/flaky".to_owned(),
        },
        expected_route: Some("/flaky".to_owned()),
    }];
    fs::write(&flaky_steps_path, serde_json::to_string(&flaky_steps)?)?;

    let (frec_code, _) = run_cli(&[
        "lead",
        "record",
        "--lead-id",
        "lead-flaky",
        "--oracle-id",
        "tier1.http_5xx",
        "--steps-file",
        &flaky_steps_path.to_string_lossy(),
        "--run-dir",
        run_s,
        "--json",
    ])?;
    assert_eq!(frec_code, 0);

    let (fdv_code, fdv_out) = run_cli(&[
        "drone",
        "verify",
        "lead-flaky",
        "--run-dir",
        run_s,
        "--root",
        root_s,
        "--json",
    ])?;
    assert_eq!(fdv_code, 0, "flaky drone={fdv_out}");
    eprintln!("flaky verdict: {fdv_out}");
    let fdv_json: serde_json::Value = serde_json::from_str(fdv_out.trim())?;
    assert_eq!(fdv_json["data"]["disposition"], "flaky_suspect");
    assert_eq!(fdv_json["data"]["replays_failed"], 1);
    assert_eq!(fdv_json["data"]["replays_total"], 3);

    let flaky_verdict = run_dir.join("verdicts/lead-flaky.json");
    let (rej_code, rej_out) = run_cli(&[
        "graduate",
        &flaky_verdict.to_string_lossy(),
        "--format",
        "both",
        "--root",
        root_s,
        "--json",
    ])?;
    assert_ne!(rej_code, 0, "graduate must reject flaky_suspect: {rej_out}");
    assert!(rej_out.contains("rejected_unconfirmed"));
    assert!(!root.join("tests/generated/lead-flaky.spec.ts").exists());
    assert!(!root.join("tests/generated/lead-flaky.assay.yaml").exists());
    Ok(())
}
