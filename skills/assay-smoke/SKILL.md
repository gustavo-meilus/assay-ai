---
name: assay-smoke
description: Run the zero-LLM deterministic Tier-0 smoke walker and report Tier-1 hard faults.
---

# `assay-smoke`

1. Run `assay status --workflow qa-smoke --json`.
2. Execute `assay stg walk --json` against the isolated sandbox URL declared in `assay/config.yaml`.
3. Report only deterministic Tier-1 hard faults (HTTP 5xx, unexpected 4xx, uncaught JS errors, dead primary controls, spinner stalls over 10 seconds, critical `axe-core` violations) together with their `ledger.jsonl` sequence IDs and artifact paths.
