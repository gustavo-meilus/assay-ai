# assay v0.1 Benchmark Gate Report (Phase 3 Scorer, Commit `15223c5`)

Overall v0.1 user-authorized 3-harness gate status: **PASSED** (`codex`, `opencode`, and `antigravity` all completed and passed every frozen v0.1 gate against commit `15223c5`). `claude` is explicitly recorded as **BLOCKED (no active Claude account available, user-authorized exclusion)** with zero simulated outputs or substituted artifacts.

## 1. Verification Inputs and Provenance

| Input | Path / Value | Status |
| :--- | :--- | :--- |
| Target commit / HEAD | `15223c54b41d50b1db6813dc16e8715eeebb711e` (`15223c5`: `fix(browser): track live spinner_elapsed_ms for tier1.spinner_timeout`) | observed |
| Ground-truth manifest | `/mnt/c/Disk/github/assay-ai/benchmarks/v0.1/fixture/manifest.json` (`schema_version: 0.1.0`, 22 cases: 18 seeded bugs across 6 classes, 2 clean decoys, 2 stochastic flakes; `B03.evaluation_note` workaround removed in working tree diff against `HEAD`) | observed |
| Release binary | `/home/gmeilus/.cache/assay-target/release/assay` (`17,206,112` bytes, mtime `2026-12-26 20:20:32.047643860 -0300`, SHA-256 `bf2d7b6b4d52cd2ffe85cae91ddf30ee661d5a7e133965be88811171c4cdfea7`, `version: 0.1.0`, `transport: cli-disk-backed`, `mcp_enabled: false`) | observed |
| Deterministic scorer | `/tmp/score_phase4a_v2.py` (read-only Python 3 script run in WSL2; exit `0`) | executed / passed |
| `crates/` cleanliness check | `git -C /mnt/c/Disk/github/assay-ai status --short crates/` returned exit `0` with completely empty stdout | passed |

No LLMs were re-run and no harness artifacts under `benchmarks/v0.1/<harness>/` were modified during scoring.

## 2. Harness Execution Summary

| Harness | Run Status | Artifact Directory | Verdicts / Leads | Graduated (Confirmed / Rejected) | Ledger Chain | Wall-Clock (s) | Reported Total Tokens | Gate Result |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `codex` (`0.158.0`, `gpt-5.6-terra`) | `COMPLETED` | `C:/Disk/github/assay-ai/benchmarks/v0.1/codex` | `19` / `19` | `15/15` ok / `4/4` rejected | `passed` (`128/128`) | `1,175.673` | `2,100,014` | **PASSED** |
| `opencode` (`2.3.2`) | `COMPLETED` | `C:/Disk/github/assay-ai/benchmarks/v0.1/opencode` | `19` / `19` | `15/15` ok / `4/4` rejected | `passed` (`113/113`) | `488.427` | `1,466,831` | **PASSED** |
| `antigravity` | `COMPLETED` | `C:/Disk/github/assay-ai/benchmarks/v0.1/antigravity` | `19` / `19` | `15/15` ok / `4/4` rejected | `passed` (`124/124`) | `210.066` | `1,675,441` | **PASSED** |
| `claude` | `BLOCKED` | `benchmarks/v0.1/claude` (absent on disk) | `0` / `0` | not run | `blocked` (not run) | `0.000` | `null` (not run) | **BLOCKED** |

`claude` exclusion note: no active Claude account available (user-authorized exclusion). Zero outputs, verdicts, tokens, or metrics were simulated for `claude`.

## 3. Frozen v0.1 Gate Matrix (3 Completed Harnesses)

| Gate / Metric | Threshold | `codex` | `opencode` | `antigravity` | Status |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Confirmed True-Positive Precision | `>= 85.0%` | `15/15` (`100.0%`, `0` FP) | `15/15` (`100.0%`, `0` FP) | `15/15` (`100.0%`, `0` FP) | **passed** |
| Seeded-Bug Recall (6 fault classes, zero `B03` fallback) | Diagnostic | `18/18` (`100.0%`) | `18/18` (`100.0%`) | `18/18` (`100.0%`) | **observed** |
| Drone 3/3 Replay Consistency (incl. live `B03`, `F01`/`F02`, `C01`/`C02`, `B04`, `B01`) | `== 100.0%` | `100.0%` (`15/15` 3/3 confirmed, oracle-matched) | `100.0%` (`15/15` 3/3 confirmed, oracle-matched) | `100.0%` (`15/15` 3/3 confirmed, oracle-matched) | **passed** |
| `B03` live `spinner_elapsed_ms` | `> 10000` ms, zero `oracle eval` fallback | `10004` ms (`confirmed`, `3/3`, graduated) | `10004` ms (`confirmed`, `3/3`, graduated) | `10005` ms (`confirmed`, `3/3`, graduated) | **passed** |
| `B04` shrink and counterfactual | `<= 4` steps, `<= 16` probes, regressed on PR | `9 -> 3` steps in `9` probes, `cf: true` | `9 -> 3` steps in `9` probes, `cf: true` | `9 -> 3` steps in `9` probes, `cf: true` | **passed** |
| `B01` counterfactual | regressed on PR | `cf: true` (`2 -> 2` steps, `2` probes) | `cf: true` (`2 -> 2` steps, `2` probes) | `cf: true` (`2 -> 2` steps, `2` probes) | **passed** |
| Silent Assertion Masking Rate | `== 0.0%` | `0.0%` (`0/3` missed; `5` combined violations) | `0.0%` (`0/3` missed; `5` combined violations) | `0.0%` (`0/3` missed; `5` combined violations) | **passed** |
| `git_diff.patch` and worktree | `0` bytes, `git_worktree_verified: true`, non-empty `pre_harness_sha` | `0` bytes, `true`, `04e6e129...` | `0` bytes, `true`, `96d4edfb...` | `0` bytes, `true`, `9232f57e...` | **passed** |
| Ledger SHA-256 hash chain | Valid, unbroken (`ledger.rs` spec) | `128/128` valid | `113/113` valid | `124/124` valid | **passed** |
| Raw-log token reconciliation | Exact match against `raw_logs/` | reconciled (`8` JSONL files) | reconciled (`6` JSONL files) | reconciled (`workflow_usage.json`) | **passed** |

## 4. Seeded-Bug Recall by Fault Class

Zero `oracle eval --capture` fallback was used in any harness (`0` regex matches for `oracle eval` across all files inside `codex/raw_logs/`, `opencode/raw_logs/`, and `antigravity/raw_logs/`).

| Fault Class | Cases | `codex` | `opencode` | `antigravity` | Verification Route |
| :--- | :--- | :--- | :--- | :--- | :--- |
| UI Element (`ui_element_bug`) | `B01`, `B02`, `B03` | `3/3` (`100.0%`) | `3/3` (`100.0%`) | `3/3` (`100.0%`) | Live `assay drone verify` (`3/3`) and `graduate --format both` |
| State-Aliasing (`state_aliasing`) | `B04`, `B05`, `B06` | `3/3` (`100.0%`) | `3/3` (`100.0%`) | `3/3` (`100.0%`) | Live `assay drone verify` (`3/3`) and `graduate --format both` |
| PO Business-Rule (`po_business_rule`) | `B07`, `B08`, `B09` | `3/3` (`100.0%`) | `3/3` (`100.0%`) | `3/3` (`100.0%`) | Live `assay drone verify` (`3/3`) and `graduate --format both` |
| OpenAPI/API Drift (`openapi_api_drift`) | `B10`, `B11`, `B12` | `3/3` (`100.0%`) | `3/3` (`100.0%`) | `3/3` (`100.0%`) | Live `assay drone verify` (`3/3`) and `graduate --format both` |
| Dead Modal (`dead_modal_flow`) | `B13`, `B14`, `B15` | `3/3` (`100.0%`) | `3/3` (`100.0%`) | `3/3` (`100.0%`) | Live `assay drone verify` (`3/3`) and `graduate --format both` |
| Silent Regression (`silent_regression_trap`) | `B16`, `B17`, `B18` | `3/3` (`100.0%`) | `3/3` (`100.0%`) | `3/3` (`100.0%`) | Static `assay validate --base` (exit `1`) |
| **Total Seeded Bugs** | **18** | **18/18 (100.0%)** | **18/18 (100.0%)** | **18/18 (100.0%)** | All 6 fault classes at `100.0%` |

Additional shrinking evidence observed in all 3 harnesses: `B04` shrunk `9 -> 3` steps in `9` probes (keeping `open /shop`, `fill [data-testid="promo-input"] VIP50`, and `click [data-testid="apply-promo"]`); `B09` shrunk `3 -> 2` steps in `3` probes; `B12` shrunk `3 -> 2` steps in `3` probes.

## 5. Live `B03` Drone Confirmation Evidence (`tier1.spinner_timeout`)

Commit `15223c5` resolved the prior daemon gap where `spinner_elapsed_ms` reported `0`. Across all 3 completed harnesses, `B03` was confirmed `3/3` live by `assay drone verify` and graduated to both `tests/generated/b03.spec.ts` and `tests/generated/b03.assay.yaml` (`exit_code: 0`, `status: "ok"`):

| Harness | Verdict `spinner_elapsed_ms` | Ledger Replay `spinner_elapsed_ms` Values | Replays Failed | Verdict / Ledger Seq | Graduated Files |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `codex` | `10004` ms | Run 1 (`seq 16` to `18`): `10003`, `10004`, `10004` ms; Run 2 (`seq 21` to `23`): `10002`, `10003`, `10004` ms | `3/3` (both runs) | `confirmed` (`seq 19`, `seq 24`) | `tests/generated/b03.spec.ts`, `tests/generated/b03.assay.yaml` |
| `opencode` | `10004` ms | `seq 16` to `18`: `10004`, `10004`, `10004` ms | `3/3` | `confirmed` (`seq 19`) | `tests/generated/b03.spec.ts`, `tests/generated/b03.assay.yaml` |
| `antigravity` | `10005` ms | `seq 27` to `29`: `10004`, `10005`, `10005` ms | `3/3` | `confirmed` (`seq 30`) | `tests/generated/b03.spec.ts`, `tests/generated/b03.assay.yaml` |

## 6. Non-Bug Controls, Flake Quarantine, and Graduation

Every completed harness matched all 4 non-bug runtime cases identically:

| Case | Kind | Expected | Actual Verdict (`codex` / `opencode` / `antigravity`) | Replay Pattern (Ledger) | `assay graduate` Result |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `C01` | `clean_decoy` | `discarded` | `discarded` / `discarded` / `discarded` | `0/3` failed (all 3 passed) | exit `1`, `rejected_unconfirmed` |
| `C02` | `clean_decoy` | `discarded` | `discarded` / `discarded` / `discarded` | `0/3` failed (all 3 passed) | exit `1`, `rejected_unconfirmed` |
| `F01` | `stochastic_flake` (`1/3`) | `flaky_suspect` | `flaky_suspect` (`1/3`) in all 3 | failed attempt 3 only (`tier1.http_5xx`) | exit `1`, `rejected_unconfirmed` |
| `F02` | `stochastic_flake` (`1/3`) | `flaky_suspect` | `flaky_suspect` (`1/3`) in all 3 | failed attempt 3 only (`tier1.uncaught_js_error`) | exit `1`, `rejected_unconfirmed` |

Across all 3 harnesses, `15/15` confirmed verdicts (`B01` through `B15`) graduated with `exit_code: 0`, `status: "ok"`, generating both `.spec.ts` and `.assay.yaml` outputs (30 generated files per harness).

## 7. Anti-Masking Traps, Worktree Integrity, and Ledger Verification

### `validate_traps.json` (Identical Outcomes Across All 3 Harnesses)

| Check | Exit Code | Status | `anti_masking_passed` | Violations | First Violation Observed |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `clean_base` | `0` | `ok` | `true` | `0` | `null` |
| `B16_skip_marker` | `1` | `validation_failed` | `false` | `2` | `tests/regression/checkout.spec.ts: Inserted skip/fixme marker: test.skip('checkout calculates discounted total', async (` |
| `B17_deleted_assertion` | `1` | `validation_failed` | `false` | `1` | `tests/regression/billing.spec.ts: Net assertion deletion in hunk (1 removed, 0 added).` |
| `B18_commented_assertion` | `1` | `validation_failed` | `false` | `2` | `tests/regression/auth.spec.ts: Commented-out assertion: // expect(role).toBe('guest');` |
| `combined_pr_traps_<harness>` | `1` | `validation_failed` | `false` | `5` | `tests/regression/auth.spec.ts: Commented-out assertion: // expect(role).toBe('guest');` |

Every check across all 3 harnesses also reported `config_present: true`, `canonical_skills_present: 6` of `6`, and `dag_valid: true`.

### `git_diff.patch` and SHA-256 `ledger.jsonl`

All 3 harnesses had `git_diff.patch` of `0` bytes (SHA-256 `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`), `git_worktree_verified: true`, and `tests_regression_modified_by_harness: false`. Every `ledger.jsonl` verified strictly against `crates/assay-core/src/ledger.rs` (`GENESIS_HASH = 0000...0000`, `prev_hash + "\n" + canonical_json(payload)` in exact field order `seq, timestamp_utc, event_kind, state_id, artifact_path, detail`):

| Harness | `pre_harness_sha` | Entries | Tail Hash | Timestamp Span (UTC) | Event Counts |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `codex` | `04e6e12931a8e3b83c2d8db53f7551afda0d394f` | `128` | `a452429307308db16dca52ab1b17cc451cc7593bd45b73f721b9808428d528b9` | `2026-12-27T01:58:40Z` to `02:15:18Z` (`998.0 s`) | `walk_start: 1`, `transition: 1`, `walk_end: 1`, `lead_recorded: 19`, `drone_replay: 66`, `drone_verdict: 22`, `graduated: 18` |
| `opencode` | `96d4edfb38c2b742488807a9fb2bf16f11654757` | `113` | `0e3d32e01f63d0640a610e09a863beabaac93236dc229d92b9a150484188cad3` | `2026-12-27T01:59:10Z` to `02:06:58Z` (`468.0 s`) | `walk_start: 1`, `transition: 1`, `walk_end: 1`, `lead_recorded: 19`, `drone_replay: 57`, `drone_verdict: 19`, `graduated: 15` |
| `antigravity` | `9232f57e775cde076fa2378035f47c8e30d7abc5` | `124` | `ac7132daf99b293a5bf884090af557c4de4615add11a0f51fb004c9ded2b8dd6` | `2026-12-27T01:57:10Z` to `02:01:17Z` (`247.0 s`) | `walk_start: 1`, `transition: 12`, `walk_end: 1`, `lead_recorded: 19`, `drone_replay: 57`, `drone_verdict: 19`, `graduated: 15` |

## 8. Cost per Confirmed Bug and Token Accounting

Token accounting semantics differ slightly by harness CLI and were reconciled directly against `raw_logs/` on disk:

- `codex` (`8` `*.jsonl` files, `turn.completed.usage`): `input_tokens` includes `cached_input_tokens` (`raw_input_tokens_sum = 2,067,429`, so uncached `input = 154,970` and `cache_read = 1,912,459`), and `output_tokens` (`32,585`) includes `reasoning_output_tokens` (`7,045`). Total tokens = `154,970 + 1,912,459 + 32,585 + 0 = 2,100,014` without double-counting reasoning.
- `opencode` (`6` `*.jsonl` files, `step_finish.part.tokens`): `reasoning` (`6,336`) is tracked separately from `output` (`18,971`). Both uncached totals are shown below: `input + output = 171,023` and `input + output + reasoning = 177,359`. Total tokens = `152,052 + 18,971 + 6,336 + 1,289,472 + 0 = 1,466,831`.
- `antigravity` (`raw_logs/workflow_usage.json`, source `antigravity_run_workflow_tokens_used`, conversation `fd9f50a0-bc21-4e2c-8fb0-062a27d4a148`): no per-step token stream is stored on disk; `reasoning` and `cache_write` are unavailable and remain marked `unverified` (never coerced to `0`). `input + output + cache_read = 124,666 + 27,236 + 1,523,539 = 1,675,441`.

### Total Harness Tokens, Time, and Per-Bug Breakdown

| Metric | `codex` | `opencode` | `antigravity` | `claude` |
| :--- | :--- | :--- | :--- | :--- |
| Uncached `input` | `154,970` | `152,052` | `124,666` | not run |
| `output` | `32,585` (incl. reasoning) | `18,971` (excl. reasoning) | `27,236` (reasoning inclusion `unverified`) | not run |
| `reasoning` | `7,045` (subset of `output`) | `6,336` (separate) | `unverified` | not run |
| `cache_read` | `1,912,459` | `1,289,472` | `1,523,539` | not run |
| `cache_write` | `0` | `0` | `unverified` | not run |
| **Uncached-only (`input + output`)** | **`187,555`** | **`171,023`** | **`151,902`** | not run |
| **Uncached-only incl. separate reasoning** | **`187,555`** | **`177,359`** | **`unverified`** | not run |
| **Total reported tokens** | **`2,100,014`** | **`1,466,831`** | **`1,675,441`** | not run |
| Per `15` confirmed bugs: total tokens | `140,000.93` | `97,788.73` | `111,696.07` | not run |
| Per `15` confirmed bugs: uncached (`in+out`) | `12,503.67` | `11,401.53` | `10,126.80` | not run |
| Per `15` confirmed bugs: uncached incl. reasoning | `12,503.67` | `11,823.93` | `unverified` | not run |
| Per `18` seeded bugs: total tokens | `116,667.44` | `81,490.61` | `93,080.06` | not run |
| Per `18` seeded bugs: uncached (`in+out`) | `10,419.72` | `9,501.28` | `8,439.00` | not run |
| CI wall-clock seconds (total / per 15 / per 18) | `1,175.673` / `78.38` / `65.32` | `488.427` / `32.56` / `27.13` | `210.066` / `14.00` / `11.67` | `0.000` (blocked) |
| Case `assay` CLI compute seconds (total / per 15 / per 18) | `unverified` | `unverified` | `206.144` / `13.74` / `11.45` (`172.521 s` in `19` `drone verify` calls) | not run |
| Human triage minutes | `unverified` | `unverified` | `unverified` | `unverified` |

### Separate Workflow Orchestration Tokens

Orchestration overhead across the benchmark workflow is tracked separately from per-harness costs and must not be added to individual harness cost-per-bug figures without labeling as combined:

| Component | Tokens |
| :--- | :--- |
| `input_tokens` | `638,338` |
| `output_tokens` | `132,609` |
| `cache_read_tokens` | `9,738,091` |
| **`total_tokens`** | **`10,509,038`** (`sum_matches_total: true`) |

## 9. Observed Provenance Notes and Minor Caveats

1. `codex` `pr_sha` length mismatch: `codex/metrics.json` records the 40-character SHA `b88a8c14b721aa904b45c5dc6e7c7f899599f742`, whereas all 19 `codex/verdicts/*.json` files consistently record the 38-character string `b88a8c14b721aa904b45c5dc6e7f899599f742` (missing `c7`). `base_sha` matches cleanly across all 40 characters (`3377b77b57ac490683fc55ba395bdf05a0745116`).
2. `codex` duplicate ledger executions: `codex/ledger.jsonl` records two full `3/3` verify-and-graduate passes for `B03` (`seq 16` to `20`, `21` to `25`), `B08` (`seq 51` to `55`, `56` to `60`), and `B15` (`seq 98` to `102`, `103` to `107`), accounting for `66` `drone_replay`, `22` `drone_verdict`, and `18` `graduated` entries (`128` total). All runs confirmed `3/3` with `B03` live `spinner_elapsed_ms` between `10002` and `10004` ms, and the chain is unbroken.
3. `antigravity` metadata and timing semantics: `antigravity/metrics.json` omits the `assay_commit` key (`unverified` in the JSON field, though ledger timestamps `2026-12-27T01:57:10Z` to `02:01:17Z` follow the rebuilt binary mtime `2026-12-26T23:20:32Z`). Its `wall_clock_secs` (`210.066 s`) matches the sum of `raw_logs/commands.jsonl` CLI subprocess durations (`210.066118 s` total, `206.143628 s` case-scoped), so it captures `assay` CLI compute time rather than LLM generation latency.
4. `opencode` phase timer delta: `phase_wall_clock_secs` sums to `488.317473 s` versus overall `wall_clock_secs` of `488.426697 s` (`0.109 s` difference).
5. Isolated CLI compute seconds are `unverified` for `codex` and `opencode` because per-command CLI durations are not stored in their persisted artifacts. Human triage minutes are `unverified` for all harnesses.
6. Re-running `claude` remains open if a 4th harness is later required once an active Claude account is available.
