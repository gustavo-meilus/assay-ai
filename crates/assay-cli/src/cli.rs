//! Non-interactive `clap` CLI definition for `assay`.

use std::path::PathBuf;

use clap::{Parser, Subcommand, ValueEnum};

use crate::browser::daemon::DEFAULT_IDLE_TIMEOUT_SECS;
use crate::skills::installer::InstallScope;

#[derive(Debug, Parser)]
#[command(name = "assay", version, about = "Grey-Box Neuro-Symbolic QA Engine")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum ScopeArg {
    Project,
    Global,
}

impl From<ScopeArg> for InstallScope {
    fn from(value: ScopeArg) -> Self {
        match value {
            ScopeArg::Project => Self::Project,
            ScopeArg::Global => Self::Global,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum WorkflowArg {
    #[value(name = "qa-smoke")]
    Smoke,
    #[value(name = "qa-pr-regression")]
    PrRegression,
    #[value(name = "qa-exploratory")]
    Exploratory,
}

impl From<WorkflowArg> for assay_core::dag::WorkflowName {
    fn from(value: WorkflowArg) -> Self {
        match value {
            WorkflowArg::Smoke => Self::QaSmoke,
            WorkflowArg::PrRegression => Self::QaPrRegression,
            WorkflowArg::Exploratory => Self::QaExploratory,
        }
    }
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Initialize canonical `.agents/skills/` and `assay/config.yaml`.
    Init {
        #[arg(long, value_enum, default_value_t = ScopeArg::Project)]
        scope: ScopeArg,
        #[arg(long, default_value = "agents")]
        tools: String,
        #[arg(long, default_value = ".")]
        root: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Safely refresh managed `assay*` skills without overwriting custom files.
    Update {
        #[arg(long, default_value = ".")]
        root: PathBuf,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        json: bool,
    },
    /// Report workflow DAG readiness.
    Status {
        #[arg(long, value_enum, default_value_t = WorkflowArg::PrRegression)]
        workflow: WorkflowArg,
        #[arg(long)]
        json: bool,
    },
    /// Print concise next-step instructions for a workflow artifact.
    Instructions {
        artifact: String,
        #[arg(long, value_enum, default_value_t = WorkflowArg::PrRegression)]
        workflow: WorkflowArg,
        #[arg(long)]
        json: bool,
    },
    /// Print version and installation metadata.
    Version {
        #[arg(long)]
        check: bool,
        #[arg(long)]
        json: bool,
    },
    /// Validate local `assay` workspace files and anti-masking invariants.
    Validate {
        #[arg(long, default_value = ".")]
        root: PathBuf,
        #[arg(long)]
        base: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Inspect or verify cached browser binaries.
    Setup {
        #[command(subcommand)]
        action: SetupAction,
    },
    /// Run ephemeral sandbox lifecycle commands.
    Sandbox {
        #[command(subcommand)]
        action: SandboxAction,
    },
    /// Execute State Transition Graph (`STG`) commands.
    Stg {
        #[command(subcommand)]
        action: StgAction,
    },
    /// Drive the disk-backed per-session `CDP` browser daemon.
    Browser {
        #[command(subcommand)]
        action: BrowserAction,
    },
    /// Internal hidden background daemon entry point.
    #[command(hide = true)]
    InternalDaemon {
        #[arg(long)]
        session: String,
        #[arg(long, default_value = ".assay-run")]
        run_dir: PathBuf,
        #[arg(long, default_value_t = DEFAULT_IDLE_TIMEOUT_SECS)]
        idle_timeout_secs: u64,
        #[arg(long = "block-url")]
        block_urls: Vec<String>,
    },
    /// Diff-to-surface static impact analysis (`git diff`, `AST`, `OpenAPI`, globs).
    Impact {
        #[arg(long)]
        base: String,
        #[arg(long, default_value = ".")]
        root: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Record an untrusted `UNVERIFIED_LEAD` via the read-only Explorer boundary.
    Lead {
        #[command(subcommand)]
        action: LeadAction,
    },
    /// Evaluate deterministic Tier-1/2/3 oracles with Tier-2 fault isolation.
    Oracle {
        #[command(subcommand)]
        action: OracleAction,
    },
    /// Execute process-isolated `3/3` clean-room Drone verification.
    Drone {
        #[command(subcommand)]
        action: DroneAction,
    },
    /// Hidden zero-LLM OS subprocess entry point invoked by `assay drone verify`.
    #[command(hide = true)]
    InternalDroneWorker {
        #[arg(long)]
        lead_path: PathBuf,
        #[arg(long)]
        run_dir: PathBuf,
        #[arg(long, default_value = ".")]
        root: PathBuf,
        #[arg(long)]
        predicates: Option<PathBuf>,
        #[arg(long)]
        base_url: Option<String>,
        #[arg(long)]
        base_counterfactual_url: Option<String>,
        #[arg(long, default_value = "run-local")]
        run_id: String,
        #[arg(long, default_value = "base")]
        base_sha: String,
        #[arg(long, default_value = "pr")]
        pr_sha: String,
    },
    /// Graduate a Drone-confirmed `3/3` verdict into standalone zero-LLM regression specs.
    Graduate {
        verdict_path: PathBuf,
        #[arg(long, value_enum, default_value_t = GraduateFormatArg::PlaywrightTs)]
        format: GraduateFormatArg,
        #[arg(long, default_value = "tests/generated")]
        output_dir: String,
        #[arg(long, default_value = ".")]
        root: PathBuf,
        #[arg(long)]
        run_dir: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Archive a completed run and merge verified states into baseline `STG`.
    Archive {
        #[arg(long)]
        run_dir: PathBuf,
        #[arg(long, default_value = ".")]
        root: PathBuf,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum GraduateFormatArg {
    #[value(name = "playwright-ts")]
    PlaywrightTs,
    #[value(name = "assay-yaml")]
    AssayYaml,
    #[value(name = "both")]
    Both,
}

#[derive(Debug, Subcommand)]
pub enum LeadAction {
    /// Persist an `UNVERIFIED_LEAD` JSON record (Explorers cannot confirm bugs).
    Record {
        #[arg(long)]
        lead_id: String,
        #[arg(long)]
        oracle_id: String,
        #[arg(long, default_value_t = 0)]
        ledger_seq: u64,
        #[arg(long, default_value = "artifacts/snap-0.yaml")]
        artifact_path: String,
        #[arg(long)]
        steps_file: PathBuf,
        #[arg(long)]
        run_dir: PathBuf,
        #[arg(long, default_value = "run-local")]
        run_id: String,
        #[arg(long, default_value = "base")]
        base_sha: String,
        #[arg(long, default_value = "pr")]
        pr_sha: String,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum DroneAction {
    /// Spawn a zero-LLM isolated `3/3` clean-room Drone subprocess for `lead_id`.
    Verify {
        lead_id: String,
        #[arg(long)]
        run_dir: PathBuf,
        #[arg(long, default_value = ".")]
        root: PathBuf,
        #[arg(long)]
        predicates: Option<PathBuf>,
        #[arg(long)]
        base_url: Option<String>,
        #[arg(long)]
        base_counterfactual_url: Option<String>,
        #[arg(long, default_value = "run-local")]
        run_id: String,
        #[arg(long, default_value = "base")]
        base_sha: String,
        #[arg(long, default_value = "pr")]
        pr_sha: String,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum SetupAction {
    /// Detect cached Linux/system Chromium binary.
    Browsers {
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum OracleAction {
    /// Evaluate a captured `StepCapture` JSON against optional Tier-2 predicates.
    Eval {
        #[arg(long)]
        capture: PathBuf,
        #[arg(long)]
        predicates: Option<PathBuf>,
        #[arg(long = "advisory")]
        advisories: Vec<String>,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum SandboxAction {
    /// Run `sandbox.resetCommand` and verify `sandbox.healthUrl` within timeout.
    Reset {
        #[arg(long, default_value = ".")]
        root: PathBuf,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum StgAction {
    /// Execute zero-LLM deterministic Tier-0 smoke walk across routes.
    Walk {
        #[arg(long)]
        base_url: Option<String>,
        #[arg(long, default_value = "/")]
        routes: String,
        #[arg(long, default_value = ".")]
        root: PathBuf,
        #[arg(long)]
        run_dir: Option<PathBuf>,
        #[arg(long, default_value = "smoke")]
        session: String,
        #[arg(long = "block-url")]
        block_urls: Vec<String>,
        #[arg(long)]
        json: bool,
    },
    /// Snapshot current `STG` state and rank top `K <= 10` unexplored frontier edges.
    Snapshot {
        #[arg(long)]
        stg_path: Option<PathBuf>,
        #[arg(long, default_value = ".assay-run")]
        run_dir: PathBuf,
        #[arg(long)]
        url: Option<String>,
        #[arg(long)]
        session: Option<String>,
        #[arg(long, default_value_t = 10)]
        limit: usize,
        #[arg(long = "impact-route")]
        impact_routes: Vec<String>,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum BrowserAction {
    /// Navigate session browser to `url`.
    Open {
        url: String,
        #[arg(long, default_value = "default")]
        session: String,
        #[arg(long, default_value = ".assay-run")]
        run_dir: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Capture compact `@e1..@eN` YAML snapshot to disk.
    Snapshot {
        #[arg(long, default_value = "default")]
        session: String,
        #[arg(long, default_value = ".assay-run")]
        run_dir: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Click element ref (4-stage actionability guarded).
    Click {
        target: String,
        #[arg(long, default_value = "default")]
        session: String,
        #[arg(long, default_value = ".assay-run")]
        run_dir: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Fill input element ref with `value`.
    Fill {
        target: String,
        value: String,
        #[arg(long, default_value = "default")]
        session: String,
        #[arg(long, default_value = ".assay-run")]
        run_dir: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Press keyboard key on focused element ref.
    Press {
        target: String,
        key: String,
        #[arg(long, default_value = "default")]
        session: String,
        #[arg(long, default_value = ".assay-run")]
        run_dir: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Close and reap the per-session daemon.
    Close {
        #[arg(long, default_value = "default")]
        session: String,
        #[arg(long)]
        json: bool,
    },
}
