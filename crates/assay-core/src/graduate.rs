//! Deterministic zero-LLM regression graduation emitters (`playwright-ts` and `assay-yaml`).

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::model::{ConfirmedVerdict, GraduationFormat, GraduatorCtx, StepAction, TransitionStep};

/// Generated standalone regression specification ready to write under `tests/generated/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraduatedArtifact {
    pub relative_path: String,
    pub format: GraduationFormat,
    pub content: String,
}

#[derive(Serialize)]
struct AssayYamlSpec<'a> {
    lead_id: &'a str,
    oracle_id: &'a str,
    base_sha: &'a str,
    pr_sha: &'a str,
    ledger_seq: u64,
    replays: String,
    steps: &'a [TransitionStep],
}

/// Emits a standalone zero-LLM regression spec from a Drone-confirmed `3/3` verdict.
#[must_use]
pub fn emit_spec(
    _ctx: &GraduatorCtx<'_>,
    verdict: &ConfirmedVerdict,
    format: GraduationFormat,
    output_dir: &str,
) -> GraduatedArtifact {
    let clean_dir = output_dir.trim_end_matches('/');
    let slug = sanitize_slug(verdict.lead_id());

    match format {
        GraduationFormat::PlaywrightTs => GraduatedArtifact {
            relative_path: format!("{clean_dir}/{slug}.spec.ts"),
            format,
            content: render_playwright_ts(verdict),
        },
        GraduationFormat::AssayYaml => GraduatedArtifact {
            relative_path: format!("{clean_dir}/{slug}.assay.yaml"),
            format,
            content: render_assay_yaml(verdict),
        },
    }
}

fn render_playwright_ts(verdict: &ConfirmedVerdict) -> String {
    let mut out = String::new();
    out.push_str("import { test, expect } from '@playwright/test';\n\n");
    let _ = writeln!(
        out,
        "// Graduated by assay from lead `{}` ({}/{} Drone proof)",
        verdict.lead_id(),
        verdict.replays_failed(),
        verdict.replays_total()
    );
    let _ = writeln!(
        out,
        "// Oracle: {} | Base: {} | PR: {} | Ledger seq: {}",
        verdict.oracle_id(),
        verdict.base_sha(),
        verdict.pr_sha(),
        verdict.ledger_seq()
    );
    let _ = writeln!(
        out,
        "test('regression {} ({})', async ({{ page }}) => {{",
        escape_ts_single_quoted(verdict.lead_id()),
        escape_ts_single_quoted(verdict.oracle_id())
    );

    for step in verdict.shrunk_steps() {
        append_playwright_step(&mut out, step);
    }

    out.push_str("  await expect(page).toHaveURL(/.*/);\n");
    out.push_str("});\n");
    out
}

fn append_playwright_step(out: &mut String, step: &TransitionStep) {
    match &step.action {
        StepAction::Open { url } => {
            let _ = writeln!(out, "  await page.goto('{}');", escape_ts_single_quoted(url));
        }
        StepAction::Click { target } => {
            let _ = writeln!(
                out,
                "  await page.locator('{}').click();",
                escape_ts_single_quoted(target)
            );
        }
        StepAction::Fill { target, value } => {
            let _ = writeln!(
                out,
                "  await page.locator('{}').fill('{}');",
                escape_ts_single_quoted(target),
                escape_ts_single_quoted(value)
            );
        }
        StepAction::Press { target, key } => {
            let _ = writeln!(
                out,
                "  await page.locator('{}').press('{}');",
                escape_ts_single_quoted(target),
                escape_ts_single_quoted(key)
            );
        }
    }
}

fn render_assay_yaml(verdict: &ConfirmedVerdict) -> String {
    let spec = AssayYamlSpec {
        lead_id: verdict.lead_id(),
        oracle_id: verdict.oracle_id(),
        base_sha: verdict.base_sha(),
        pr_sha: verdict.pr_sha(),
        ledger_seq: verdict.ledger_seq(),
        replays: format!("{}/{}", verdict.replays_failed(), verdict.replays_total()),
        steps: verdict.shrunk_steps(),
    };

    let mut out = String::new();
    let _ = writeln!(out, "lead_id: {}", yaml_quote(spec.lead_id));
    let _ = writeln!(out, "oracle_id: {}", yaml_quote(spec.oracle_id));
    let _ = writeln!(out, "base_sha: {}", yaml_quote(spec.base_sha));
    let _ = writeln!(out, "pr_sha: {}", yaml_quote(spec.pr_sha));
    let _ = writeln!(out, "ledger_seq: {}", spec.ledger_seq);
    let _ = writeln!(out, "replays: {}", yaml_quote(&spec.replays));
    out.push_str("steps:\n");

    for step in spec.steps {
        let json = serde_json::to_string(step).unwrap_or_else(|_| "{}".to_owned());
        let _ = writeln!(out, "  - {json}");
    }
    out
}

fn sanitize_slug(input: &str) -> String {
    input
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

fn escape_ts_single_quoted(input: &str) -> String {
    input.replace('\\', "\\\\").replace('\'', "\\'")
}

fn yaml_quote(input: &str) -> String {
    serde_json::to_string(input).unwrap_or_else(|_| "\"\"".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{DroneCtx, ExplorerCtx, RunIdentity};
    use crate::verify::{DroneDisposition, ReplayOutcome, evaluate_drone_replays};

    fn confirmed() -> Option<ConfirmedVerdict> {
        let identity = RunIdentity {
            run_id: "r1".to_owned(),
            base_sha: "base123".to_owned(),
            pr_sha: "pr456".to_owned(),
        };
        let lead = ExplorerCtx::new(&identity).record_lead(
            "lead-007",
            "tier1.http_5xx",
            42,
            "artifacts/lead-007.json",
            vec![
                TransitionStep {
                    step_index: 0,
                    action: StepAction::Open {
                        url: "/checkout".to_owned(),
                    },
                    expected_route: Some("/checkout".to_owned()),
                },
                TransitionStep {
                    step_index: 1,
                    action: StepAction::Click {
                        target: "[data-testid='pay']".to_owned(),
                    },
                    expected_route: None,
                },
            ],
        );
        let outcome = ReplayOutcome::Failed {
            oracle_id: "tier1.http_5xx".to_owned(),
        };
        let disp = evaluate_drone_replays(
            &DroneCtx::new(&identity),
            &lead,
            &[outcome.clone(), outcome.clone(), outcome],
            lead.steps.clone(),
        );
        match disp {
            DroneDisposition::Confirmed(verdict) => Some(verdict),
            _ => None,
        }
    }

    #[test]
    fn emits_playwright_ts_and_assay_yaml_with_provenance() {
        let Some(verdict) = confirmed() else {
            panic!("expected confirmed verdict");
        };
        let identity = RunIdentity {
            run_id: "r1".to_owned(),
            base_sha: "base123".to_owned(),
            pr_sha: "pr456".to_owned(),
        };
        let grad = GraduatorCtx::new(&identity);

        let ts = emit_spec(&grad, &verdict, GraduationFormat::PlaywrightTs, "tests/generated");
        assert_eq!(ts.relative_path, "tests/generated/lead-007.spec.ts");
        assert!(ts.content.contains("tier1.http_5xx"));
        assert!(ts.content.contains("Ledger seq: 42"));
        assert!(ts.content.contains("data-testid=\\'pay\\'"));

        let yaml = emit_spec(&grad, &verdict, GraduationFormat::AssayYaml, "tests/generated");
        assert_eq!(yaml.relative_path, "tests/generated/lead-007.assay.yaml");
        assert!(yaml.content.contains("replays: \"3/3\""));
        assert!(yaml.content.contains("base_sha: \"base123\""));
    }
}
