//! Independent deterministic Tier-1, Tier-2, and Tier-3 oracle evaluation.

use serde::{Deserialize, Serialize};

use crate::model::{FacetKind, OracleCtx, OracleFinding, OracleTier, StepCapture};

/// Spinner duration threshold beyond which Tier-1 flags an infinite stall.
pub const MAX_SPINNER_MS: u64 = 10_000;

/// Static metadata descriptor for lazy oracle discovery without execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OracleDescriptor {
    pub id: &'static str,
    pub tier: OracleTier,
    pub description: &'static str,
}

/// Compile-time registry of built-in Tier-1 hard-fault oracles.
pub const TIER1_DESCRIPTORS: &[OracleDescriptor] = &[
    OracleDescriptor {
        id: "tier1.http_5xx",
        tier: OracleTier::Tier1HardFault,
        description: "HTTP 5xx response returned during transition.",
    },
    OracleDescriptor {
        id: "tier1.unexpected_4xx",
        tier: OracleTier::Tier1HardFault,
        description: "Unexpected HTTP 4xx response on valid transition.",
    },
    OracleDescriptor {
        id: "tier1.uncaught_js_error",
        tier: OracleTier::Tier1HardFault,
        description: "Uncaught page JavaScript exception.",
    },
    OracleDescriptor {
        id: "tier1.dead_control",
        tier: OracleTier::Tier1HardFault,
        description: "Primary control produced zero DOM, network, or state-digest delta.",
    },
    OracleDescriptor {
        id: "tier1.spinner_timeout",
        tier: OracleTier::Tier1HardFault,
        description: "Loading indicator persisted past 10 seconds.",
    },
    OracleDescriptor {
        id: "tier1.axe_critical",
        tier: OracleTier::Tier1HardFault,
        description: "Critical axe-core accessibility violation facet attached.",
    },
];

/// Fault emitted when an untrusted Tier-2 predicate or contract facet is malformed.
///
/// Fault isolation prevents broken user rules from aborting Tier-1 hard-fault checks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OracleFault {
    pub oracle_id: String,
    pub reason: String,
}

/// Combined outcome of isolated Tier-1, Tier-2, and Tier-3 evaluation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OracleEvalReport {
    pub findings: Vec<OracleFinding>,
    pub faults: Vec<OracleFault>,
}

/// Declarative Tier-2 contract predicate derived from Tier-A product specs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Tier2Predicate {
    DigestEquals {
        oracle_id: String,
        key: String,
        expected: String,
    },
    DigestNotEquals {
        oracle_id: String,
        key: String,
        forbidden: String,
    },
    RoutePrefix {
        oracle_id: String,
        prefix: String,
    },
    AffordancePresent {
        oracle_id: String,
        role: String,
        label_contains: String,
    },
    RequireNoFacet {
        oracle_id: String,
        facet: FacetKind,
    },
    OpenApiResponseContract {
        oracle_id: String,
        endpoint: String,
        #[serde(default)]
        required_fields: Vec<String>,
        #[serde(default)]
        disallowed_statuses: Vec<u16>,
    },
    DifferentialParity {
        oracle_id: String,
        #[serde(default)]
        ignore_keys: Vec<String>,
    },
}

/// Evaluates zero-config Tier-1 hard-fault oracles against raw transition telemetry.
#[must_use]
pub fn evaluate_tier1(capture: &StepCapture) -> Vec<OracleFinding> {
    let mut findings = Vec::new();
    let step_index = capture.step.step_index;
    let tel = &capture.telemetry;

    if let Some(status) = tel.http_statuses.iter().copied().find(|&code| code >= 500) {
        findings.push(OracleFinding {
            oracle_id: "tier1.http_5xx".to_owned(),
            tier: OracleTier::Tier1HardFault,
            blocking: true,
            summary: format!("HTTP {status} returned during step {step_index}."),
            step_index,
        });
    }

    if tel.unexpected_4xx_count > 0 {
        findings.push(OracleFinding {
            oracle_id: "tier1.unexpected_4xx".to_owned(),
            tier: OracleTier::Tier1HardFault,
            blocking: true,
            summary: format!("{} unexpected HTTP 4xx response(s).", tel.unexpected_4xx_count),
            step_index,
        });
    }

    if let Some(first_err) = tel.uncaught_js_errors.first() {
        findings.push(OracleFinding {
            oracle_id: "tier1.uncaught_js_error".to_owned(),
            tier: OracleTier::Tier1HardFault,
            blocking: true,
            summary: format!("Uncaught JS error: {first_err}"),
            step_index,
        });
    }

    let is_interaction = matches!(
        capture.step.action,
        crate::model::StepAction::Click { .. } | crate::model::StepAction::Press { .. }
    );
    if is_interaction && !tel.dom_changed && !tel.network_changed && !tel.digest_changed {
        findings.push(OracleFinding {
            oracle_id: "tier1.dead_control".to_owned(),
            tier: OracleTier::Tier1HardFault,
            blocking: true,
            summary: "Control produced zero DOM, network, or state-digest delta.".to_owned(),
            step_index,
        });
    }

    if tel.spinner_elapsed_ms > MAX_SPINNER_MS {
        findings.push(OracleFinding {
            oracle_id: "tier1.spinner_timeout".to_owned(),
            tier: OracleTier::Tier1HardFault,
            blocking: true,
            summary: format!("Spinner stalled for {} ms.", tel.spinner_elapsed_ms),
            step_index,
        });
    }

    if capture.facet(FacetKind::AxeViolations).is_some() {
        findings.push(OracleFinding {
            oracle_id: "tier1.axe_critical".to_owned(),
            tier: OracleTier::Tier1HardFault,
            blocking: true,
            summary: "Critical axe-core violation facet recorded.".to_owned(),
            step_index,
        });
    }

    findings
}

/// Evaluates declarative Tier-2 predicates and contract facets.
#[must_use]
pub fn evaluate_tier2(capture: &StepCapture, predicates: &[Tier2Predicate]) -> Vec<OracleFinding> {
    let mut findings = Vec::new();
    for predicate in predicates {
        if let Some(finding) = eval_single_predicate(capture, predicate) {
            findings.push(finding);
        }
    }
    findings
}

/// Evaluates Tier-1, Tier-2, and non-blocking Tier-3 advisory notes under `OracleCtx`.
#[must_use]
pub fn evaluate_all(
    _ctx: &OracleCtx<'_>,
    capture: &StepCapture,
    predicates: &[Tier2Predicate],
    advisory_notes: &[String],
) -> Vec<OracleFinding> {
    let mut findings = evaluate_tier1(capture);
    findings.extend(evaluate_tier2(capture, predicates));
    for (idx, note) in advisory_notes.iter().enumerate() {
        findings.push(OracleFinding {
            oracle_id: format!("tier3.advisory_{idx}"),
            tier: OracleTier::Tier3Advisory,
            blocking: false,
            summary: note.clone(),
            step_index: capture.step.step_index,
        });
    }
    findings
}

/// Evaluates Tier-1, raw JSON Tier-2 rules, and Tier-3 advisory notes with fault isolation.
///
/// Always runs Tier-1 hard-fault checks first. Any malformed Tier-2 predicate or invalid
/// contract facet JSON records an `OracleFault` without aborting Tier-1 or sibling rules.
#[must_use]
pub fn evaluate_with_isolation(
    _ctx: &OracleCtx<'_>,
    capture: &StepCapture,
    raw_tier2_rules: &[serde_json::Value],
    advisory_notes: &[String],
) -> OracleEvalReport {
    let mut findings = evaluate_tier1(capture);
    let mut faults = Vec::new();

    for (idx, raw) in raw_tier2_rules.iter().enumerate() {
        let fallback_id = raw
            .get("oracle_id")
            .and_then(serde_json::Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map_or_else(|| format!("tier2.rule_{idx}"), str::to_owned);

        let predicate: Tier2Predicate = match serde_json::from_value(raw.clone()) {
            Ok(parsed) => parsed,
            Err(err) => {
                faults.push(OracleFault {
                    oracle_id: fallback_id,
                    reason: format!("malformed predicate schema: {err}"),
                });
                continue;
            }
        };

        if let Err(reason) = validate_predicate(&predicate) {
            faults.push(OracleFault {
                oracle_id: fallback_id,
                reason,
            });
            continue;
        }

        match eval_single_predicate_isolated(capture, &predicate) {
            Ok(Some(finding)) => findings.push(finding),
            Ok(None) => {}
            Err(reason) => faults.push(OracleFault {
                oracle_id: fallback_id,
                reason,
            }),
        }
    }

    for (idx, note) in advisory_notes.iter().enumerate() {
        findings.push(OracleFinding {
            oracle_id: format!("tier3.advisory_{idx}"),
            tier: OracleTier::Tier3Advisory,
            blocking: false,
            summary: note.clone(),
            step_index: capture.step.step_index,
        });
    }

    OracleEvalReport { findings, faults }
}

fn validate_predicate(predicate: &Tier2Predicate) -> Result<(), String> {
    match predicate {
        Tier2Predicate::DigestEquals { oracle_id, key, .. }
        | Tier2Predicate::DigestNotEquals { oracle_id, key, .. } => {
            require_non_empty(oracle_id, "oracle_id")?;
            require_non_empty(key, "key")
        }
        Tier2Predicate::RoutePrefix { oracle_id, prefix } => {
            require_non_empty(oracle_id, "oracle_id")?;
            require_non_empty(prefix, "prefix")
        }
        Tier2Predicate::AffordancePresent {
            oracle_id, role, ..
        } => {
            require_non_empty(oracle_id, "oracle_id")?;
            require_non_empty(role, "role")
        }
        Tier2Predicate::RequireNoFacet { oracle_id, .. }
        | Tier2Predicate::DifferentialParity { oracle_id, .. } => {
            require_non_empty(oracle_id, "oracle_id")
        }
        Tier2Predicate::OpenApiResponseContract {
            oracle_id,
            endpoint,
            required_fields,
            disallowed_statuses,
        } => {
            require_non_empty(oracle_id, "oracle_id")?;
            require_non_empty(endpoint, "endpoint")?;
            if required_fields.is_empty() && disallowed_statuses.is_empty() {
                return Err(
                    "open_api_response_contract requires required_fields or disallowed_statuses"
                        .to_owned(),
                );
            }
            Ok(())
        }
    }
}

fn require_non_empty(value: &str, field: &str) -> Result<(), String> {
    if value.trim().is_empty() {
        return Err(format!("field `{field}` must not be empty"));
    }
    Ok(())
}

fn eval_single_predicate(capture: &StepCapture, predicate: &Tier2Predicate) -> Option<OracleFinding> {
    eval_single_predicate_isolated(capture, predicate)
        .ok()
        .flatten()
}

fn eval_single_predicate_isolated(
    capture: &StepCapture,
    predicate: &Tier2Predicate,
) -> Result<Option<OracleFinding>, String> {
    let step_index = capture.step.step_index;
    match predicate {
        Tier2Predicate::DigestEquals {
            oracle_id,
            key,
            expected,
        } => Ok(eval_digest_equals(capture, oracle_id, key, expected)),
        Tier2Predicate::DigestNotEquals {
            oracle_id,
            key,
            forbidden,
        } => Ok(eval_digest_not_equals(capture, oracle_id, key, forbidden)),
        Tier2Predicate::RoutePrefix { oracle_id, prefix } => {
            Ok(eval_route_prefix(capture, oracle_id, prefix))
        }
        Tier2Predicate::AffordancePresent {
            oracle_id,
            role,
            label_contains,
        } => Ok(eval_affordance_present(
            capture,
            oracle_id,
            role,
            label_contains,
        )),
        Tier2Predicate::RequireNoFacet { oracle_id, facet } => {
            let Some(_) = capture.facet(*facet) else {
                return Ok(None);
            };
            Ok(Some(OracleFinding {
                oracle_id: oracle_id.clone(),
                tier: OracleTier::Tier2Contract,
                blocking: true,
                summary: format!("Disallowed contract facet `{facet:?}` was recorded."),
                step_index,
            }))
        }
        Tier2Predicate::OpenApiResponseContract {
            oracle_id,
            endpoint,
            required_fields,
            disallowed_statuses,
        } => eval_openapi_contract(
            capture,
            oracle_id,
            endpoint,
            required_fields,
            disallowed_statuses,
        ),
        Tier2Predicate::DifferentialParity {
            oracle_id,
            ignore_keys,
        } => eval_differential_parity(capture, oracle_id, ignore_keys),
    }
}

fn eval_digest_equals(
    capture: &StepCapture,
    oracle_id: &str,
    key: &str,
    expected: &str,
) -> Option<OracleFinding> {
    let actual = capture.post_state.digest.get(key).map(String::as_str);
    if actual == Some(expected) {
        return None;
    }
    Some(OracleFinding {
        oracle_id: oracle_id.to_owned(),
        tier: OracleTier::Tier2Contract,
        blocking: true,
        summary: format!(
            "Digest key `{key}` expected `{expected}`, got `{}`.",
            actual.unwrap_or("<missing>")
        ),
        step_index: capture.step.step_index,
    })
}

fn eval_digest_not_equals(
    capture: &StepCapture,
    oracle_id: &str,
    key: &str,
    forbidden: &str,
) -> Option<OracleFinding> {
    let actual = capture.post_state.digest.get(key).map(String::as_str);
    if actual != Some(forbidden) {
        return None;
    }
    Some(OracleFinding {
        oracle_id: oracle_id.to_owned(),
        tier: OracleTier::Tier2Contract,
        blocking: true,
        summary: format!("Digest key `{key}` entered forbidden state `{forbidden}`."),
        step_index: capture.step.step_index,
    })
}

fn eval_route_prefix(
    capture: &StepCapture,
    oracle_id: &str,
    prefix: &str,
) -> Option<OracleFinding> {
    if capture.post_state.normalized_route.starts_with(prefix) {
        return None;
    }
    Some(OracleFinding {
        oracle_id: oracle_id.to_owned(),
        tier: OracleTier::Tier2Contract,
        blocking: true,
        summary: format!(
            "Route `{}` did not start with `{prefix}`.",
            capture.post_state.normalized_route
        ),
        step_index: capture.step.step_index,
    })
}

fn eval_affordance_present(
    capture: &StepCapture,
    oracle_id: &str,
    role: &str,
    label_contains: &str,
) -> Option<OracleFinding> {
    let found = capture.post_state.affordances.iter().any(|aff| {
        aff.role.eq_ignore_ascii_case(role) && aff.label.contains(label_contains)
    });
    if found {
        return None;
    }
    Some(OracleFinding {
        oracle_id: oracle_id.to_owned(),
        tier: OracleTier::Tier2Contract,
        blocking: true,
        summary: format!("Missing `{role}` affordance containing `{label_contains}`."),
        step_index: capture.step.step_index,
    })
}

fn eval_openapi_contract(
    capture: &StepCapture,
    oracle_id: &str,
    endpoint: &str,
    required_fields: &[String],
    disallowed_statuses: &[u16],
) -> Result<Option<OracleFinding>, String> {
    if let Some(bad) = capture
        .telemetry
        .http_statuses
        .iter()
        .copied()
        .find(|code| disallowed_statuses.contains(code))
    {
        return Ok(Some(OracleFinding {
            oracle_id: oracle_id.to_owned(),
            tier: OracleTier::Tier2Contract,
            blocking: true,
            summary: format!("Endpoint `{endpoint}` returned disallowed HTTP {bad}."),
            step_index: capture.step.step_index,
        }));
    }

    let Some(payload) = capture.facet(FacetKind::OpenApiDrift) else {
        return Ok(None);
    };
    let crate::model::FacetPayload::Json(raw_json) = payload else {
        return Ok(None);
    };
    let parsed: serde_json::Value = serde_json::from_str(raw_json)
        .map_err(|err| format!("invalid open_api_drift facet JSON: {err}"))?;
    let Some(obj) = parsed.as_object() else {
        return Err("open_api_drift facet JSON must be an object".to_owned());
    };
    let missing: Vec<&str> = required_fields
        .iter()
        .map(String::as_str)
        .filter(|field| !obj.contains_key(*field))
        .collect();
    if missing.is_empty() {
        return Ok(None);
    }
    Ok(Some(OracleFinding {
        oracle_id: oracle_id.to_owned(),
        tier: OracleTier::Tier2Contract,
        blocking: true,
        summary: format!(
            "Endpoint `{endpoint}` missing required fields: {}",
            missing.join(", ")
        ),
        step_index: capture.step.step_index,
    }))
}

#[derive(Deserialize)]
struct BaseBranchOutcomePayload {
    route: Option<String>,
    http_status: Option<u16>,
    #[serde(default)]
    digest: std::collections::BTreeMap<String, String>,
}

fn eval_differential_parity(
    capture: &StepCapture,
    oracle_id: &str,
    ignore_keys: &[String],
) -> Result<Option<OracleFinding>, String> {
    let Some(payload) = capture.facet(FacetKind::BaseBranchOutcome) else {
        return Ok(None);
    };
    let crate::model::FacetPayload::Json(raw_json) = payload else {
        return Ok(None);
    };
    let base: BaseBranchOutcomePayload = serde_json::from_str(raw_json)
        .map_err(|err| format!("invalid base_branch_outcome facet JSON: {err}"))?;

    if let Some(base_route) = base.route.as_deref()
        && base_route != capture.post_state.normalized_route
    {
        return Ok(Some(OracleFinding {
            oracle_id: oracle_id.to_owned(),
            tier: OracleTier::Tier2Contract,
            blocking: true,
            summary: format!(
                "Base route `{base_route}` diverged from PR route `{}`.",
                capture.post_state.normalized_route
            ),
            step_index: capture.step.step_index,
        }));
    }

    if let Some(base_status) = base.http_status
        && !capture.telemetry.http_statuses.contains(&base_status)
    {
        return Ok(Some(OracleFinding {
            oracle_id: oracle_id.to_owned(),
            tier: OracleTier::Tier2Contract,
            blocking: true,
            summary: format!(
                "Base HTTP {base_status} not observed in PR statuses {:?}.",
                capture.telemetry.http_statuses
            ),
            step_index: capture.step.step_index,
        }));
    }

    for (key, base_val) in &base.digest {
        if ignore_keys.iter().any(|ignored| ignored == key) {
            continue;
        }
        let pr_val = capture.post_state.digest.get(key);
        if pr_val != Some(base_val) {
            return Ok(Some(OracleFinding {
                oracle_id: oracle_id.to_owned(),
                tier: OracleTier::Tier2Contract,
                blocking: true,
                summary: format!(
                    "Differential digest drift on `{key}`: base `{base_val}`, PR `{}`.",
                    pr_val.map_or("<missing>", String::as_str)
                ),
                step_index: capture.step.step_index,
            }));
        }
    }

    Ok(None)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::model::{
        FacetPayload, NetworkConsoleSummary, RawAffordance, RunIdentity, StepAction, TransitionStep,
    };
    use crate::stg::normalize_and_hash_state;

    fn sample_capture(action: StepAction, telemetry: NetworkConsoleSummary) -> StepCapture {
        let mut digest = BTreeMap::new();
        digest.insert("order_status".to_owned(), "pending".to_owned());
        let post_state = normalize_and_hash_state(
            "/checkout",
            None,
            &[RawAffordance {
                role: "button".to_owned(),
                label: "Confirm Order".to_owned(),
                enabled: true,
                selected_or_checked: None,
                expanded: None,
            }],
            &digest,
        );
        StepCapture {
            step: TransitionStep {
                step_index: 1,
                action,
                expected_route: Some("/checkout".to_owned()),
            },
            post_state,
            telemetry,
            facets: BTreeMap::new(),
        }
    }

    #[test]
    fn tier1_detects_http_5xx_js_error_dead_control_and_spinner_stall() {
        let capture = sample_capture(
            StepAction::Click {
                target: "@e1".to_owned(),
            },
            NetworkConsoleSummary {
                http_statuses: vec![200, 503],
                unexpected_4xx_count: 1,
                uncaught_js_errors: vec!["TypeError: boom".to_owned()],
                console_errors: Vec::new(),
                dom_changed: false,
                network_changed: false,
                digest_changed: false,
                spinner_elapsed_ms: 12_500,
            },
        )
        .with_facet(
            FacetKind::AxeViolations,
            FacetPayload::Json("[]".to_owned()),
        );

        let ids: Vec<String> = evaluate_tier1(&capture)
            .into_iter()
            .map(|f| f.oracle_id)
            .collect();
        assert_eq!(
            ids,
            vec![
                "tier1.http_5xx",
                "tier1.unexpected_4xx",
                "tier1.uncaught_js_error",
                "tier1.dead_control",
                "tier1.spinner_timeout",
                "tier1.axe_critical",
            ]
        );
    }

    #[test]
    fn tier2_and_tier3_distinguish_blocking_vs_advisory() {
        let identity = RunIdentity {
            run_id: "r1".to_owned(),
            base_sha: "base1".to_owned(),
            pr_sha: "pr1".to_owned(),
        };
        let ctx = OracleCtx::new(&identity);
        let capture = sample_capture(
            StepAction::Open {
                url: "/checkout".to_owned(),
            },
            NetworkConsoleSummary {
                http_statuses: vec![200],
                unexpected_4xx_count: 0,
                uncaught_js_errors: Vec::new(),
                console_errors: Vec::new(),
                dom_changed: true,
                network_changed: true,
                digest_changed: false,
                spinner_elapsed_ms: 200,
            },
        )
        .with_facet(
            FacetKind::OpenApiDrift,
            FacetPayload::ArtifactPath("artifacts/drift.json".to_owned()),
        );

        let predicates = vec![
            Tier2Predicate::DigestEquals {
                oracle_id: "tier2.status_paid".to_owned(),
                key: "order_status".to_owned(),
                expected: "paid".to_owned(),
            },
            Tier2Predicate::RequireNoFacet {
                oracle_id: "tier2.openapi_contract".to_owned(),
                facet: FacetKind::OpenApiDrift,
            },
            Tier2Predicate::AffordancePresent {
                oracle_id: "tier2.confirm_present".to_owned(),
                role: "button".to_owned(),
                label_contains: "Confirm".to_owned(),
            },
        ];

        let findings = evaluate_all(
            &ctx,
            &capture,
            &predicates,
            &["Minor button spacing mismatch.".to_owned()],
        );
        assert_eq!(findings.len(), 3);
        assert!(findings[0].blocking);
        assert_eq!(findings[0].tier, OracleTier::Tier2Contract);
        assert!(findings[1].blocking);
        assert_eq!(findings[1].oracle_id, "tier2.openapi_contract");
        assert!(!findings[2].blocking);
        assert_eq!(findings[2].tier, OracleTier::Tier3Advisory);
    }

    #[test]
    fn isolation_records_oracle_fault_without_aborting_tier1_or_valid_tier2() {
        let identity = RunIdentity {
            run_id: "r2".to_owned(),
            base_sha: "b".to_owned(),
            pr_sha: "p".to_owned(),
        };
        let ctx = OracleCtx::new(&identity);
        let capture = sample_capture(
            StepAction::Open {
                url: "/checkout".to_owned(),
            },
            NetworkConsoleSummary {
                http_statuses: vec![500],
                unexpected_4xx_count: 0,
                uncaught_js_errors: Vec::new(),
                console_errors: Vec::new(),
                dom_changed: true,
                network_changed: true,
                digest_changed: false,
                spinner_elapsed_ms: 50,
            },
        );
        let rules = vec![
            serde_json::json!({ "kind": "unknown_kind", "oracle_id": "tier2.bad_rule" }),
            serde_json::json!({
                "kind": "digest_equals",
                "oracle_id": "tier2.valid_fail",
                "key": "order_status",
                "expected": "paid"
            }),
        ];

        let report = evaluate_with_isolation(&ctx, &capture, &rules, &[]);
        assert_eq!(report.faults.len(), 1);
        assert_eq!(report.faults[0].oracle_id, "tier2.bad_rule");
        assert!(report.findings.iter().any(|f| f.oracle_id == "tier1.http_5xx"));
        assert!(report.findings.iter().any(|f| f.oracle_id == "tier2.valid_fail"));
    }

    #[test]
    fn openapi_and_differential_predicates_detect_drift_and_ignore_keys() {
        let identity = RunIdentity {
            run_id: "r3".to_owned(),
            base_sha: "b".to_owned(),
            pr_sha: "p".to_owned(),
        };
        let ctx = OracleCtx::new(&identity);
        let capture = sample_capture(
            StepAction::Open {
                url: "/checkout".to_owned(),
            },
            NetworkConsoleSummary {
                http_statuses: vec![200],
                unexpected_4xx_count: 0,
                uncaught_js_errors: Vec::new(),
                console_errors: Vec::new(),
                dom_changed: true,
                network_changed: true,
                digest_changed: false,
                spinner_elapsed_ms: 50,
            },
        )
        .with_facet(
            FacetKind::OpenApiDrift,
            FacetPayload::Json(r#"{"id":"123"}"#.to_owned()),
        )
        .with_facet(
            FacetKind::BaseBranchOutcome,
            FacetPayload::Json(
                r#"{"route":"/checkout","http_status":200,"digest":{"order_status":"paid","trace_id":"old"}}"#
                    .to_owned(),
            ),
        );

        let rules = vec![
            serde_json::json!({
                "kind": "open_api_response_contract",
                "oracle_id": "tier2.checkout_schema",
                "endpoint": "/api/checkout",
                "required_fields": ["id", "total"],
                "disallowed_statuses": [500]
            }),
            serde_json::json!({
                "kind": "differential_parity",
                "oracle_id": "tier2.parity_status",
                "ignore_keys": ["trace_id"]
            }),
        ];

        let report = evaluate_with_isolation(&ctx, &capture, &rules, &[]);
        assert_eq!(report.faults, [] as [OracleFault; 0]);
        assert_eq!(report.findings.len(), 2);
        assert!(report.findings[0].summary.contains("total"));
        assert!(report.findings[1].summary.contains("order_status"));
    }
}
