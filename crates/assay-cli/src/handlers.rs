//! Phase 3 command handlers (`stg snapshot`, `lead record`, `drone verify`, `graduate`, `archive`).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use assay_cli::browser::daemon::{IpcActionPayload, IpcRequest, IpcResponse, send_or_spawn_daemon};
use assay_cli::cli::{DroneAction, GraduateFormatArg, LeadAction};
use assay_cli::drone::supervisor::{
    DroneVerifyArgs, VerdictRecord, run_drone_worker, spawn_isolated_drone_worker,
};
use assay_cli::ledger::store::{LedgerStore, write_json_atomic};
use assay_cli::output::{BoundedJsonEnvelope, serialize_bounded_json};
use assay_core::graduate::emit_spec;
use assay_core::model::{
    ExplorerCtx, GraduationFormat, GraduatorCtx, RunIdentity, TransitionEdge, TransitionStep,
};
use assay_core::stg::{DEFAULT_MAX_STATES_PER_ROUTE, InsertOutcome, StgGraph, rank_frontier_edges};
use assay_core::verify::DroneDisposition;
use serde::Serialize;

#[derive(Serialize)]
struct CompactFrontierEdge {
    control_id: String,
    input_class: String,
    visit_count: u64,
    pr_impact_weight_bps: u64,
}

#[derive(Serialize)]
struct StgSnapshotSummary {
    states_count: usize,
    max_states_per_route: usize,
    frontier_count: usize,
    top_edges: Vec<CompactFrontierEdge>,
}

#[derive(Serialize)]
struct LeadRecordSummary {
    lead_id: String,
    status: &'static str,
    oracle_id: String,
    step_count: usize,
    lead_path: String,
}

#[derive(Serialize)]
struct GraduateSuccessSummary {
    lead_id: String,
    generated_files: Vec<String>,
    shrunk_steps: usize,
}

#[derive(Serialize)]
struct GraduateRejectedSummary {
    lead_id: String,
    disposition: &'static str,
    reason: &'static str,
}

#[derive(Serialize)]
struct ArchiveSummary {
    run_name: String,
    merged_states: usize,
    ledger_entries: usize,
    ledger_valid: bool,
    archive_path: String,
}

/// Captures optional live page state, updates `stg.json`, and returns top `K <= 10` frontier edges.
pub async fn handle_stg_snapshot(
    stg_path_override: Option<PathBuf>,
    run_dir: &Path,
    url: Option<String>,
    session: Option<String>,
    limit: usize,
    impact_routes: &[String],
) -> Result<(String, ExitCode), Box<dyn std::error::Error>> {
    let stg_path = stg_path_override.unwrap_or_else(|| run_dir.join("stg.json"));
    let mut graph = if stg_path.exists() {
        serde_json::from_str::<StgGraph>(&fs::read_to_string(&stg_path)?)?
    } else {
        StgGraph::new(DEFAULT_MAX_STATES_PER_ROUTE)
    };

    if let Some(sess) = session {
        let req = match url {
            Some(target_url) => IpcRequest::Open {
                url: target_url,
                auth_token: None,
            },
            None => IpcRequest::Snapshot { auth_token: None },
        };
        let resp = send_or_spawn_daemon(&sess, run_dir, &req, &[]).await?;
        let payload = unwrap_payload(resp)?;
        record_snapshot_into_graph(&mut graph, &payload, impact_routes);
        write_json_atomic(&stg_path, &graph)?;
    }

    let capped_limit = limit.min(10);
    let top_edges: Vec<CompactFrontierEdge> = rank_frontier_edges(&graph.edges, capped_limit)
        .into_iter()
        .map(|edge| CompactFrontierEdge {
            control_id: edge.control_id.clone(),
            input_class: edge.input_class.clone(),
            visit_count: edge.visit_count,
            pr_impact_weight_bps: edge.pr_impact_weight_bps,
        })
        .collect();

    emit(
        "stg.snapshot",
        "ok",
        StgSnapshotSummary {
            states_count: graph.states.len(),
            max_states_per_route: graph.max_states_per_route,
            frontier_count: graph.edges.len(),
            top_edges,
        },
        ExitCode::SUCCESS,
    )
}

fn record_snapshot_into_graph(
    graph: &mut StgGraph,
    payload: &IpcActionPayload,
    impact_routes: &[String],
) {
    let node = payload.state_node.clone();
    let is_impacted = impact_routes
        .iter()
        .any(|r| node.normalized_route.starts_with(r));
    let weight_bps = if is_impacted { 15_000 } else { 10_000 };
    let from_id = node.id.clone();
    let affordances = node.affordances.clone();
    let _ = graph.insert_state(node);

    for aff in affordances {
        let control_id = if aff.label.is_empty() {
            aff.role.clone()
        } else {
            format!("{}:{}", aff.role, aff.label)
        };
        let already_listed = graph
            .edges
            .iter()
            .any(|e| e.from == from_id && e.control_id == control_id);
        if already_listed {
            continue;
        }
        graph.edges.push(TransitionEdge {
            from: from_id.clone(),
            to: None,
            control_id,
            input_class: aff.role,
            guard: None,
            visit_count: 0,
            pr_impact_weight_bps: weight_bps,
        });
    }
}

/// Records an untrusted `UNVERIFIED_LEAD` strictly through `ExplorerCtx`.
pub fn handle_lead(action: LeadAction) -> Result<(String, ExitCode), Box<dyn std::error::Error>> {
    let LeadAction::Record {
        lead_id,
        oracle_id,
        ledger_seq,
        artifact_path,
        steps_file,
        run_dir,
        run_id,
        base_sha,
        pr_sha,
        ..
    } = action;

    let steps: Vec<TransitionStep> = serde_json::from_str(&fs::read_to_string(&steps_file)?)?;
    if steps.is_empty() {
        return Err("steps file must contain at least one transition step".into());
    }
    let step_count = steps.len();
    let identity = RunIdentity {
        run_id,
        base_sha,
        pr_sha,
    };
    let lead = ExplorerCtx::new(&identity).record_lead(
        lead_id.clone(),
        oracle_id.clone(),
        ledger_seq,
        artifact_path,
        steps,
    );

    let rel_path = format!("leads/{lead_id}.json");
    write_json_atomic(&run_dir.join(&rel_path), &lead)?;
    LedgerStore::new(run_dir.join("ledger.jsonl")).append_event(
        "lead_recorded",
        None,
        Some(rel_path.clone()),
        format!("lead={lead_id} oracle={oracle_id} status=UNVERIFIED_LEAD"),
    )?;

    emit(
        "lead.record",
        "ok",
        LeadRecordSummary {
            lead_id,
            status: "UNVERIFIED_LEAD",
            oracle_id,
            step_count,
            lead_path: rel_path,
        },
        ExitCode::SUCCESS,
    )
}

/// Dispatches `assay drone verify` to an isolated zero-LLM OS child process.
pub fn handle_drone(action: DroneAction) -> Result<(String, ExitCode), Box<dyn std::error::Error>> {
    let DroneAction::Verify {
        lead_id,
        run_dir,
        root,
        predicates,
        base_url,
        base_counterfactual_url,
        run_id,
        base_sha,
        pr_sha,
        ..
    } = action;

    let stdout = spawn_isolated_drone_worker(&DroneVerifyArgs {
        lead_id,
        run_dir,
        root,
        predicates_path: predicates,
        base_url,
        base_counterfactual_url,
        run_id,
        base_sha,
        pr_sha,
    })?;
    Ok((stdout, ExitCode::SUCCESS))
}

/// Executes inside the isolated zero-LLM `internal-drone-worker` OS subprocess.
#[allow(clippy::too_many_arguments)]
pub async fn handle_internal_drone_worker(
    lead_path: &Path,
    run_dir: PathBuf,
    root: PathBuf,
    predicates: Option<PathBuf>,
    base_url: Option<String>,
    base_counterfactual_url: Option<String>,
    run_id: String,
    base_sha: String,
    pr_sha: String,
) -> Result<(String, ExitCode), Box<dyn std::error::Error>> {
    let lead_id = lead_path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("invalid lead_path filename")?
        .to_owned();
    let summary = run_drone_worker(&DroneVerifyArgs {
        lead_id,
        run_dir,
        root,
        predicates_path: predicates,
        base_url,
        base_counterfactual_url,
        run_id,
        base_sha,
        pr_sha,
    })
    .await?;
    emit("drone.verify", "ok", summary, ExitCode::SUCCESS)
}

/// Graduates only Drone-confirmed `3/3` verdicts into standalone regression specs.
pub fn handle_graduate(
    verdict_path: &Path,
    format_arg: GraduateFormatArg,
    output_dir: &str,
    root: &Path,
    run_dir: Option<&Path>,
) -> Result<(String, ExitCode), Box<dyn std::error::Error>> {
    let record: VerdictRecord = serde_json::from_str(&fs::read_to_string(verdict_path)?)?;
    let verdict = match record.disposition {
        DroneDisposition::Confirmed(v) => v,
        DroneDisposition::FlakySuspect { .. } => {
            return emit(
                "graduate",
                "rejected_unconfirmed",
                GraduateRejectedSummary {
                    lead_id: record.lead_id,
                    disposition: "flaky_suspect",
                    reason: "Only 3/3 Drone-confirmed verdicts may graduate.",
                },
                ExitCode::from(1),
            );
        }
        DroneDisposition::Discarded { .. } => {
            return emit(
                "graduate",
                "rejected_unconfirmed",
                GraduateRejectedSummary {
                    lead_id: record.lead_id,
                    disposition: "discarded",
                    reason: "Discarded leads cannot graduate into regression tests.",
                },
                ExitCode::from(1),
            );
        }
    };

    let identity = RunIdentity {
        run_id: record.run_id,
        base_sha: record.base_sha,
        pr_sha: record.pr_sha,
    };
    let grad = GraduatorCtx::new(&identity);
    let formats = match format_arg {
        GraduateFormatArg::PlaywrightTs => vec![GraduationFormat::PlaywrightTs],
        GraduateFormatArg::AssayYaml => vec![GraduationFormat::AssayYaml],
        GraduateFormatArg::Both => vec![GraduationFormat::PlaywrightTs, GraduationFormat::AssayYaml],
    };

    let mut generated_files = Vec::new();
    for fmt in formats {
        let artifact = emit_spec(&grad, &verdict, fmt, output_dir);
        let dest = root.join(&artifact.relative_path);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&dest, artifact.content)?;
        generated_files.push(artifact.relative_path);
    }

    if let Some(dir) = run_dir {
        LedgerStore::new(dir.join("ledger.jsonl")).append_event(
            "graduated",
            None,
            generated_files.first().cloned(),
            format!("lead={} files={}", verdict.lead_id(), generated_files.len()),
        )?;
    }

    emit(
        "graduate",
        "ok",
        GraduateSuccessSummary {
            lead_id: verdict.lead_id().to_owned(),
            generated_files,
            shrunk_steps: verdict.shrunk_steps().len(),
        },
        ExitCode::SUCCESS,
    )
}

/// Archives a run summary and merges verified states into `<root>/assay/stg/stg.json`.
pub fn handle_archive(
    run_dir: &Path,
    root: &Path,
) -> Result<(String, ExitCode), Box<dyn std::error::Error>> {
    let run_name = run_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("run")
        .to_owned();
    let ledger = LedgerStore::new(run_dir.join("ledger.jsonl"));
    let entries = ledger.read_and_verify()?;

    let baseline_path = root.join("assay/stg/stg.json");
    let mut baseline = if baseline_path.exists() {
        serde_json::from_str::<StgGraph>(&fs::read_to_string(&baseline_path)?)?
    } else {
        StgGraph::new(DEFAULT_MAX_STATES_PER_ROUTE)
    };

    let mut merged_states = 0usize;
    let run_stg_path = run_dir.join("stg.json");
    if run_stg_path.exists() {
        let run_graph: StgGraph = serde_json::from_str(&fs::read_to_string(&run_stg_path)?)?;
        for node in run_graph.states.into_values() {
            if baseline.insert_state(node) == InsertOutcome::Inserted {
                merged_states += 1;
            }
        }
        write_json_atomic(&baseline_path, &baseline)?;
    }

    let archive_rel = format!("assay/runs/archive/{run_name}/summary.json");
    let summary = ArchiveSummary {
        run_name,
        merged_states,
        ledger_entries: entries.len(),
        ledger_valid: true,
        archive_path: archive_rel.clone(),
    };
    write_json_atomic(&root.join(&archive_rel), &summary)?;
    emit("archive", "ok", summary, ExitCode::SUCCESS)
}

fn unwrap_payload(resp: IpcResponse) -> Result<IpcActionPayload, Box<dyn std::error::Error>> {
    match resp {
        IpcResponse::Ok {
            payload: Some(data),
        } => Ok(*data),
        IpcResponse::Ok { payload: None } => Err("daemon returned empty payload".into()),
        IpcResponse::Error { message } => Err(message.into()),
    }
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
