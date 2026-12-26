---
name: assay-regress
description: Execute impacted deterministic regressions first, then diff-targeted catching checks with anti-masking protection.
---

# `assay-regress`

1. Run `assay status --workflow qa-pr-regression --json`.
2. Run existing regression tests selected by `assay impact --base <sha> --json` before exploratory checks.
3. Execute diff-targeted catching checks derived from `charter.json` and Tier-A contracts.
4. Route any newly caught failure through `assay lead record --json` and `assay drone verify <lead> --json`.

## Anti-Masking Rule

Never modify, delete, or add `.skip` or `.fixme` markers to existing files under `tests/regression/`. Run `assay validate --json` to confirm integrity.
