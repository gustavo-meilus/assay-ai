//! Core value types, lazy extension facets, and compile-time role newtypes.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Deterministic `SHA-256` hex identifier for a normalized UI/grey-box state.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct StateId(pub String);

/// Equivalence-class cardinality bucket for repeated interactive templates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardinalityBucket {
    Zero,
    One,
    Many,
}

/// Raw interactive control extracted from an `AXTree` snapshot before normalization.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawAffordance {
    pub role: String,
    pub label: String,
    pub enabled: bool,
    pub selected_or_checked: Option<bool>,
    pub expanded: Option<bool>,
}

/// Normalized interactive control template included in hybrid `StateId` hashing.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Affordance {
    pub role: String,
    pub label: String,
    pub enabled: bool,
    pub selected_or_checked: Option<bool>,
    pub expanded: Option<bool>,
    pub cardinality: CardinalityBucket,
}

/// Normalized state node composing orthogonal value fields without mutable links.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateNode {
    pub id: StateId,
    pub normalized_route: String,
    pub active_overlay: Option<String>,
    pub affordances: Vec<Affordance>,
    pub digest: BTreeMap<String, String>,
}

/// Interactive browser action recorded on a transition edge or replay step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StepAction {
    Open { url: String },
    Click { target: String },
    Fill { target: String, value: String },
    Press { target: String, key: String },
}

/// One reproducible step within an exploration or Drone replay path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransitionStep {
    pub step_index: u32,
    pub action: StepAction,
    pub expected_route: Option<String>,
}

/// Candidate outgoing transition in the State Transition Graph (`STG`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransitionEdge {
    pub from: StateId,
    pub to: Option<StateId>,
    pub control_id: String,
    pub input_class: String,
    pub guard: Option<String>,
    pub visit_count: u64,
    /// PR impact weight in basis points (`10_000` equals `1.00`).
    pub pr_impact_weight_bps: u64,
}

/// Compact runtime telemetry captured after executing a browser transition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkConsoleSummary {
    pub http_statuses: Vec<u16>,
    pub unexpected_4xx_count: u32,
    pub uncaught_js_errors: Vec<String>,
    pub console_errors: Vec<String>,
    pub dom_changed: bool,
    pub network_changed: bool,
    pub digest_changed: bool,
    pub spinner_elapsed_ms: u64,
}

/// Closed set of optional lazy extension facets attached to a `StepCapture`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FacetKind {
    AxeViolations,
    OpenApiDrift,
    DbRowDiff,
    ScreenshotPath,
    BaseBranchOutcome,
}

/// Payload stored inside an optional lazy extension facet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "encoding", content = "value", rename_all = "snake_case")]
pub enum FacetPayload {
    Json(String),
    ArtifactPath(String),
}

/// Immutable capture of one transition step plus lazily attached extension facets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepCapture {
    pub step: TransitionStep,
    pub post_state: StateNode,
    pub telemetry: NetworkConsoleSummary,
    #[serde(default)]
    pub facets: BTreeMap<FacetKind, FacetPayload>,
}

impl StepCapture {
    /// Returns the requested lazy extension facet if populated.
    #[must_use]
    pub fn facet(&self, kind: FacetKind) -> Option<&FacetPayload> {
        self.facets.get(&kind)
    }

    /// Returns a copy of this capture with the given lazy extension facet attached.
    #[must_use]
    pub fn with_facet(mut self, kind: FacetKind, payload: FacetPayload) -> Self {
        self.facets.insert(kind, payload);
        self
    }
}

/// Shared run provenance identity referenced by role capability contexts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunIdentity {
    pub run_id: String,
    pub base_sha: String,
    pub pr_sha: String,
}

/// Role capability token for planning (`assay-charter`).
#[derive(Debug, Clone, Copy)]
pub struct PlannerCtx<'a>(&'a RunIdentity);

impl<'a> PlannerCtx<'a> {
    #[must_use]
    pub const fn new(identity: &'a RunIdentity) -> Self {
        Self(identity)
    }

    #[must_use]
    pub const fn identity(self) -> &'a RunIdentity {
        self.0
    }
}

/// Role capability token for exploration (`assay-explore`).
///
/// Explorers may record `UnverifiedLead` items only and cannot construct a
/// `ConfirmedVerdict`.
#[derive(Debug, Clone, Copy)]
pub struct ExplorerCtx<'a>(&'a RunIdentity);

impl<'a> ExplorerCtx<'a> {
    #[must_use]
    pub const fn new(identity: &'a RunIdentity) -> Self {
        Self(identity)
    }

    #[must_use]
    pub const fn identity(self) -> &'a RunIdentity {
        self.0
    }

    /// Constructs an untrusted lead bound to a ledger sequence ID and artifact path.
    #[must_use]
    pub fn record_lead(
        self,
        lead_id: impl Into<String>,
        oracle_id: impl Into<String>,
        ledger_seq: u64,
        artifact_path: impl Into<String>,
        steps: Vec<TransitionStep>,
    ) -> UnverifiedLead {
        UnverifiedLead {
            lead_id: lead_id.into(),
            oracle_id: oracle_id.into(),
            status: LeadStatus::UnverifiedLead,
            ledger_seq,
            artifact_path: artifact_path.into(),
            steps,
            run_id: self.0.run_id.clone(),
        }
    }
}

/// Role capability token for deterministic oracle evaluation.
#[derive(Debug, Clone, Copy)]
pub struct OracleCtx<'a>(&'a RunIdentity);

impl<'a> OracleCtx<'a> {
    #[must_use]
    pub const fn new(identity: &'a RunIdentity) -> Self {
        Self(identity)
    }

    #[must_use]
    pub const fn identity(self) -> &'a RunIdentity {
        self.0
    }
}

/// Role capability token for the process-isolated `3/3` clean-room Drone.
#[derive(Debug, Clone, Copy)]
pub struct DroneCtx<'a>(&'a RunIdentity);

impl<'a> DroneCtx<'a> {
    #[must_use]
    pub const fn new(identity: &'a RunIdentity) -> Self {
        Self(identity)
    }

    #[must_use]
    pub const fn identity(self) -> &'a RunIdentity {
        self.0
    }
}

/// Role capability token for regression test graduation (`assay graduate`).
#[derive(Debug, Clone, Copy)]
pub struct GraduatorCtx<'a>(&'a RunIdentity);

impl<'a> GraduatorCtx<'a> {
    #[must_use]
    pub const fn new(identity: &'a RunIdentity) -> Self {
        Self(identity)
    }

    #[must_use]
    pub const fn identity(self) -> &'a RunIdentity {
        self.0
    }
}

/// Lead status emitted exclusively by Explorers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LeadStatus {
    UnverifiedLead,
}

/// Untrusted finding emitted by an Explorer pending clean-room Drone replay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnverifiedLead {
    pub lead_id: String,
    pub oracle_id: String,
    pub status: LeadStatus,
    pub ledger_seq: u64,
    pub artifact_path: String,
    pub steps: Vec<TransitionStep>,
    pub run_id: String,
}

/// Validation error returned when deserializing a malformed `ConfirmedVerdict`.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ConfirmedVerdictError {
    #[error("confirmed verdict requires 3/3 matching failures, got {failed}/{total}")]
    InvalidReplayCount { failed: u8, total: u8 },
    #[error("confirmed verdict lead_id must not be empty")]
    EmptyLeadId,
    #[error("confirmed verdict oracle_id must not be empty")]
    EmptyOracleId,
    #[error("confirmed verdict shrunk_steps must not be empty")]
    EmptyShrunkSteps,
}

#[derive(Deserialize)]
struct RawConfirmedVerdict {
    lead_id: String,
    oracle_id: String,
    shrunk_steps: Vec<TransitionStep>,
    replays_failed: u8,
    replays_total: u8,
    base_sha: String,
    pr_sha: String,
    ledger_seq: u64,
}

impl TryFrom<RawConfirmedVerdict> for ConfirmedVerdict {
    type Error = ConfirmedVerdictError;

    fn try_from(raw: RawConfirmedVerdict) -> Result<Self, Self::Error> {
        if raw.replays_failed != 3 || raw.replays_total != 3 {
            return Err(ConfirmedVerdictError::InvalidReplayCount {
                failed: raw.replays_failed,
                total: raw.replays_total,
            });
        }
        if raw.lead_id.trim().is_empty() {
            return Err(ConfirmedVerdictError::EmptyLeadId);
        }
        if raw.oracle_id.trim().is_empty() {
            return Err(ConfirmedVerdictError::EmptyOracleId);
        }
        if raw.shrunk_steps.is_empty() {
            return Err(ConfirmedVerdictError::EmptyShrunkSteps);
        }
        Ok(Self {
            lead_id: raw.lead_id,
            oracle_id: raw.oracle_id,
            shrunk_steps: raw.shrunk_steps,
            replays_failed: raw.replays_failed,
            replays_total: raw.replays_total,
            base_sha: raw.base_sha,
            pr_sha: raw.pr_sha,
            ledger_seq: raw.ledger_seq,
        })
    }
}

/// Confirmed `3/3` Drone verdict.
///
/// Fields are private so only `crate::verify` can mint a `ConfirmedVerdict`
/// after checking the clean-room `3/3` reproducibility invariant. Deserialization
/// validates the `3/3` replay ratio, non-empty trimmed identifiers, and non-empty
/// shrunk steps to reject forged JSON payloads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawConfirmedVerdict")]
pub struct ConfirmedVerdict {
    lead_id: String,
    oracle_id: String,
    shrunk_steps: Vec<TransitionStep>,
    replays_failed: u8,
    replays_total: u8,
    base_sha: String,
    pr_sha: String,
    ledger_seq: u64,
}

impl ConfirmedVerdict {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new_confirmed(
        lead_id: String,
        oracle_id: String,
        shrunk_steps: Vec<TransitionStep>,
        replays_failed: u8,
        replays_total: u8,
        base_sha: String,
        pr_sha: String,
        ledger_seq: u64,
    ) -> Self {
        Self {
            lead_id,
            oracle_id,
            shrunk_steps,
            replays_failed,
            replays_total,
            base_sha,
            pr_sha,
            ledger_seq,
        }
    }

    #[must_use]
    pub fn lead_id(&self) -> &str {
        &self.lead_id
    }

    #[must_use]
    pub fn oracle_id(&self) -> &str {
        &self.oracle_id
    }

    #[must_use]
    pub fn shrunk_steps(&self) -> &[TransitionStep] {
        &self.shrunk_steps
    }

    #[must_use]
    pub const fn replays_failed(&self) -> u8 {
        self.replays_failed
    }

    #[must_use]
    pub const fn replays_total(&self) -> u8 {
        self.replays_total
    }

    #[must_use]
    pub fn base_sha(&self) -> &str {
        &self.base_sha
    }

    #[must_use]
    pub fn pr_sha(&self) -> &str {
        &self.pr_sha
    }

    #[must_use]
    pub const fn ledger_seq(&self) -> u64 {
        self.ledger_seq
    }
}

/// Authority tier of an oracle finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OracleTier {
    Tier1HardFault,
    Tier2Contract,
    Tier3Advisory,
}

/// Deterministic finding produced by an oracle rule over captured evidence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OracleFinding {
    pub oracle_id: String,
    pub tier: OracleTier,
    pub blocking: bool,
    pub summary: String,
    pub step_index: u32,
}

/// Supported standalone regression graduation formats in v0.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GraduationFormat {
    PlaywrightTs,
    AssayYaml,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verify::DroneDisposition;

    fn valid_verdict_json(
        lead_id: &str,
        oracle_id: &str,
        replays_failed: u8,
        replays_total: u8,
        steps_json: &str,
    ) -> String {
        format!(
            r#"{{
  "lead_id": "{lead_id}",
  "oracle_id": "{oracle_id}",
  "shrunk_steps": {steps_json},
  "replays_failed": {replays_failed},
  "replays_total": {replays_total},
  "base_sha": "base123",
  "pr_sha": "pr456",
  "ledger_seq": 7
}}"#
        )
    }

    const ONE_STEP: &str =
        r#"[{"step_index":0,"action":{"kind":"open","url":"/checkout"},"expected_route":"/checkout"}]"#;

    #[test]
    fn confirmed_verdict_deserializes_valid_three_of_three_payload() {
        let json = valid_verdict_json("lead-001", "tier1.http_5xx", 3, 3, ONE_STEP);
        let parsed: Result<ConfirmedVerdict, _> = serde_json::from_str(&json);
        assert!(parsed.is_ok());
        if let Ok(verdict) = parsed {
            assert_eq!(verdict.lead_id(), "lead-001");
            assert_eq!(verdict.oracle_id(), "tier1.http_5xx");
            assert_eq!(verdict.replays_failed(), 3);
            assert_eq!(verdict.replays_total(), 3);
            assert_eq!(verdict.shrunk_steps().len(), 1);
        }

        let disp_json = format!(
            r#"{{"disposition":"confirmed","lead_id":"lead-001","oracle_id":"tier1.http_5xx","shrunk_steps":{ONE_STEP},"replays_failed":3,"replays_total":3,"base_sha":"b","pr_sha":"p","ledger_seq":1}}"#
        );
        let disp: Result<DroneDisposition, _> = serde_json::from_str(&disp_json);
        assert!(matches!(disp, Ok(DroneDisposition::Confirmed(_))));
    }

    #[test]
    fn confirmed_verdict_rejects_forged_payloads() {
        let forged_cases = [
            valid_verdict_json("lead-001", "tier1.http_5xx", 0, 3, ONE_STEP),
            valid_verdict_json("lead-001", "tier1.http_5xx", 2, 3, ONE_STEP),
            valid_verdict_json("lead-001", "tier1.http_5xx", 3, 4, ONE_STEP),
            valid_verdict_json("   ", "tier1.http_5xx", 3, 3, ONE_STEP),
            valid_verdict_json("lead-001", "  \t ", 3, 3, ONE_STEP),
            valid_verdict_json("lead-001", "tier1.http_5xx", 3, 3, "[]"),
        ];

        for json in &forged_cases {
            assert!(
                serde_json::from_str::<ConfirmedVerdict>(json).is_err(),
                "expected ConfirmedVerdict rejection for: {json}"
            );
            let wrapped = format!(r#"{{"disposition":"confirmed",{}}}"#, json.trim_start_matches('{'));
            assert!(
                serde_json::from_str::<DroneDisposition>(&wrapped).is_err(),
                "expected DroneDisposition rejection for: {wrapped}"
            );
        }
    }
}
