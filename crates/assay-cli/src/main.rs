//! Entry point and explicit composition root for the `assay` binary.

mod handlers;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use assay_cli::browser::daemon::{
    DaemonOptions, IpcActionPayload, IpcRequest, IpcResponse, detect_user_syslibs_dir,
    discover_browser_binary, run_daemon, send_or_spawn_daemon, session_socket_path,
};
use assay_cli::cli::{
    BrowserAction, Cli, Commands, OracleAction, SandboxAction, SetupAction, StgAction,
};
use assay_cli::impact::analyze_repository_impact;
use assay_cli::impact::ts_ast::{TreeSitterTsAnalyzer, detect_ts_ast_skip_markers};
use assay_cli::ledger::store::{LedgerStore, write_json_atomic};
use assay_cli::output::{BoundedJsonEnvelope, serialize_bounded_json};
use assay_cli::sandbox::runner::{SandboxConfig, run_sandbox_reset};
use assay_cli::skills::installer::{
    BUILTIN_SKILLS, TargetTool, default_linker, init_workspace, update_workspace,
};
use assay_core::dag::{builtin_schema, resolve_ready_artifacts};
use assay_core::model::{OracleTier, RunIdentity, StepAction, StepCapture, TransitionStep};
use assay_core::oracle::{evaluate_tier1, evaluate_with_isolation};
use assay_core::stg::StgGraph;
use assay_core::verify::{check_regression_diff_anti_masking, check_regression_source_markers};
use clap::Parser;
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
struct VersionData {
    version: &'static str,
    transport: &'static str,
    mcp_enabled: bool,
    install_source: &'static str,
}

#[derive(Serialize)]
struct InstructionData {
    workflow: String,
    artifact: String,
    description: String,
    requires: Vec<String>,
}

#[derive(Serialize)]
struct ValidateData {
    config_present: bool,
    canonical_skills_present: usize,
    canonical_skills_expected: usize,
    dag_valid: bool,
    anti_masking_passed: bool,
    anti_masking_violations: usize,
    first_violation: Option<String>,
}

#[derive(Serialize)]
struct OracleEvalSummary {
    tier1_count: usize,
    tier2_count: usize,
    tier3_count: usize,
    fault_count: usize,
    blocking: bool,
    finding_ids: Vec<String>,
    fault_ids: Vec<String>,
}

#[derive(Serialize)]
struct SetupBrowserData {
    found: bool,
    path: Option<String>,
    user_syslibs: Option<String>,
}

#[derive(Serialize)]
struct BrowserSummaryData {
    state_id: String,
    route: String,
    snapshot_path: String,
    ref_count: usize,
    blocked_egress_count: u32,
    spinner_elapsed_ms: u64,
    socket_path: Option<String>,
}

#[derive(Serialize)]
struct SmokeWalkSummary {
    routes_walked: usize,
    states_discovered: usize,
    tier1_fault_count: usize,
    fault_oracles: Vec<String>,
    blocked_egress_count: u32,
    ledger_entries: usize,
    ledger_valid: bool,
    elapsed_ms: u64,
}

#[derive(Deserialize)]
struct ConfigFile {
    sandbox: SandboxConfig,
}

#[tokio::main]
async fn main() -> ExitCode {
    let parsed = Cli::parse();
    match dispatch(parsed.command).await {
        Ok((line, exit_code)) => {
            if !line.is_empty() {
                println!("{line}");
            }
            exit_code
        }
        Err(err) => {
            eprintln!("assay error: {err}");
            ExitCode::from(1)
        }
    }
}

async fn dispatch(command: Commands) -> Result<(String, ExitCode), Box<dyn std::error::Error>> {
    match command {
        Commands::Init { .. }
        | Commands::Update { .. }
        | Commands::Status { .. }
        | Commands::Instructions { .. }
        | Commands::Version { .. }
        | Commands::Validate { .. } => dispatch_sync(command),
        Commands::Setup { action } => match action {
            SetupAction::Browsers { .. } => handle_setup_browsers(),
        },
        Commands::Sandbox { action } => match action {
            SandboxAction::Reset { root, .. } => {
                let cfg = load_sandbox_config(&root)?;
                let report = run_sandbox_reset(&cfg).await?;
                emit("sandbox.reset", "ok", report, ExitCode::SUCCESS)
            }
        },
        Commands::Stg { action } => handle_stg(action).await,
        Commands::Browser { action } => run_browser_action(action).await,
        Commands::InternalDaemon {
            session,
            run_dir,
            idle_timeout_secs,
            block_urls,
        } => {
            run_daemon(DaemonOptions {
                session,
                run_dir,
                idle_timeout: Duration::from_secs(idle_timeout_secs),
                block_urls,
            })
            .await?;
            Ok((String::new(), ExitCode::SUCCESS))
        }
        Commands::Impact { base, root, .. } => handle_impact(&root, &base),
        Commands::Oracle { action } => match action {
            OracleAction::Eval {
                capture,
                predicates,
                advisories,
                ..
            } => handle_oracle_eval(&capture, predicates.as_deref(), &advisories),
        },
        Commands::Lead { action } => handlers::handle_lead(action),
        Commands::Drone { action } => handlers::handle_drone(action),
        Commands::InternalDroneWorker {
            lead_path,
            run_dir,
            root,
            predicates,
            base_url,
            base_counterfactual_url,
            run_id,
            base_sha,
            pr_sha,
        } => {
            handlers::handle_internal_drone_worker(
                &lead_path,
                run_dir,
                root,
                predicates,
                base_url,
                base_counterfactual_url,
                run_id,
                base_sha,
                pr_sha,
            )
            .await
        }
        Commands::Graduate {
            verdict_path,
            format,
            output_dir,
            root,
            run_dir,
            ..
        } => handlers::handle_graduate(&verdict_path, format, &output_dir, &root, run_dir.as_deref()),
        Commands::Archive { run_dir, root, .. } => handlers::handle_archive(&run_dir, &root),
    }
}

fn dispatch_sync(command: Commands) -> Result<(String, ExitCode), Box<dyn std::error::Error>> {
    match command {
        Commands::Init {
            scope,
            tools,
            root,
            json: _,
        } => {
            let parsed_tools = TargetTool::parse_list(&tools)?;
            let report = init_workspace(&root, scope.into(), &parsed_tools, &default_linker())?;
            emit("init", "ok", report, ExitCode::SUCCESS)
        }
        Commands::Update {
            root,
            dry_run,
            json: _,
        } => {
            let report = update_workspace(&root, dry_run)?;
            emit("update", "ok", report, ExitCode::SUCCESS)
        }
        Commands::Status { workflow, json: _ } => {
            let schema = builtin_schema(workflow.into());
            let status = resolve_ready_artifacts(&schema, &BTreeSet::new())?;
            emit("status", "ok", status, ExitCode::SUCCESS)
        }
        Commands::Instructions {
            artifact,
            workflow,
            json: _,
        } => handle_instructions(&artifact, workflow.into()),
        Commands::Version { check: _, json: _ } => emit(
            "version",
            "ok",
            VersionData {
                version: env!("CARGO_PKG_VERSION"),
                transport: "cli-disk-backed",
                mcp_enabled: false,
                install_source: "standalone",
            },
            ExitCode::SUCCESS,
        ),
        Commands::Validate { root, base, json: _ } => handle_validate(&root, base.as_deref()),
        _ => Err("internal dispatch error".into()),
    }
}

async fn handle_stg(action: StgAction) -> Result<(String, ExitCode), Box<dyn std::error::Error>> {
    match action {
        StgAction::Walk {
            base_url,
            routes,
            root,
            run_dir,
            session,
            block_urls,
            ..
        } => run_stg_walk(base_url, &routes, &root, run_dir, &session, &block_urls).await,
        StgAction::Snapshot {
            stg_path,
            run_dir,
            url,
            session,
            limit,
            impact_routes,
            ..
        } => {
            handlers::handle_stg_snapshot(stg_path, &run_dir, url, session, limit, &impact_routes)
                .await
        }
    }
}

fn handle_setup_browsers() -> Result<(String, ExitCode), Box<dyn std::error::Error>> {
    let bin = discover_browser_binary();
    let syslibs = detect_user_syslibs_dir().map(|p| p.to_string_lossy().into_owned());
    emit(
        "setup.browsers",
        "ok",
        SetupBrowserData {
            found: bin.is_some(),
            path: bin.map(|p| p.to_string_lossy().into_owned()),
            user_syslibs: syslibs,
        },
        ExitCode::SUCCESS,
    )
}

fn handle_instructions(
    artifact: &str,
    workflow: assay_core::dag::WorkflowName,
) -> Result<(String, ExitCode), Box<dyn std::error::Error>> {
    let schema = builtin_schema(workflow);
    let Some(node) = schema.artifacts.iter().find(|n| n.id == artifact) else {
        return Err(format!(
            "unknown artifact `{artifact}` in workflow `{}`",
            schema.name.as_str()
        )
        .into());
    };
    emit(
        "instructions",
        "ok",
        InstructionData {
            workflow: schema.name.as_str().to_owned(),
            artifact: node.id.clone(),
            description: node.description.clone(),
            requires: node.requires.clone(),
        },
        ExitCode::SUCCESS,
    )
}

async fn run_browser_action(
    action: BrowserAction,
) -> Result<(String, ExitCode), Box<dyn std::error::Error>> {
    if let BrowserAction::Close { session, .. } = action {
        let _ = send_or_spawn_daemon(
            &session,
            Path::new(".assay-run"),
            &IpcRequest::Close { auth_token: None },
            &[],
        )
        .await?;
        return emit(
            "browser.close",
            "ok",
            serde_json::json!({ "closed": true }),
            ExitCode::SUCCESS,
        );
    }

    let (cmd_name, session, run_dir, req) = browser_action_to_ipc(action);
    let resp = send_or_spawn_daemon(&session, &run_dir, &req, &[]).await?;
    let payload = unwrap_ipc_payload(resp)?;
    let sock = session_socket_path(&session)
        .ok()
        .map(|p| p.to_string_lossy().into_owned());
    emit(
        cmd_name,
        "ok",
        BrowserSummaryData {
            state_id: payload.state_id,
            route: payload.route,
            snapshot_path: payload.snapshot_path,
            ref_count: payload.ref_count,
            blocked_egress_count: payload.blocked_egress_count,
            spinner_elapsed_ms: payload.telemetry.spinner_elapsed_ms,
            socket_path: sock,
        },
        ExitCode::SUCCESS,
    )
}

fn browser_action_to_ipc(action: BrowserAction) -> (&'static str, String, PathBuf, IpcRequest) {
    match action {
        BrowserAction::Open {
            url,
            session,
            run_dir,
            ..
        } => (
            "browser.open",
            session,
            run_dir,
            IpcRequest::Open {
                url,
                auth_token: None,
            },
        ),
        BrowserAction::Snapshot {
            session, run_dir, ..
        } => (
            "browser.snapshot",
            session,
            run_dir,
            IpcRequest::Snapshot { auth_token: None },
        ),
        BrowserAction::Click {
            target,
            session,
            run_dir,
            ..
        } => (
            "browser.click",
            session,
            run_dir,
            IpcRequest::Click {
                target,
                auth_token: None,
            },
        ),
        BrowserAction::Fill {
            target,
            value,
            session,
            run_dir,
            ..
        } => (
            "browser.fill",
            session,
            run_dir,
            IpcRequest::Fill {
                target,
                value,
                auth_token: None,
            },
        ),
        BrowserAction::Press {
            target,
            key,
            session,
            run_dir,
            ..
        } => (
            "browser.press",
            session,
            run_dir,
            IpcRequest::Press {
                target,
                key,
                auth_token: None,
            },
        ),
        BrowserAction::Close { session, .. } => (
            "browser.close",
            session,
            PathBuf::from(".assay-run"),
            IpcRequest::Close { auth_token: None },
        ),
    }
}

async fn run_stg_walk(
    base_url_override: Option<String>,
    routes_csv: &str,
    root: &Path,
    run_dir_override: Option<PathBuf>,
    session: &str,
    block_urls: &[String],
) -> Result<(String, ExitCode), Box<dyn std::error::Error>> {
    let start = Instant::now();
    let base_url = match base_url_override {
        Some(url) => url,
        None => load_sandbox_config(root)?.base_url,
    };
    let clean_base = base_url.trim_end_matches('/');
    let routes: Vec<&str> = routes_csv
        .split(',')
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .collect();
    let run_dir = run_dir_override.unwrap_or_else(|| root.join("assay/runs/smoke-latest"));
    fs::create_dir_all(&run_dir)?;

    let ledger = LedgerStore::new(run_dir.join("ledger.jsonl"));
    ledger.append_event("walk_start", None, None, format!("base={clean_base}"))?;

    let mut graph = StgGraph::default();
    let mut fault_oracles: BTreeSet<String> = BTreeSet::new();
    let mut total_blocked_egress: u32 = 0;

    for (idx, route) in routes.iter().enumerate() {
        let full_url = format!("{clean_base}{route}");
        let req = IpcRequest::Open {
            url: full_url.clone(),
            auth_token: None,
        };
        let resp = send_or_spawn_daemon(session, &run_dir, &req, block_urls).await?;
        let payload = unwrap_ipc_payload(resp)?;
        total_blocked_egress += payload.blocked_egress_count;

        graph.insert_state(payload.state_node.clone());
        ledger.append_event(
            "transition",
            Some(payload.state_id.clone()),
            Some(payload.snapshot_path.clone()),
            format!("open {route}"),
        )?;

        let capture = StepCapture {
            step: TransitionStep {
                step_index: u32::try_from(idx).unwrap_or(u32::MAX),
                action: StepAction::Open { url: full_url },
                expected_route: Some((*route).to_owned()),
            },
            post_state: payload.state_node,
            telemetry: payload.telemetry,
            facets: std::collections::BTreeMap::new(),
        };
        for finding in evaluate_tier1(&capture) {
            fault_oracles.insert(finding.oracle_id.clone());
            ledger.append_event(
                "tier1_fault",
                Some(payload.state_id.clone()),
                Some(payload.snapshot_path.clone()),
                finding.oracle_id,
            )?;
        }
    }

    let _ = send_or_spawn_daemon(
        session,
        &run_dir,
        &IpcRequest::Close { auth_token: None },
        block_urls,
    )
    .await;

    write_json_atomic(&run_dir.join("stg.json"), &graph)?;
    ledger.append_event(
        "walk_end",
        None,
        Some("stg.json".to_owned()),
        format!("routes={}", routes.len()),
    )?;

    let verified = ledger.read_and_verify()?;
    let fault_list: Vec<String> = fault_oracles.into_iter().collect();
    let tier1_fault_count = fault_list.len();
    let elapsed_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    let code = if tier1_fault_count == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(3)
    };

    emit(
        "stg.walk",
        if tier1_fault_count == 0 {
            "ok"
        } else {
            "faults_detected"
        },
        SmokeWalkSummary {
            routes_walked: routes.len(),
            states_discovered: graph.states.len(),
            tier1_fault_count,
            fault_oracles: fault_list,
            blocked_egress_count: total_blocked_egress,
            ledger_entries: verified.len(),
            ledger_valid: true,
            elapsed_ms,
        },
        code,
    )
}

fn unwrap_ipc_payload(resp: IpcResponse) -> Result<IpcActionPayload, Box<dyn std::error::Error>> {
    match resp {
        IpcResponse::Ok {
            payload: Some(data),
        } => Ok(*data),
        IpcResponse::Ok { payload: None } => Err("daemon returned empty payload".into()),
        IpcResponse::Error { message } => Err(message.into()),
    }
}

fn load_sandbox_config(root: &Path) -> Result<SandboxConfig, Box<dyn std::error::Error>> {
    let raw = fs::read_to_string(root.join("assay/config.yaml"))?;
    let parsed: ConfigFile = serde_yaml::from_str(&raw)?;
    Ok(parsed.sandbox)
}

fn handle_impact(
    root: &Path,
    base_ref: &str,
) -> Result<(String, ExitCode), Box<dyn std::error::Error>> {
    let report = analyze_repository_impact(root, base_ref, &TreeSitterTsAnalyzer)?;
    emit("impact", "ok", report, ExitCode::SUCCESS)
}

fn handle_oracle_eval(
    capture_path: &Path,
    predicates_path: Option<&Path>,
    advisories: &[String],
) -> Result<(String, ExitCode), Box<dyn std::error::Error>> {
    let raw_capture = fs::read_to_string(capture_path)?;
    let capture: StepCapture = serde_json::from_str(&raw_capture)?;
    let raw_rules = load_raw_predicates(predicates_path)?;
    let identity = RunIdentity {
        run_id: "oracle-eval".to_owned(),
        base_sha: "base".to_owned(),
        pr_sha: "pr".to_owned(),
    };
    let ctx = assay_core::model::OracleCtx::new(&identity);
    let report = evaluate_with_isolation(&ctx, &capture, &raw_rules, advisories);

    let tier1_count = report
        .findings
        .iter()
        .filter(|f| f.tier == OracleTier::Tier1HardFault)
        .count();
    let tier2_count = report
        .findings
        .iter()
        .filter(|f| f.tier == OracleTier::Tier2Contract)
        .count();
    let tier3_count = report
        .findings
        .iter()
        .filter(|f| f.tier == OracleTier::Tier3Advisory)
        .count();
    let blocking = report.findings.iter().any(|f| f.blocking);
    let fault_count = report.faults.len();
    let finding_ids: Vec<String> = report
        .findings
        .iter()
        .take(8)
        .map(|f| f.oracle_id.clone())
        .collect();
    let fault_ids: Vec<String> = report
        .faults
        .iter()
        .take(8)
        .map(|f| f.oracle_id.clone())
        .collect();

    let (status, code) = if blocking {
        ("blocking_findings", ExitCode::from(3))
    } else if fault_count > 0 {
        ("oracle_faults", ExitCode::from(4))
    } else {
        ("ok", ExitCode::SUCCESS)
    };

    emit(
        "oracle.eval",
        status,
        OracleEvalSummary {
            tier1_count,
            tier2_count,
            tier3_count,
            fault_count,
            blocking,
            finding_ids,
            fault_ids,
        },
        code,
    )
}

fn load_raw_predicates(
    path: Option<&Path>,
) -> Result<Vec<serde_json::Value>, Box<dyn std::error::Error>> {
    let Some(pred_path) = path else {
        return Ok(Vec::new());
    };
    let raw = fs::read_to_string(pred_path)?;
    let is_yaml = pred_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("yaml") || e.eq_ignore_ascii_case("yml"));
    if is_yaml {
        let yaml_val: serde_yaml::Value = serde_yaml::from_str(&raw)?;
        let json_val = serde_json::to_value(yaml_val)?;
        return Ok(json_val.as_array().cloned().unwrap_or_default());
    }
    let json_val: serde_json::Value = serde_json::from_str(&raw)?;
    Ok(json_val.as_array().cloned().unwrap_or_default())
}

fn handle_validate(
    root: &Path,
    base_ref: Option<&str>,
) -> Result<(String, ExitCode), Box<dyn std::error::Error>> {
    let data = validate_workspace(root, base_ref)?;
    let ok = data.dag_valid && data.anti_masking_passed;
    let code = if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    };
    let status = if ok { "ok" } else { "validation_failed" };
    emit("validate", status, data, code)
}

fn validate_workspace(
    root: &Path,
    base_ref: Option<&str>,
) -> Result<ValidateData, Box<dyn std::error::Error>> {
    let config_path = root.join("assay").join("config.yaml");
    let config_present = config_path.exists();
    if config_present {
        let raw = fs::read_to_string(&config_path)?;
        let _: serde_yaml::Value = serde_yaml::from_str(&raw)?;
    }

    let skills_root = root.join(".agents").join("skills");
    let mut present = 0usize;
    for skill in BUILTIN_SKILLS {
        if skills_root.join(skill.name).join("SKILL.md").exists() {
            present += 1;
        }
    }

    let dag_valid = resolve_ready_artifacts(
        &builtin_schema(assay_core::dag::WorkflowName::QaPrRegression),
        &BTreeSet::new(),
    )
    .is_ok();

    let violations = collect_anti_masking_violations(root, base_ref);
    let first_violation = violations.first().map(|v| {
        let msg = format!("{}: {}", v.file_path, v.reason);
        msg.chars().take(120).collect()
    });

    Ok(ValidateData {
        config_present,
        canonical_skills_present: present,
        canonical_skills_expected: BUILTIN_SKILLS.len(),
        dag_valid,
        anti_masking_passed: violations.is_empty(),
        anti_masking_violations: violations.len(),
        first_violation,
    })
}

fn collect_anti_masking_violations(
    root: &Path,
    base_ref: Option<&str>,
) -> Vec<assay_core::verify::AntiMaskingViolation> {
    let mut all = Vec::new();
    if root.join(".git").exists() {
        let rev = base_ref.unwrap_or("HEAD");
        if let Ok(output) = std::process::Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["diff", rev, "--", "tests/regression"])
            .output()
            && output.status.success()
        {
            let diff = String::from_utf8_lossy(&output.stdout);
            if let Err(mut diff_violations) = check_regression_diff_anti_masking(&diff) {
                all.append(&mut diff_violations);
            }
        }
    }

    let reg_dir = root.join("tests/regression");
    if reg_dir.is_dir() {
        scan_regression_dir(root, &reg_dir, &mut all);
    }
    all
}

fn scan_regression_dir(
    root: &Path,
    dir: &Path,
    out: &mut Vec<assay_core::verify::AntiMaskingViolation>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            scan_regression_dir(root, &path, out);
            continue;
        }
        if !path.is_file() {
            continue;
        }
        let Ok(src) = fs::read_to_string(&path) else {
            continue;
        };
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let source_hits = check_regression_source_markers(&rel, &src);
        let ast_hits = if is_ts_or_js_path(&rel) {
            detect_ts_ast_skip_markers(&rel, &src)
        } else {
            Vec::new()
        };
        if source_hits.is_empty() {
            out.extend(ast_hits);
        } else {
            out.extend(source_hits);
        }
    }
}

fn is_ts_or_js_path(rel: &str) -> bool {
    Path::new(rel).extension().is_some_and(|ext| {
        ext.eq_ignore_ascii_case("ts")
            || ext.eq_ignore_ascii_case("tsx")
            || ext.eq_ignore_ascii_case("js")
            || ext.eq_ignore_ascii_case("jsx")
    })
}

fn emit<T: Serialize>(
    command: &str,
    status: &str,
    data: T,
    exit_code: ExitCode,
) -> Result<(String, ExitCode), Box<dyn std::error::Error>> {
    let envelope = BoundedJsonEnvelope {
        command: command.to_owned(),
        status: status.to_owned(),
        data,
    };
    let line = serialize_bounded_json(&envelope)?;
    Ok((line, exit_code))
}

#[cfg(test)]
mod tests {
    use super::*;
    use assay_cli::output::{MAX_STDOUT_TOKENS, estimate_tokens};

    #[tokio::test]
    async fn phase_1a_commands_emit_bounded_valid_json() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().to_path_buf();

        let cmds = vec![
            Commands::Version {
                check: true,
                json: true,
            },
            Commands::Status {
                workflow: assay_cli::cli::WorkflowArg::PrRegression,
                json: true,
            },
            Commands::Instructions {
                artifact: "charter".to_owned(),
                workflow: assay_cli::cli::WorkflowArg::PrRegression,
                json: true,
            },
            Commands::Init {
                scope: assay_cli::cli::ScopeArg::Project,
                tools: "claude,codex,opencode".to_owned(),
                root: root.clone(),
                json: true,
            },
            Commands::Update {
                root: root.clone(),
                dry_run: true,
                json: true,
            },
            Commands::Validate {
                root,
                base: None,
                json: true,
            },
            Commands::Setup {
                action: SetupAction::Browsers { json: true },
            },
        ];

        for cmd in cmds {
            let (line, code) = dispatch(cmd).await?;
            assert_eq!(code, ExitCode::SUCCESS);
            assert!(estimate_tokens(&line) <= MAX_STDOUT_TOKENS);
            let _: serde_json::Value = serde_json::from_str(&line)?;
        }
        Ok(())
    }
}
