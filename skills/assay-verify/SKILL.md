---
name: assay-verify
description: Execute process-isolated 3/3 clean-room Drone verification, bounded path shrinking, and regression graduation.
---

# `assay-verify`

1. For each pending `UNVERIFIED_LEAD`, invoke `assay drone verify <lead-id> --json`.
2. Accept only binary-enforced dispositions:
   - `3/3` matching failures: `CONFIRMED` (eligible for graduation).
   - `1/3` or `2/3` (or mismatched oracle IDs): `FLAKY_SUSPECT` (quarantine, do not block merge).
   - `0/3`: auto-discarded.
3. Graduate confirmed verdicts via `assay graduate <verdict-id> --json` into standalone zero-LLM specs under `tests/generated/`.
4. Run `assay validate --json` before publishing summaries.
