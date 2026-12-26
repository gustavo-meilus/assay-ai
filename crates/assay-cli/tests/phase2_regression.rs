//! Phase 2 (`qa-pr-regression`) integration and performance tests.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use assay_cli::output::{MAX_STDOUT_TOKENS, estimate_tokens};
use assay_core::model::{NetworkConsoleSummary, RawAffordance, StepAction, StepCapture, TransitionStep};
use assay_core::stg::normalize_and_hash_state;

const BIN_PATH: &str = env!("CARGO_BIN_EXE_assay");

fn run_cli(args: &[&str]) -> Result<(i32, String), Box<dyn std::error::Error>> {
    let output = Command::new(BIN_PATH).args(args).output()?;
    let code = output.status.code().unwrap_or(-1);
    let stdout = String::from_utf8(output.stdout)?;
    assert!(
        estimate_tokens(&stdout) <= MAX_STDOUT_TOKENS,
        "CLI stdout exceeded 400-token ceiling: {stdout}"
    );
    if !stdout.trim().is_empty() {
        let _: serde_json::Value = serde_json::from_str(stdout.trim())?;
    }
    Ok((code, stdout))
}

fn run_git(repo: &Path, args: &[&str]) -> Result<String, Box<dyn std::error::Error>> {
    let output = Command::new("git").arg("-C").arg(repo).args(args).output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
    }
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

fn write_file(path: &Path, content: &str) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, content)?;
    Ok(())
}

fn init_fixture_repo(root: &Path) -> Result<String, Box<dyn std::error::Error>> {
    run_git(root, &["init", "-b", "main"])?;
    run_git(root, &["config", "user.email", "qa@assay.local"])?;
    run_git(root, &["config", "user.name", "assay-test"])?;

    let cfg = "\
schema: qa-pr-regression
impact:
  routeGlobs:
    - pattern: backend/payments/**
      routes:
        - /checkout
      tests:
        - tests/regression/checkout.spec.ts
";
    write_file(&root.join("assay/config.yaml"), cfg)?;
    write_file(
        &root.join("src/app/checkout/page.tsx"),
        "export default function Checkout() { return <button data-testid=\"pay-now\">Pay</button>; }\n",
    )?;
    write_file(
        &root.join("src/app/profile/page.tsx"),
        "export default function Profile() { return <button data-testid=\"save-bio\">Save</button>; }\n",
    )?;
    write_file(&root.join("backend/payments/charge.rs"), "pub fn charge() {}\n")?;
    write_file(
        &root.join("openapi.yaml"),
        "paths:\n  /api/checkout:\n    post:\n      summary: v1\n  /api/profile:\n    get:\n      summary: v1\n",
    )?;
    write_file(
        &root.join("tests/regression/checkout.spec.ts"),
        "test('checkout', async () => { expect(total).toBe(100); });\n",
    )?;
    write_file(
        &root.join("tests/regression/profile.spec.ts"),
        "test('profile', async () => { expect(bio).toBe('ok'); });\n",
    )?;

    run_git(root, &["add", "."])?;
    run_git(root, &["commit", "-m", "base"])?;
    run_git(root, &["rev-parse", "HEAD"])
}

#[test]
fn impact_analyzer_under_100ms_and_selects_exact_specs() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let base_sha = init_fixture_repo(root)?;

    write_file(
        &root.join("src/app/checkout/page.tsx"),
        "export default function Checkout() { return <form><input data-testid=\"promo-code\" /><button data-testid=\"pay-now\">Pay</button></form>; }\n",
    )?;
    write_file(&root.join("backend/payments/charge.rs"), "pub fn charge() { let _fee = 1; }\n")?;
    write_file(
        &root.join("openapi.yaml"),
        "paths:\n  /api/checkout:\n    post:\n      summary: v2-fee\n  /api/profile:\n    get:\n      summary: v1\n",
    )?;

    let root_str = root.to_string_lossy().into_owned();
    let start = Instant::now();
    let (code, stdout) = run_cli(&["impact", "--base", &base_sha, "--root", &root_str, "--json"])?;
    let elapsed = start.elapsed();

    assert_eq!(code, 0, "impact stdout={stdout}");
    assert!(
        elapsed.as_millis() < 100,
        "assay impact exceeded 100ms budget: {elapsed:?}"
    );

    let json: serde_json::Value = serde_json::from_str(stdout.trim())?;
    let routes = json["data"]["impacted_routes"]
        .as_array()
        .ok_or("missing impacted_routes")?;
    let controls = json["data"]["impacted_controls"]
        .as_array()
        .ok_or("missing impacted_controls")?;
    let apis = json["data"]["changed_api_endpoints"]
        .as_array()
        .ok_or("missing changed_api_endpoints")?;
    let tests = json["data"]["impacted_tests"]
        .as_array()
        .ok_or("missing impacted_tests")?;

    assert!(routes.iter().any(|v| v == "/checkout"));
    assert!(!routes.iter().any(|v| v == "/profile"));
    assert!(controls.iter().any(|v| v == "pay-now"));
    assert!(controls.iter().any(|v| v == "promo-code"));
    assert!(apis.iter().any(|v| v == "/api/checkout"));
    assert!(tests.iter().any(|v| v == "tests/regression/checkout.spec.ts"));
    assert!(!tests.iter().any(|v| v == "tests/regression/profile.spec.ts"));
    Ok(())
}

#[test]
fn oracle_eval_isolates_malformed_tier2_predicate_without_aborting_tier1()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let mut digest = BTreeMap::new();
    digest.insert("order_status".to_owned(), "pending".to_owned());
    let post_state = normalize_and_hash_state(
        "/checkout",
        None,
        &[RawAffordance {
            role: "button".to_owned(),
            label: "Pay".to_owned(),
            enabled: true,
            selected_or_checked: None,
            expanded: None,
        }],
        &digest,
    );
    let capture = StepCapture {
        step: TransitionStep {
            step_index: 0,
            action: StepAction::Open {
                url: "/checkout".to_owned(),
            },
            expected_route: Some("/checkout".to_owned()),
        },
        post_state,
        telemetry: NetworkConsoleSummary {
            http_statuses: vec![500],
            unexpected_4xx_count: 0,
            uncaught_js_errors: Vec::new(),
            console_errors: Vec::new(),
            dom_changed: true,
            network_changed: true,
            digest_changed: false,
            spinner_elapsed_ms: 10,
        },
        facets: BTreeMap::new(),
    };

    let capture_path = dir.path().join("capture.json");
    write_file(&capture_path, &serde_json::to_string(&capture)?)?;

    let predicates_path = dir.path().join("predicates.yaml");
    write_file(
        &predicates_path,
        "\
- kind: unknown_broken_kind
  oracle_id: tier2.bad_rule
- kind: digest_equals
  oracle_id: tier2.must_be_paid
  key: order_status
  expected: paid
- kind: route_prefix
  oracle_id: tier2.route_ok
  prefix: /checkout
",
    )?;

    let (code, stdout) = run_cli(&[
        "oracle",
        "eval",
        "--capture",
        &capture_path.to_string_lossy(),
        "--predicates",
        &predicates_path.to_string_lossy(),
        "--json",
    ])?;
    assert_eq!(code, 3, "expected blocking exit code 3: {stdout}");

    let json: serde_json::Value = serde_json::from_str(stdout.trim())?;
    assert_eq!(json["data"]["fault_count"], 1);
    assert_eq!(json["data"]["tier1_count"], 1);
    assert_eq!(json["data"]["tier2_count"], 1);
    assert_eq!(json["data"]["blocking"], true);
    let finding_ids = json["data"]["finding_ids"]
        .as_array()
        .ok_or("missing finding_ids")?;
    assert!(finding_ids.iter().any(|v| v == "tier1.http_5xx"));
    assert!(finding_ids.iter().any(|v| v == "tier2.must_be_paid"));
    Ok(())
}

#[test]
fn validate_fails_nonzero_on_skip_and_assertion_deletion_in_regression()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    init_fixture_repo(root)?;
    let root_str = root.to_string_lossy().into_owned();

    let (clean_code, clean_out) = run_cli(&["validate", "--root", &root_str, "--json"])?;
    assert_eq!(clean_code, 0, "clean validate failed: {clean_out}");
    let clean_json: serde_json::Value = serde_json::from_str(clean_out.trim())?;
    assert_eq!(clean_json["data"]["anti_masking_passed"], true);

    write_file(
        &root.join("tests/regression/checkout.spec.ts"),
        "test.skip('checkout', async () => {});\n",
    )?;
    let (bad_code, bad_out) = run_cli(&["validate", "--root", &root_str, "--json"])?;
    assert_ne!(bad_code, 0, "expected non-zero exit code on masked test: {bad_out}");

    let bad_json: serde_json::Value = serde_json::from_str(bad_out.trim())?;
    assert_eq!(bad_json["data"]["anti_masking_passed"], false);
    let count = bad_json["data"]["anti_masking_violations"]
        .as_u64()
        .ok_or("missing anti_masking_violations")?;
    assert!(count >= 2, "expected skip + assertion deletion violations: {bad_out}");
    Ok(())
}

#[test]
fn charter_and_regress_skills_valid_across_claude_codex_opencode()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let root_str = root.to_string_lossy().into_owned();

    let (init_code, init_out) = run_cli(&[
        "init",
        "--scope",
        "project",
        "--tools",
        "claude,codex,opencode",
        "--root",
        &root_str,
        "--json",
    ])?;
    assert_eq!(init_code, 0, "init={init_out}");

    for skill in ["assay-charter", "assay-regress"] {
        let canonical = root.join(format!(".agents/skills/{skill}/SKILL.md"));
        assert!(canonical.exists());
        let text = fs::read_to_string(&canonical)?;
        assert!(text.starts_with("---\n"));
        assert!(text.contains("assay impact --base <sha> --json"));

        #[cfg(unix)]
        {
            assert!(fs::symlink_metadata(root.join(format!(".claude/skills/{skill}")))?
                .file_type()
                .is_symlink());
            assert!(fs::symlink_metadata(root.join(format!(".opencode/skills/{skill}")))?
                .file_type()
                .is_symlink());
        }
    }

    let (dry_code, dry_out) =
        run_cli(&["update", "--dry-run", "--root", &root_str, "--json"])?;
    assert_eq!(dry_code, 0, "dry={dry_out}");
    let (status_code, status_out) =
        run_cli(&["status", "--workflow", "qa-pr-regression", "--json"])?;
    assert_eq!(status_code, 0, "status={status_out}");
    for artifact in ["charter", "regress"] {
        let (guide_code, guide_out) = run_cli(&[
            "instructions",
            artifact,
            "--workflow",
            "qa-pr-regression",
            "--json",
        ])?;
        assert_eq!(guide_code, 0, "instructions={guide_out}");
    }
    Ok(())
}
