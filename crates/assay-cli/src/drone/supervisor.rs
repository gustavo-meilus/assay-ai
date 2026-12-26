//! Clean-room `3/3` Drone supervisor and isolated zero-LLM worker.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use assay_core::model::{
    DroneCtx, OracleCtx, RunIdentity, StepAction, StepCapture, TransitionStep, UnverifiedLead,
};
use assay_core::oracle::evaluate_with_isolation;
use assay_core::verify::{DroneDisposition, PathShrinker, ReplayOutcome, evaluate_drone_replays};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::browser::daemon::{IpcActionPayload, IpcRequest, IpcResponse, send_or_spawn_daemon};
use crate::ledger::store::{LedgerStore, write_json_atomic};
use crate::sandbox::runner::{SandboxConfig, run_sandbox_reset};

const STRIPPED_LLM_ENV_VARS: &[&str] = &[
    "OPENAI_API_KEY",
    "ANTHROPIC_API_KEY",
    "GEMINI_API_KEY",
    "GOOGLE_API_KEY",
    "OPENROUTER_API_KEY",
];

/// Full persisted verdict written atomically to `<run_dir>/verdicts/<lead_id>.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerdictRecord {
    pub lead_id: String,
    pub run_id: String,
    pub base_sha: String,
    pub pr_sha: String,
    pub original_steps: usize,
    pub shrunk_steps_count: usize,
    pub probes_used: usize,
    #[serde(default)]
    pub spinner_elapsed_ms: u64,
    pub counterfactual_regressed_on_pr: Option<bool>,
    pub disposition: DroneDisposition,
}

/// Compact stdout summary returned by `assay drone verify --json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DroneVerifySummary {
    pub lead_id: String,
    pub disposition: String,
    pub replays_failed: u8,
    pub replays_total: u8,
    pub original_steps: usize,
    pub shrunk_steps: usize,
    pub probes_used: usize,
    pub spinner_elapsed_ms: u64,
    pub verdict_path: String,
    pub ledger_valid: bool,
    pub counterfactual_regressed_on_pr: Option<bool>,
}

/// Inputs passed to the isolated Drone subprocess.
#[derive(Debug, Clone)]
pub struct DroneVerifyArgs {
    pub lead_id: String,
    pub run_dir: PathBuf,
    pub root: PathBuf,
    pub predicates_path: Option<PathBuf>,
    pub base_url: Option<String>,
    pub base_counterfactual_url: Option<String>,
    pub run_id: String,
    pub base_sha: String,
    pub pr_sha: String,
}

/// Errors produced by Drone orchestration, replay, or verdict persistence.
#[derive(Debug, Error)]
pub enum DroneError {
    #[error("filesystem or process I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("YAML error: {0}")]
    Yaml(#[from] serde_yaml::Error),
    #[error("sandbox error: {0}")]
    Sandbox(#[from] crate::sandbox::runner::SandboxError),
    #[error("browser error: {0}")]
    Browser(#[from] crate::browser::daemon::BrowserError),
    #[error("ledger store error: {0}")]
    Store(#[from] crate::ledger::store::StoreError),
    #[error("isolated drone worker failed (code {code:?}): {stderr}")]
    WorkerFailed { code: Option<i32>, stderr: String },
}

#[derive(Deserialize)]
struct ConfigFile {
    sandbox: SandboxConfig,
}

/// Builds the command-line arguments passed to `assay internal-drone-worker`.
#[must_use]
pub fn build_worker_args(args: &DroneVerifyArgs) -> Vec<String> {
    let lead_path = args
        .run_dir
        .join("leads")
        .join(format!("{}.json", args.lead_id));
    let mut cmd_args = vec![
        "internal-drone-worker".to_owned(),
        "--lead-path".to_owned(),
        lead_path.to_string_lossy().into_owned(),
        "--run-dir".to_owned(),
        args.run_dir.to_string_lossy().into_owned(),
        "--root".to_owned(),
        args.root.to_string_lossy().into_owned(),
        "--run-id".to_owned(),
        args.run_id.clone(),
        "--base-sha".to_owned(),
        args.base_sha.clone(),
        "--pr-sha".to_owned(),
        args.pr_sha.clone(),
    ];
    if let Some(pred) = &args.predicates_path {
        cmd_args.push("--predicates".to_owned());
        cmd_args.push(pred.to_string_lossy().into_owned());
    }
    if let Some(url) = &args.base_url {
        cmd_args.push("--base-url".to_owned());
        cmd_args.push(url.clone());
    }
    if let Some(cf_url) = &args.base_counterfactual_url {
        cmd_args.push("--base-counterfactual-url".to_owned());
        cmd_args.push(cf_url.clone());
    }
    cmd_args
}

/// Spawns a zero-LLM isolated OS subprocess to verify `args.lead_id`.
///
/// Strips common LLM API key environment variables before executing the worker.
///
/// # Errors
///
/// Returns `DroneError` if spawning the subprocess or reading its JSON output fails.
pub fn spawn_isolated_drone_worker(args: &DroneVerifyArgs) -> Result<String, DroneError> {
    let exe = env::current_exe()?;
    let mut cmd = Command::new(exe);
    cmd.args(build_worker_args(args));
    for var in STRIPPED_LLM_ENV_VARS {
        cmd.env_remove(var);
    }
    let output = cmd.output()?;
    if !output.status.success() {
        return Err(DroneError::WorkerFailed {
            code: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// Executes the `3/3` clean-room replay loop, bounded shrinking, and verdict persistence.
///
/// # Errors
///
/// Returns `DroneError` on invalid input files, sandbox reset failures, browser errors,
/// or ledger persistence/verification failures.
pub async fn run_drone_worker(args: &DroneVerifyArgs) -> Result<DroneVerifySummary, DroneError> {
    let lead_path = args
        .run_dir
        .join("leads")
        .join(format!("{}.json", args.lead_id));
    let lead: UnverifiedLead = serde_json::from_str(&fs::read_to_string(&lead_path)?)?;
    let mut sandbox = load_sandbox_config(&args.root)?;
    if let Some(url) = &args.base_url {
        sandbox.base_url.clone_from(url);
    }
    let raw_rules = load_raw_predicates(args.predicates_path.as_deref())?;
    let identity = RunIdentity {
        run_id: args.run_id.clone(),
        base_sha: args.base_sha.clone(),
        pr_sha: args.pr_sha.clone(),
    };
    let ledger = LedgerStore::new(args.run_dir.join("ledger.jsonl"));
    let pid = std::process::id();
    let slug = sanitize_session_slug(&lead.lead_id);

    let (outcomes, max_spinner_ms) = run_three_replays(
        &slug,
        pid,
        &args.run_dir,
        &sandbox,
        &lead,
        &identity,
        &raw_rules,
        &ledger,
    )
    .await?;

    let all_matched = outcomes.iter().all(|o| {
        matches!(o, ReplayOutcome::Failed { oracle_id } if oracle_id == &lead.oracle_id)
    });

    let (shrunk_steps, probes_used, counterfactual) = if all_matched {
        let shrink_session = format!("drone-{slug}-shrink-{pid}");
        let (best, probes) = shrink_confirmed_path(
            &shrink_session,
            &args.run_dir,
            &sandbox,
            &lead,
            &identity,
            &raw_rules,
        )
        .await?;
        let cf = run_counterfactual_if_requested(
            args.base_counterfactual_url.as_deref(),
            &format!("drone-{slug}-cf-{pid}"),
            &args.run_dir,
            &sandbox,
            &best,
            &lead.oracle_id,
            &identity,
            &raw_rules,
        )
        .await;
        (best, probes, cf)
    } else {
        (lead.steps.clone(), 0, None)
    };

    let disposition =
        evaluate_drone_replays(&DroneCtx::new(&identity), &lead, &outcomes, shrunk_steps);
    let (disp_label, replays_failed, shrunk_len) = summarize_disposition(&disposition, lead.steps.len());

    let verdict_record = VerdictRecord {
        lead_id: lead.lead_id.clone(),
        run_id: args.run_id.clone(),
        base_sha: args.base_sha.clone(),
        pr_sha: args.pr_sha.clone(),
        original_steps: lead.steps.len(),
        shrunk_steps_count: shrunk_len,
        probes_used,
        spinner_elapsed_ms: max_spinner_ms,
        counterfactual_regressed_on_pr: counterfactual,
        disposition,
    };

    let rel_verdict_path = format!("verdicts/{}.json", lead.lead_id);
    write_json_atomic(&args.run_dir.join(&rel_verdict_path), &verdict_record)?;
    ledger.append_event(
        "drone_verdict",
        None,
        Some(rel_verdict_path.clone()),
        format!("disposition={disp_label} failed={replays_failed}/3 shrunk={shrunk_len}"),
    )?;
    ledger.read_and_verify()?;

    Ok(DroneVerifySummary {
        lead_id: lead.lead_id,
        disposition: disp_label.to_owned(),
        replays_failed,
        replays_total: 3,
        original_steps: verdict_record.original_steps,
        shrunk_steps: shrunk_len,
        probes_used,
        spinner_elapsed_ms: max_spinner_ms,
        verdict_path: rel_verdict_path,
        ledger_valid: true,
        counterfactual_regressed_on_pr: counterfactual,
    })
}

#[allow(clippy::too_many_arguments)]
async fn run_three_replays(
    slug: &str,
    pid: u32,
    run_dir: &Path,
    sandbox: &SandboxConfig,
    lead: &UnverifiedLead,
    identity: &RunIdentity,
    raw_rules: &[serde_json::Value],
    ledger: &LedgerStore,
) -> Result<([ReplayOutcome; 3], u64), DroneError> {
    let mut outcomes = [
        ReplayOutcome::Passed,
        ReplayOutcome::Passed,
        ReplayOutcome::Passed,
    ];
    let mut max_spinner_ms = 0u64;
    for (idx, slot) in outcomes.iter_mut().enumerate() {
        run_sandbox_reset(sandbox).await?;
        let session = format!("drone-{slug}-r{idx}-{pid}");
        let (outcome, attempt_spinner_ms) = replay_in_fresh_session(
            &session,
            run_dir,
            sandbox,
            &lead.steps,
            &lead.oracle_id,
            identity,
            raw_rules,
        )
        .await;
        max_spinner_ms = max_spinner_ms.max(attempt_spinner_ms);
        let detail = if attempt_spinner_ms > 0 {
            format!("attempt={} outcome={outcome:?} spinner_elapsed_ms={attempt_spinner_ms}", idx + 1)
        } else {
            format!("attempt={} outcome={outcome:?}", idx + 1)
        };
        ledger.append_event(
            "drone_replay",
            None,
            Some(format!("leads/{}.json", lead.lead_id)),
            detail,
        )?;
        *slot = outcome;
    }
    Ok((outcomes, max_spinner_ms))
}

async fn shrink_confirmed_path(
    session: &str,
    run_dir: &Path,
    sandbox: &SandboxConfig,
    lead: &UnverifiedLead,
    identity: &RunIdentity,
    raw_rules: &[serde_json::Value],
) -> Result<(Vec<TransitionStep>, usize), DroneError> {
    let mut shrinker = PathShrinker::new(lead.steps.clone());
    while let Some(candidate) = shrinker.next_candidate() {
        run_sandbox_reset(sandbox).await?;
        let _ = send_or_spawn_daemon(
            session,
            run_dir,
            &IpcRequest::ResetPage { auth_token: None },
            &sandbox.egress_block_patterns,
        )
        .await;
        let (outcome, _) = replay_steps_on_session(
            session,
            run_dir,
            &sandbox.base_url,
            &sandbox.egress_block_patterns,
            &candidate,
            &lead.oracle_id,
            identity,
            raw_rules,
        )
        .await;
        let reproduced = matches!(
            outcome,
            ReplayOutcome::Failed { oracle_id } if oracle_id == lead.oracle_id
        );
        shrinker.record_result(reproduced);
    }

    let _ = send_or_spawn_daemon(
        session,
        run_dir,
        &IpcRequest::Close { auth_token: None },
        &sandbox.egress_block_patterns,
    )
    .await;

    Ok((shrinker.best_path().to_vec(), shrinker.probes_used()))
}

#[allow(clippy::too_many_arguments)]
async fn run_counterfactual_if_requested(
    base_cf_url: Option<&str>,
    session: &str,
    run_dir: &Path,
    sandbox: &SandboxConfig,
    best_steps: &[TransitionStep],
    target_oracle: &str,
    identity: &RunIdentity,
    raw_rules: &[serde_json::Value],
) -> Option<bool> {
    let cf_url = base_cf_url?;
    let _ = run_sandbox_reset(sandbox).await;
    let cf_steps = rewrite_open_url(best_steps, cf_url);
    let (outcome, _) = replay_in_fresh_session(
        session,
        run_dir,
        sandbox,
        &cf_steps,
        target_oracle,
        identity,
        raw_rules,
    )
    .await;
    Some(matches!(outcome, ReplayOutcome::Passed))
}

async fn replay_in_fresh_session(
    session: &str,
    run_dir: &Path,
    sandbox: &SandboxConfig,
    steps: &[TransitionStep],
    target_oracle: &str,
    identity: &RunIdentity,
    raw_rules: &[serde_json::Value],
) -> (ReplayOutcome, u64) {
    let result = replay_steps_on_session(
        session,
        run_dir,
        &sandbox.base_url,
        &sandbox.egress_block_patterns,
        steps,
        target_oracle,
        identity,
        raw_rules,
    )
    .await;
    let _ = send_or_spawn_daemon(
        session,
        run_dir,
        &IpcRequest::Close { auth_token: None },
        &sandbox.egress_block_patterns,
    )
    .await;
    result
}

#[allow(clippy::too_many_arguments)]
async fn replay_steps_on_session(
    session: &str,
    run_dir: &Path,
    base_url: &str,
    block_urls: &[String],
    steps: &[TransitionStep],
    target_oracle: &str,
    identity: &RunIdentity,
    raw_rules: &[serde_json::Value],
) -> (ReplayOutcome, u64) {
    let oracle_ctx = OracleCtx::new(identity);
    let clean_base = base_url.trim_end_matches('/');
    let mut first_other_failure: Option<String> = None;
    let mut max_spinner_ms = 0u64;

    for step in steps {
        let req = step_to_ipc(&step.action, clean_base);
        let Ok(IpcResponse::Ok {
            payload: Some(payload),
        }) = send_or_spawn_daemon(session, run_dir, &req, block_urls).await
        else {
            return (ReplayOutcome::Passed, max_spinner_ms);
        };

        max_spinner_ms = max_spinner_ms.max(payload.telemetry.spinner_elapsed_ms);
        let capture = build_step_capture(step, *payload);
        let eval = evaluate_with_isolation(&oracle_ctx, &capture, raw_rules, &[]);
        for finding in eval.findings {
            if !finding.blocking {
                continue;
            }
            if finding.oracle_id == target_oracle {
                return (
                    ReplayOutcome::Failed {
                        oracle_id: finding.oracle_id,
                    },
                    max_spinner_ms,
                );
            }
            if first_other_failure.is_none() {
                first_other_failure = Some(finding.oracle_id);
            }
        }
    }

    let outcome = match first_other_failure {
        Some(other) => ReplayOutcome::Failed { oracle_id: other },
        None => ReplayOutcome::Passed,
    };
    (outcome, max_spinner_ms)
}

fn step_to_ipc(action: &StepAction, clean_base: &str) -> IpcRequest {
    match action {
        StepAction::Open { url } => {
            let resolved = if url.starts_with("http://") || url.starts_with("https://") {
                url.clone()
            } else {
                format!("{clean_base}{url}")
            };
            IpcRequest::Open {
                url: resolved,
                auth_token: None,
            }
        }
        StepAction::Click { target } => IpcRequest::Click {
            target: target.clone(),
            auth_token: None,
        },
        StepAction::Fill { target, value } => IpcRequest::Fill {
            target: target.clone(),
            value: value.clone(),
            auth_token: None,
        },
        StepAction::Press { target, key } => IpcRequest::Press {
            target: target.clone(),
            key: key.clone(),
            auth_token: None,
        },
    }
}

fn build_step_capture(step: &TransitionStep, payload: IpcActionPayload) -> StepCapture {
    StepCapture {
        step: step.clone(),
        post_state: payload.state_node,
        telemetry: payload.telemetry,
        facets: BTreeMap::new(),
    }
}

fn rewrite_open_url(steps: &[TransitionStep], cf_url: &str) -> Vec<TransitionStep> {
    let mut rewritten = steps.to_vec();
    for step in &mut rewritten {
        if let StepAction::Open { url } = &mut step.action {
            cf_url.clone_into(url);
            break;
        }
    }
    rewritten
}

fn summarize_disposition(disposition: &DroneDisposition, default_len: usize) -> (&'static str, u8, usize) {
    match disposition {
        DroneDisposition::Confirmed(verdict) => {
            ("confirmed", verdict.replays_failed(), verdict.shrunk_steps().len())
        }
        DroneDisposition::FlakySuspect { failures, .. } => ("flaky_suspect", *failures, default_len),
        DroneDisposition::Discarded { .. } => ("discarded", 0, default_len),
    }
}

fn sanitize_session_slug(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .take(24)
        .collect()
}

fn load_sandbox_config(root: &Path) -> Result<SandboxConfig, DroneError> {
    let raw = fs::read_to_string(root.join("assay/config.yaml"))?;
    let parsed: ConfigFile = serde_yaml::from_str(&raw)?;
    Ok(parsed.sandbox)
}

fn load_raw_predicates(path: Option<&Path>) -> Result<Vec<serde_json::Value>, DroneError> {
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
        let json_val = serde_json::to_value(yaml_val)
            .map_err(|err| DroneError::Io(std::io::Error::other(err.to_string())))?;
        return Ok(json_val.as_array().cloned().unwrap_or_default());
    }
    let json_val: serde_json::Value = serde_json::from_str(&raw)?;
    Ok(json_val.as_array().cloned().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use assay_core::model::ExplorerCtx;

    use super::*;

    #[test]
    fn worker_args_include_counterfactual_and_predicates() {
        let args = DroneVerifyArgs {
            lead_id: "lead-1".to_owned(),
            run_dir: PathBuf::from("/tmp/run"),
            root: PathBuf::from("/tmp/repo"),
            predicates_path: Some(PathBuf::from("/tmp/preds.yaml")),
            base_url: Some("http://127.0.0.1:4000".to_owned()),
            base_counterfactual_url: Some("http://127.0.0.1:4000/base".to_owned()),
            run_id: "r1".to_owned(),
            base_sha: "aaa".to_owned(),
            pr_sha: "bbb".to_owned(),
        };
        let built = build_worker_args(&args);
        assert_eq!(built[0], "internal-drone-worker");
        assert!(built.contains(&"--predicates".to_owned()));
        assert!(built.contains(&"--base-counterfactual-url".to_owned()));
    }

    #[test]
    fn verdict_record_round_trips_flaky_and_confirmed() -> Result<(), Box<dyn std::error::Error>> {
        let identity = RunIdentity {
            run_id: "r1".to_owned(),
            base_sha: "a".to_owned(),
            pr_sha: "b".to_owned(),
        };
        let lead = ExplorerCtx::new(&identity).record_lead(
            "lead-flaky",
            "tier1.http_5xx",
            3,
            "artifacts/snap-0.yaml",
            vec![TransitionStep {
                step_index: 0,
                action: StepAction::Open {
                    url: "/flaky".to_owned(),
                },
                expected_route: None,
            }],
        );
        let disp = evaluate_drone_replays(
            &DroneCtx::new(&identity),
            &lead,
            &[
                ReplayOutcome::Failed {
                    oracle_id: "tier1.http_5xx".to_owned(),
                },
                ReplayOutcome::Passed,
                ReplayOutcome::Passed,
            ],
            lead.steps.clone(),
        );
        let record = VerdictRecord {
            lead_id: lead.lead_id,
            run_id: identity.run_id,
            base_sha: identity.base_sha,
            pr_sha: identity.pr_sha,
            original_steps: 1,
            shrunk_steps_count: 1,
            probes_used: 0,
            spinner_elapsed_ms: 0,
            counterfactual_regressed_on_pr: None,
            disposition: disp,
        };
        let encoded = serde_json::to_string(&record)?;
        let decoded: VerdictRecord = serde_json::from_str(&encoded)?;
        assert!(matches!(
            decoded.disposition,
            DroneDisposition::FlakySuspect { failures: 1, total: 3, .. }
        ));
        Ok(())
    }
}
