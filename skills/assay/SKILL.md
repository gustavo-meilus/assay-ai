---
name: assay
description: Router skill for assay v0.1 Grey-Box Neuro-Symbolic QA workflows using disk-backed CLI commands (zero MCP).
---

# `assay` Router

Use `assay` strictly through its non-interactive `--json` CLI commands. Every stdout payload stays bounded to `<= 400` tokens; inspect referenced snapshot files on disk only when needed.

## Core Workflows

- `assay-charter`: Compile PR diff impact, schemas, and Product Owner definitions into `charter.json` and Tier-2 predicates.
- `assay-smoke`: Run the zero-LLM Tier-0 deterministic smoke walker (`qa-smoke`).
- `assay-regress`: Execute impacted deterministic regressions plus diff-targeted catching checks (`qa-pr-regression`).
- `assay-explore`: Traverse uncovered or PR-impacted STG edges and emit `UNVERIFIED_LEAD` records only.
- `assay-verify`: Trigger process-isolated `3/3` Drone verification, path shrinking, and regression graduation (`qa-exploratory`).

## Hard Invariants

- Never claim a bug is confirmed without a `3/3` Drone verdict written by the `assay` binary.
- Never edit, weaken, skip, or delete assertions under `tests/regression/`.
- Never invoke MCP servers for browser control; use disk-backed `assay browser` CLI calls once Phase 1B lands.
