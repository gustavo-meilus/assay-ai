---
name: assay-explore
description: Traverse uncovered or PR-impacted STG edges with bounded context and emit UNVERIFIED_LEAD records only.
---

# `assay-explore`

1. Keep context bounded: inspect only the last 10 to 15 transitions plus top ranked unexplored edges from `assay stg snapshot --json`.
2. Cap each exploration sub-charter at 40 steps.
3. Drive the sandboxed browser through disk-backed CLI commands (`assay browser open|snapshot|click|fill|press|close --json`). Read referenced YAML snapshot files selectively instead of dumping raw DOM trees.
4. Invoke screenshot inspection only on exception triggers (`<canvas>`, unlabeled interactive elements, or layout overlap).
5. Record suspicious findings strictly via `assay lead record --json` with status `UNVERIFIED_LEAD`, referencing the immutable `ledger.jsonl` sequence ID and artifact path.

## Hard Boundary

Explorers never declare bugs confirmed, never run unverified mutations against production hosts, and never edit source code or `tests/regression/`.
