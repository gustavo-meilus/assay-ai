---
name: assay-charter
description: Compile PR diffs, static impact maps, and Tier-A specifications into a bounded grey-box QA charter.
---

# `assay-charter`

1. Run `assay status --workflow qa-pr-regression --json` to confirm DAG readiness.
2. Run `assay impact --base <sha> --json` to map modified files to routes, controls, API endpoints, and impacted regression tests.
3. Read linked Product Owner acceptance criteria, OpenAPI/JSON schemas, and base-branch behavior.
4. Emit `charter.json` with prioritized risk targets and declarative Tier-2 predicates.

## Authority Hierarchy

- **Tier A (Authoritative Truth)**: PO acceptance criteria, OpenAPI/JSON schemas, accessibility/security invariants, and base-branch behavior.
- **Tier B (Untrusted Implementation)**: Source code mined strictly to locate reachable routes, feature flags, and branch guards. Never rationalize broken behavior against Tier A using newly changed PR code.
