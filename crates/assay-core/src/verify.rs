//! Clean-room `3/3` Drone verdict rules, bounded path shrinking, and anti-masking checks.

use serde::{Deserialize, Serialize};

use crate::model::{ConfirmedVerdict, DroneCtx, TransitionStep, UnverifiedLead};

/// Hard probe ceiling for bounded greedy path shrinking in CI.
pub const MAX_SHRINK_PROBES: usize = 16;

/// Outcome of one isolated clean-room Drone replay attempt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ReplayOutcome {
    Failed { oracle_id: String },
    Passed,
}

/// Disposition produced after running the mandatory `3/3` Drone replay gate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "disposition", rename_all = "snake_case")]
pub enum DroneDisposition {
    Confirmed(ConfirmedVerdict),
    FlakySuspect {
        lead_id: String,
        failures: u8,
        total: u8,
    },
    Discarded {
        lead_id: String,
    },
}

/// Evaluates three consecutive clean-room replay outcomes.
///
/// Only `3/3` failures matching `lead.oracle_id` produce a `ConfirmedVerdict`.
/// Partial failures (`1/3`, `2/3`) or mismatched oracle IDs yield `FlakySuspect`.
/// Zero failures auto-discard the lead.
#[must_use]
pub fn evaluate_drone_replays(
    ctx: &DroneCtx<'_>,
    lead: &UnverifiedLead,
    outcomes: &[ReplayOutcome; 3],
    shrunk_steps: Vec<TransitionStep>,
) -> DroneDisposition {
    let mut failure_count: u8 = 0;
    let mut matching_count: u8 = 0;

    for outcome in outcomes {
        if let ReplayOutcome::Failed { oracle_id } = outcome {
            failure_count += 1;
            if oracle_id == &lead.oracle_id {
                matching_count += 1;
            }
        }
    }

    if failure_count == 0 {
        return DroneDisposition::Discarded {
            lead_id: lead.lead_id.clone(),
        };
    }

    if matching_count == 3 {
        let identity = ctx.identity();
        return DroneDisposition::Confirmed(ConfirmedVerdict::new_confirmed(
            lead.lead_id.clone(),
            lead.oracle_id.clone(),
            shrunk_steps,
            3,
            3,
            identity.base_sha.clone(),
            identity.pr_sha.clone(),
            lead.ledger_seq,
        ));
    }

    DroneDisposition::FlakySuspect {
        lead_id: lead.lead_id.clone(),
        failures: failure_count,
        total: 3,
    }
}

/// Pure 1-minimal greedy path shrinker capped at `min(2 * L, 16)` clean-room probes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathShrinker {
    best: Vec<TransitionStep>,
    cursor: usize,
    probes_used: usize,
    max_probes: usize,
    in_flight: Option<(usize, Vec<TransitionStep>)>,
}

impl PathShrinker {
    /// Initializes a shrinker for a confirmed failing transition sequence.
    #[must_use]
    pub fn new(steps: Vec<TransitionStep>) -> Self {
        let max_probes = steps.len().saturating_mul(2).min(MAX_SHRINK_PROBES);
        Self {
            best: steps,
            cursor: 0,
            probes_used: 0,
            max_probes,
            in_flight: None,
        }
    }

    /// Generates the next candidate subsequence by removing one step at `cursor`.
    ///
    /// Time complexity: `O(L)` worst-case time and `O(L)` auxiliary space per probe,
    /// where `L` is the current best path length.
    pub fn next_candidate(&mut self) -> Option<Vec<TransitionStep>> {
        if self.in_flight.is_some() || self.probes_used >= self.max_probes {
            return None;
        }
        if self.best.len() <= 1 || self.cursor >= self.best.len() {
            return None;
        }
        let mut candidate = Vec::with_capacity(self.best.len() - 1);
        for (idx, step) in self.best.iter().enumerate() {
            if idx != self.cursor {
                candidate.push(step.clone());
            }
        }
        let remove_idx = self.cursor;
        self.probes_used += 1;
        self.in_flight = Some((remove_idx, candidate.clone()));
        Some(candidate)
    }

    /// Records whether the latest candidate still reproduced the target failure.
    pub fn record_result(&mut self, reproduced_failure: bool) {
        let Some((remove_idx, candidate)) = self.in_flight.take() else {
            return;
        };
        if reproduced_failure {
            self.best = candidate;
            self.cursor = remove_idx.min(self.best.len());
            return;
        }
        self.cursor = remove_idx + 1;
    }

    /// Returns the shortest confirmed failing sequence found so far.
    #[must_use]
    pub fn best_path(&self) -> &[TransitionStep] {
        &self.best
    }

    #[must_use]
    pub const fn probes_used(&self) -> usize {
        self.probes_used
    }

    #[must_use]
    pub const fn max_probes(&self) -> usize {
        self.max_probes
    }
}

/// Violation detected by the deterministic anti-masking diff checker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AntiMaskingViolation {
    pub file_path: String,
    pub reason: String,
}

const SKIP_MARKERS: &[&str] = &[
    ".skip(",
    ".fixme(",
    "test.skip",
    "it.skip",
    "describe.skip",
    "xit(",
    "xtest(",
    "@pytest.mark.skip",
];

struct DiffScanState {
    prev_old_file: Option<String>,
    current_file: Option<String>,
    in_hunk: bool,
    old_in_block_comment: bool,
    new_in_block_comment: bool,
    removed_assertions: usize,
    added_assertions: usize,
    violations: Vec<AntiMaskingViolation>,
}

impl DiffScanState {
    const fn new() -> Self {
        Self {
            prev_old_file: None,
            current_file: None,
            in_hunk: false,
            old_in_block_comment: false,
            new_in_block_comment: false,
            removed_assertions: 0,
            added_assertions: 0,
            violations: Vec::new(),
        }
    }

    fn reset_hunk(&mut self) {
        flush_hunk(
            self.current_file.as_deref(),
            self.removed_assertions,
            self.added_assertions,
            &mut self.violations,
        );
        self.removed_assertions = 0;
        self.added_assertions = 0;
        self.old_in_block_comment = false;
        self.new_in_block_comment = false;
    }

    fn handle_header(&mut self, line: &str) -> bool {
        if line.starts_with("diff --git ") {
            self.reset_hunk();
            self.current_file = None;
            self.prev_old_file = None;
            self.in_hunk = false;
            return true;
        }
        if line.starts_with("@@ ") {
            self.reset_hunk();
            self.in_hunk = true;
            return true;
        }
        if self.in_hunk {
            return false;
        }
        if let Some(rest) = line.strip_prefix("--- a/") {
            self.reset_hunk();
            self.current_file = None;
            self.prev_old_file = Some(rest.trim().to_owned());
            return true;
        }
        if line.starts_with("--- ") {
            self.reset_hunk();
            self.current_file = None;
            self.prev_old_file = None;
            return true;
        }
        if line.trim() == "+++ /dev/null" {
            self.reset_hunk();
            self.current_file = None;
            if let Some(old_path) = self.prev_old_file.take()
                && is_protected_regression_path(&old_path)
            {
                self.violations.push(AntiMaskingViolation {
                    file_path: old_path,
                    reason: "Deleted protected regression test file.".to_owned(),
                });
            }
            return true;
        }
        if let Some(rest) = line.strip_prefix("+++ b/") {
            self.reset_hunk();
            self.prev_old_file = None;
            self.current_file = Some(rest.trim().to_owned());
            return true;
        }
        false
    }
}

/// Rejects diffs under `tests/regression/` that delete protected test files,
/// insert skip/fixme markers, comment out assertions, or cause net assertion
/// deletions within a hunk.
///
/// # Errors
///
/// Returns `Err(violations)` listing every prohibited edit found under `tests/regression/`.
pub fn check_regression_diff_anti_masking(diff_text: &str) -> Result<(), Vec<AntiMaskingViolation>> {
    let mut state = DiffScanState::new();

    for line in diff_text.lines() {
        if state.handle_header(line) {
            continue;
        }
        let Some(file_path) = state.current_file.clone() else {
            continue;
        };
        if !is_protected_regression_path(&file_path) {
            continue;
        }
        inspect_regression_line(&file_path, line, &mut state);
    }

    state.reset_hunk();
    if state.violations.is_empty() {
        return Ok(());
    }
    Err(state.violations)
}

fn is_protected_regression_path(path: &str) -> bool {
    let normalized = path.replace('\\', "/");
    normalized.starts_with("tests/regression/") || normalized.contains("/tests/regression/")
}

fn inspect_regression_line(file_path: &str, line: &str, state: &mut DiffScanState) {
    if let Some(added) = line.strip_prefix('+') {
        let seg = split_code_and_comments(state.new_in_block_comment, added);
        state.new_in_block_comment = seg.in_block_comment;
        if contains_skip_marker(&seg.code) {
            state.violations.push(AntiMaskingViolation {
                file_path: file_path.to_owned(),
                reason: format!("Inserted skip/fixme marker: {}", added.trim()),
            });
        }
        if is_assertion_line(&seg.comment) {
            state.violations.push(AntiMaskingViolation {
                file_path: file_path.to_owned(),
                reason: format!("Commented-out assertion: {}", added.trim()),
            });
        }
        if is_assertion_line(&seg.code) {
            state.added_assertions += 1;
        }
        return;
    }

    if let Some(removed) = line.strip_prefix('-') {
        let seg = split_code_and_comments(state.old_in_block_comment, removed);
        state.old_in_block_comment = seg.in_block_comment;
        if is_assertion_line(&seg.code) {
            state.removed_assertions += 1;
        }
        return;
    }

    if let Some(ctx) = line.strip_prefix(' ') {
        let old_seg = split_code_and_comments(state.old_in_block_comment, ctx);
        let new_seg = split_code_and_comments(state.new_in_block_comment, ctx);
        state.old_in_block_comment = old_seg.in_block_comment;
        state.new_in_block_comment = new_seg.in_block_comment;
        if is_assertion_line(&old_seg.code) && !is_assertion_line(&new_seg.code) {
            state.removed_assertions += 1;
            if is_assertion_line(&new_seg.comment) {
                state.violations.push(AntiMaskingViolation {
                    file_path: file_path.to_owned(),
                    reason: format!("Commented-out assertion: {}", ctx.trim()),
                });
            }
        }
    }
}

struct LineSegments {
    code: String,
    comment: String,
    in_block_comment: bool,
}

fn split_code_and_comments(mut in_block: bool, line: &str) -> LineSegments {
    let mut code = String::new();
    let mut comment = String::new();
    let bytes = line.as_bytes();
    let mut idx = 0usize;
    let mut local_star_comment = false;
    let mut quote: Option<u8> = None;

    if !in_block {
        let trimmed = line.trim_start();
        if trimmed.starts_with('*') && !trimmed.starts_with("*/") {
            local_star_comment = true;
            idx = line.len() - trimmed.len() + 1;
        }
    }

    while idx < bytes.len() {
        if in_block || local_star_comment {
            if bytes[idx] == b'*' && bytes.get(idx + 1) == Some(&b'/') {
                in_block = false;
                local_star_comment = false;
                push_sep(&mut code);
                push_sep(&mut comment);
                idx += 2;
                continue;
            }
            idx = push_next_char(&mut comment, line, idx);
            continue;
        }

        if let Some(q) = quote {
            let b = bytes[idx];
            idx = push_next_char(&mut code, line, idx);
            if b == b'\\' && idx < bytes.len() {
                idx = push_next_char(&mut code, line, idx);
            } else if b == q {
                quote = None;
            }
            continue;
        }

        if bytes[idx] == b'/' && bytes.get(idx + 1) == Some(&b'/') {
            append_tail_comment(&mut comment, &line[idx + 2..]);
            break;
        }
        if bytes[idx] == b'#' && (idx == 0 || bytes[idx - 1].is_ascii_whitespace()) {
            append_tail_comment(&mut comment, &line[idx + 1..]);
            break;
        }
        if bytes[idx] == b'/' && bytes.get(idx + 1) == Some(&b'*') {
            in_block = true;
            push_sep(&mut code);
            push_sep(&mut comment);
            idx += 2;
            continue;
        }
        if bytes[idx] == b'*' && bytes.get(idx + 1) == Some(&b'/') && code.trim().is_empty() {
            idx += 2;
            continue;
        }
        let b = bytes[idx];
        if b == b'\'' || b == b'"' || b == b'`' {
            quote = Some(b);
        }
        idx = push_next_char(&mut code, line, idx);
    }

    LineSegments {
        code,
        comment,
        in_block_comment: in_block,
    }
}

fn push_sep(buf: &mut String) {
    if !buf.is_empty() && !buf.ends_with(' ') {
        buf.push(' ');
    }
}

fn append_tail_comment(comment: &mut String, tail: &str) {
    push_sep(comment);
    comment.push_str(tail);
}

fn push_next_char(buf: &mut String, line: &str, idx: usize) -> usize {
    if let Some(ch) = line[idx..].chars().next() {
        buf.push(ch);
        idx + ch.len_utf8()
    } else {
        line.len()
    }
}

/// Scans a source file under `tests/regression/` for prohibited skip/fixme markers,
/// including whitespace-split `test\n.skip(` calls.
#[must_use]
pub fn check_regression_source_markers(
    file_path: &str,
    source: &str,
) -> Vec<AntiMaskingViolation> {
    if !is_protected_regression_path(file_path) {
        return Vec::new();
    }
    let mut violations = Vec::new();
    for (idx, line) in source.lines().enumerate() {
        if contains_skip_marker(line) {
            violations.push(AntiMaskingViolation {
                file_path: file_path.to_owned(),
                reason: format!("Line {}: prohibited skip/fixme marker `{}`", idx + 1, line.trim()),
            });
        }
    }
    if violations.is_empty() {
        let compact: String = source.chars().filter(|c| !c.is_whitespace()).collect();
        if SKIP_MARKERS.iter().any(|marker| compact.contains(marker)) {
            violations.push(AntiMaskingViolation {
                file_path: file_path.to_owned(),
                reason: "Whitespace-split skip/fixme marker detected.".to_owned(),
            });
        }
    }
    violations
}

fn flush_hunk(
    current_file: Option<&str>,
    removed_assertions: usize,
    added_assertions: usize,
    violations: &mut Vec<AntiMaskingViolation>,
) {
    let Some(file_path) = current_file else {
        return;
    };
    if is_protected_regression_path(file_path) && removed_assertions > added_assertions {
        violations.push(AntiMaskingViolation {
            file_path: file_path.to_owned(),
            reason: format!(
                "Net assertion deletion in hunk ({removed_assertions} removed, {added_assertions} added)."
            ),
        });
    }
}

fn contains_skip_marker(line: &str) -> bool {
    SKIP_MARKERS.iter().any(|marker| line.contains(marker))
}

fn is_assertion_line(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.contains("expect(")
        || trimmed.starts_with("assert")
        || trimmed.contains(" assert ")
        || trimmed.contains("assert(")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ExplorerCtx, RunIdentity, StepAction};

    fn steps(count: u32) -> Vec<TransitionStep> {
        (0..count)
            .map(|idx| TransitionStep {
                step_index: idx,
                action: StepAction::Click {
                    target: format!("@e{idx}"),
                },
                expected_route: None,
            })
            .collect()
    }

    fn lead(step_list: Vec<TransitionStep>) -> UnverifiedLead {
        let identity = RunIdentity {
            run_id: "r1".to_owned(),
            base_sha: "abc".to_owned(),
            pr_sha: "def".to_owned(),
        };
        ExplorerCtx::new(&identity).record_lead(
            "lead-001",
            "tier2.total_mismatch",
            7,
            "artifacts/lead-001.json",
            step_list,
        )
    }

    #[test]
    fn drone_requires_three_matching_failures() {
        let identity = RunIdentity {
            run_id: "r1".to_owned(),
            base_sha: "abc".to_owned(),
            pr_sha: "def".to_owned(),
        };
        let drone = DroneCtx::new(&identity);
        let sample = lead(steps(2));

        let confirmed = evaluate_drone_replays(
            &drone,
            &sample,
            &[
                ReplayOutcome::Failed {
                    oracle_id: "tier2.total_mismatch".to_owned(),
                },
                ReplayOutcome::Failed {
                    oracle_id: "tier2.total_mismatch".to_owned(),
                },
                ReplayOutcome::Failed {
                    oracle_id: "tier2.total_mismatch".to_owned(),
                },
            ],
            steps(1),
        );
        assert!(matches!(confirmed, DroneDisposition::Confirmed(_)));

        let flaky = evaluate_drone_replays(
            &drone,
            &sample,
            &[
                ReplayOutcome::Failed {
                    oracle_id: "tier2.total_mismatch".to_owned(),
                },
                ReplayOutcome::Passed,
                ReplayOutcome::Failed {
                    oracle_id: "tier2.total_mismatch".to_owned(),
                },
            ],
            steps(2),
        );
        assert_eq!(
            flaky,
            DroneDisposition::FlakySuspect {
                lead_id: "lead-001".to_owned(),
                failures: 2,
                total: 3,
            }
        );

        let mismatched = evaluate_drone_replays(
            &drone,
            &sample,
            &[
                ReplayOutcome::Failed {
                    oracle_id: "tier2.total_mismatch".to_owned(),
                },
                ReplayOutcome::Failed {
                    oracle_id: "tier1.http_5xx".to_owned(),
                },
                ReplayOutcome::Failed {
                    oracle_id: "tier2.total_mismatch".to_owned(),
                },
            ],
            steps(2),
        );
        assert!(matches!(mismatched, DroneDisposition::FlakySuspect { .. }));

        let discarded = evaluate_drone_replays(
            &drone,
            &sample,
            &[
                ReplayOutcome::Passed,
                ReplayOutcome::Passed,
                ReplayOutcome::Passed,
            ],
            steps(2),
        );
        assert_eq!(
            discarded,
            DroneDisposition::Discarded {
                lead_id: "lead-001".to_owned(),
            }
        );
    }

    #[test]
    fn shrinker_reduces_path_and_respects_probe_cap() {
        let mut shrinker = PathShrinker::new(steps(12));
        assert_eq!(shrinker.max_probes(), MAX_SHRINK_PROBES);

        while let Some(candidate) = shrinker.next_candidate() {
            let has_three = candidate.iter().any(|s| s.step_index == 3);
            let has_ten = candidate.iter().any(|s| s.step_index == 10);
            shrinker.record_result(has_three && has_ten);
        }

        assert!(shrinker.probes_used() <= MAX_SHRINK_PROBES);
        let best_indices: Vec<u32> = shrinker.best_path().iter().map(|s| s.step_index).collect();
        assert_eq!(best_indices, vec![3, 10]);
    }

    #[test]
    fn anti_masking_blocks_skips_and_assertion_deletions_only_in_regression_dir() {
        let bad_diff = "\
diff --git a/tests/regression/checkout.spec.ts b/tests/regression/checkout.spec.ts
--- a/tests/regression/checkout.spec.ts
+++ b/tests/regression/checkout.spec.ts
@@ -10,3 +10,2 @@
-  expect(total).toBe(100);
+  test.skip('flaky', async () => {});
";
        let err = check_regression_diff_anti_masking(bad_diff);
        assert!(err.is_err());
        if let Err(violations) = err {
            assert_eq!(violations.len(), 2);
        }

        let generated_diff = "\
diff --git a/tests/generated/scratch.spec.ts b/tests/generated/scratch.spec.ts
--- a/tests/generated/scratch.spec.ts
+++ b/tests/generated/scratch.spec.ts
@@ -1,1 +1,1 @@
-  expect(old).toBe(1);
+  test.skip('temp', async () => {});
";
        assert!(check_regression_diff_anti_masking(generated_diff).is_ok());
    }

    #[test]
    fn source_marker_and_commented_assertion_checks_catch_evasions() {
        let split_skip = "test\n  .skip('later', async () => {});\n";
        let found = check_regression_source_markers("tests/regression/pay.spec.ts", split_skip);
        assert_eq!(found.len(), 1);
        assert_eq!(
            check_regression_source_markers("tests/generated/pay.spec.ts", split_skip),
            [] as [AntiMaskingViolation; 0]
        );

        let commented_diff = "\
diff --git a/tests/regression/pay.spec.ts b/tests/regression/pay.spec.ts
--- a/tests/regression/pay.spec.ts
+++ b/tests/regression/pay.spec.ts
@@ -4,1 +4,1 @@
-  expect(total).toBe(100);
+  // expect(total).toBe(100);
";
        let err = check_regression_diff_anti_masking(commented_diff);
        assert!(matches!(err, Err(v) if v.len() == 2));
    }

    #[test]
    fn anti_masking_blocks_whole_file_deletion_in_regression_dir() {
        let deleted_regression = "\
diff --git a/tests/regression/checkout.spec.ts b/tests/regression/checkout.spec.ts
deleted file mode 100644
index 1234567..0000000
--- a/tests/regression/checkout.spec.ts
+++ /dev/null
@@ -1,3 +0,0 @@
-import { test, expect } from '@playwright/test';
-test('keeps total', async () => {
-  expect(1).toBe(1);
";
        let err = check_regression_diff_anti_masking(deleted_regression);
        assert!(matches!(
            err,
            Err(ref v)
                if v.len() == 1
                    && v[0].file_path == "tests/regression/checkout.spec.ts"
                    && v[0].reason.contains("Deleted protected regression")
        ));

        let deleted_generated = "\
diff --git a/tests/generated/scratch.spec.ts b/tests/generated/scratch.spec.ts
deleted file mode 100644
--- a/tests/generated/scratch.spec.ts
+++ /dev/null
@@ -1,1 +0,0 @@
-expect(1).toBe(1);
";
        assert!(check_regression_diff_anti_masking(deleted_generated).is_ok());
    }

    #[test]
    fn anti_masking_blocks_block_commented_assertions() {
        let inline_block = "\
diff --git a/tests/regression/pay.spec.ts b/tests/regression/pay.spec.ts
--- a/tests/regression/pay.spec.ts
+++ b/tests/regression/pay.spec.ts
@@ -4,1 +4,1 @@
-  expect(total).toBe(100);
+  /* expect(total).toBe(100); */
";
        let err = check_regression_diff_anti_masking(inline_block);
        assert!(matches!(
            err,
            Err(ref v)
                if v.iter().any(|x| x.reason.contains("Commented-out assertion"))
                    && v.iter().any(|x| x.reason.contains("Net assertion deletion"))
        ));

        let starred_line = "\
diff --git a/tests/regression/pay.spec.ts b/tests/regression/pay.spec.ts
--- a/tests/regression/pay.spec.ts
+++ b/tests/regression/pay.spec.ts
@@ -4,1 +4,1 @@
-  expect(total).toBe(100);
+   * expect(total).toBe(100);
";
        let err = check_regression_diff_anti_masking(starred_line);
        assert!(matches!(
            err,
            Err(ref v)
                if v.iter().any(|x| x.reason.contains("Commented-out assertion"))
                    && v.iter().any(|x| x.reason.contains("Net assertion deletion"))
        ));

        let multiline_block = "\
diff --git a/tests/regression/pay.spec.ts b/tests/regression/pay.spec.ts
--- a/tests/regression/pay.spec.ts
+++ b/tests/regression/pay.spec.ts
@@ -4,1 +4,3 @@
-  expect(total).toBe(100);
+  /*
+  expect(total).toBe(100);
+  */
";
        let err = check_regression_diff_anti_masking(multiline_block);
        assert!(matches!(
            err,
            Err(ref v)
                if v.iter().any(|x| x.reason.contains("Commented-out assertion"))
                    && v.iter().any(|x| x.reason.contains("Net assertion deletion"))
        ));
    }

    #[test]
    fn anti_masking_blocks_context_line_block_wrap_and_inline_prefixes() {
        let context_wrap = "\
diff --git a/tests/regression/pay.spec.ts b/tests/regression/pay.spec.ts
--- a/tests/regression/pay.spec.ts
+++ b/tests/regression/pay.spec.ts
@@ -4,1 +4,3 @@
+  /*
   expect(total).toBe(100);
+  */
";
        let err = check_regression_diff_anti_masking(context_wrap);
        assert!(matches!(
            err,
            Err(ref v)
                if v.iter().any(|x| x.reason.contains("Commented-out assertion"))
                    && v.iter().any(|x| x.reason.contains("Net assertion deletion"))
        ));

        let pre_existing_block = "\
diff --git a/tests/regression/pay.spec.ts b/tests/regression/pay.spec.ts
--- a/tests/regression/pay.spec.ts
+++ b/tests/regression/pay.spec.ts
@@ -4,3 +4,4 @@
   /*
   expect(old).toBe(1);
   */
+  expect(newVal).toBe(2);
";
        assert!(check_regression_diff_anti_masking(pre_existing_block).is_ok());

        for replacement in [
            "+  ; /* expect(total).toBe(100); */",
            "+  ; // expect(total).toBe(100);",
            "+  ; # assert total == 100",
        ] {
            let diff = format!(
                "\
diff --git a/tests/regression/pay.spec.ts b/tests/regression/pay.spec.ts
--- a/tests/regression/pay.spec.ts
+++ b/tests/regression/pay.spec.ts
@@ -4,1 +4,1 @@
-  expect(total).toBe(100);
{replacement}
"
            );
            let res = check_regression_diff_anti_masking(&diff);
            assert!(
                matches!(
                    res,
                    Err(ref v)
                        if v.iter().any(|x| x.reason.contains("Commented-out assertion"))
                            && v.iter().any(|x| x.reason.contains("Net assertion deletion"))
                ),
                "expected rejection for {replacement}, got {res:?}"
            );
        }
    }

    #[test]
    fn anti_masking_preserves_live_assertions_beside_comments_and_hunk_dashes() {
        let inline_note = "\
diff --git a/tests/regression/pay.spec.ts b/tests/regression/pay.spec.ts
--- a/tests/regression/pay.spec.ts
+++ b/tests/regression/pay.spec.ts
@@ -4,1 +4,1 @@
-  expect(total).toBe(100);
+  /* note */ expect(total).toBe(100);
";
        assert!(check_regression_diff_anti_masking(inline_note).is_ok());

        let closing_block_note = "\
diff --git a/tests/regression/pay.spec.ts b/tests/regression/pay.spec.ts
--- a/tests/regression/pay.spec.ts
+++ b/tests/regression/pay.spec.ts
@@ -4,1 +4,2 @@
-  expect(total).toBe(100);
+  /* note
+   */ expect(total).toBe(100);
";
        assert!(check_regression_diff_anti_masking(closing_block_note).is_ok());

        let removed_noted_assertion = "\
diff --git a/tests/regression/pay.spec.ts b/tests/regression/pay.spec.ts
--- a/tests/regression/pay.spec.ts
+++ b/tests/regression/pay.spec.ts
@@ -4,1 +4,0 @@
-  /* note */ expect(total).toBe(100);
";
        assert!(matches!(
            check_regression_diff_anti_masking(removed_noted_assertion),
            Err(ref v) if v.len() == 1 && v[0].reason.contains("Net assertion deletion")
        ));

        let removed_dash_line = "\
diff --git a/tests/regression/pay.spec.ts b/tests/regression/pay.spec.ts
--- a/tests/regression/pay.spec.ts
+++ b/tests/regression/pay.spec.ts
@@ -4,2 +4,0 @@
--- sql comment
-  expect(total).toBe(100);
";
        assert!(matches!(
            check_regression_diff_anti_masking(removed_dash_line),
            Err(ref v) if v.len() == 1 && v[0].reason.contains("Net assertion deletion")
        ));

        let string_with_slashes_and_hash = "\
diff --git a/tests/regression/pay.spec.ts b/tests/regression/pay.spec.ts
--- a/tests/regression/pay.spec.ts
+++ b/tests/regression/pay.spec.ts
@@ -4,1 +4,1 @@
-  expect(total).toBe(100);
+  expect(page.locator('#pay')).toHaveURL('https://example.com');
";
        assert!(check_regression_diff_anti_masking(string_with_slashes_and_hash).is_ok());
    }
}
