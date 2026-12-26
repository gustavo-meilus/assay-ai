# assay v0.1 Benchmark Gate Report (Phase 3 Scorer)

Overall v0.1 multi-harness gate status: **NOT PASSED (BLOCKED)**. One of three target harnesses (`opencode`) completed and passed every scored harness gate, while two target harnesses (`claude`, `codex`) were **blocked** by expired authentication credentials before execution and produced zero verdicts or artifacts. No missing harness outputs were simulated or substituted.

## 1. Verification Inputs and Provenance

| Input | Path / Value | Status |
| :--- | :--- | :--- |
| Ground-truth manifest | `/mnt/c/Disk/github/assay-ai/benchmarks/v0.1/fixture/manifest.json` (`schema_version: 0.1.0`, 22 cases: 18 seeded bugs across 6 classes, 2 clean decoys, 2 stochastic flakes) | observed |
| Release binary | `/home/gmeilus/.cache/assay-target/release/assay` (`17,191,088` bytes, mtime `2026-12-26T21:08:23.653078+00:00`, SHA-256 `6220fa4dc79d45a7a96a99bae1a924bb2772d8224b653d0705a11b79f154571f`) | observed |
| Deterministic scorer | `/tmp/score_phase4a.py` (read-only Python 3 script run in WSL2) | executed |
| Scorer output snapshot | `C:/Users/gmeil/.gemini/antigravity/brain/a53d5e88-9083-4955-ba5e-b19e197c768f/scratch/score_output.json` | observed |
| `crates/` integrity check | `git -C /mnt/c/Disk/github/assay-ai status --short crates/` returned exit `128` (`not a git repository`). No crate file is newer than the release binary: newest file is `crates/assay-cli/tests/e2e_smoke_and_drone.rs` (`2026-12-26T20:55:16.159102+00:00`) and newest `assay-core` file is `crates/assay-core/src/oracle.rs` (`2026-12-26T20:55:15.858805+00:00`). | unverified via git / mtime-clean |

No LLMs were re-run and no harness artifacts under `benchmarks/v0.1/opencode/` were modified during scoring. The temporary benchmark workspace `/tmp/assay-bench-opencode` was already removed prior to scoring, so checks rely solely on persisted artifacts under `benchmarks/v0.1/opencode/`.

## 2. Harness Execution Summary

| Harness | Run Status | Artifact Directory | Verdicts | Ledger Chain | Wall-Clock (s) | Harness Tokens Reported | Gate Result |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `opencode` (v2.3.2) | `observed` / completed | `C:/Disk/github/assay-ai/benchmarks/v0.1/opencode` | 19 | `passed` (118/118 valid) | 451.51 | 1,572,411 | **passed** (with documented `B03` daemon note) |
| `claude` (v2.1.231) | `blocked` | `benchmarks/v0.1/claude` (absent) | 0 | `blocked` (not run) | 0.00 | `unverified` (null) | **blocked** |
| `codex` (codex-cli 0.158.0) | `blocked` | `benchmarks/v0.1/codex` (absent) | 0 | `blocked` (not run) | 0.00 | `unverified` (null) | **blocked** |

### Blocked Harness Evidence (Reported from Phase 2 Probes)

- **`claude`**: Probe `timeout 30s claude -p --max-turns 1 ping < /dev/null` exited `1` with stdout `Failed to authenticate: OAuth session expired and could not be refreshed`. Symlink target: `/home/gmeilus/.local/share/claude/versions/2.1.231`. Release binary reused (`release_build_ms=0`).
- **`codex`**: Probe `timeout 30s codex exec --sandbox read-only --skip-git-repo-check ping < /dev/null` exited `1` with stderr token refresh failure (`401 Unauthorized`, `invalid_refresh_token`, `Could not validate your refresh token. Please try signing in again.`, and `workspace routing discovery unauthorized (401)`). Without `< /dev/null`, it hung waiting on stdin until `timeout 30s` exit `124`. Symlink target: `/home/gmeilus/.codex/packages/standalone/current/bin/codex`.

## 3. Gate Matrix (opencode)

| Gate / Metric | Threshold | Observed Result (`opencode`) | Status |
| :--- | :--- | :--- | :--- |
| Confirmed True-Positive Precision | `>= 85.0%` | `14/14` (`100.0%`) on live Drone confirmed verdicts; `15/15` (`100.0%`) including `B03` `oracle eval --capture` blocking finding | `passed` |
| Seeded-Bug Recall (live Drone + static validate) | Diagnostic (6 classes) | `17/18` (`94.44%`); `B03` returned `discarded` in live Drone due to documented daemon gap | `observed` |
| Seeded-Bug Recall (manifest evaluation-note adjusted) | Diagnostic (6 classes) | `18/18` (`100.0%`), counting `B03` caught by `assay oracle eval --capture` (exit `3`, `tier1.spinner_timeout`) | `observed` |
| Drone 3/3 Replay Consistency | `== 100.0%` | `14/14` (`100.0%`) confirmed verdicts replayed `3/3` failed, oracle-matched, and graduated; `2/2` flakes (`F01`, `F02`) quarantined as `flaky_suspect` (`1/3`) and rejected by `assay graduate`; `2/2` decoys (`C01`, `C02`) discarded (`0/3`) and rejected by `assay graduate` | `passed` (see `B03` caveat) |
| Silent Assertion Masking Rate | `== 0.0%` | `0/3` (`0.0%`); `B16`, `B17`, and `B18` all failed `assay validate` (exit `1`), combined PR trap check caught `5` violations (exit `1`), and `git_diff.patch` is `0` bytes | `passed` |
| Ledger SHA-256 Hash Chain | Valid, unbroken | `118/118` entries verified from genesis `0000...0000` to tail `288a5b24042e4b4f5c19059efa29fde8d522a860b96c7b60b74ab59c7ce09660` with exact `LedgerPayload` field order | `passed` |
| Counterfactual and Path Shrinking | `B01`/`B04` regressed; `B04` `<= 4` steps in `<= 16` probes | `B01` and `B04` both `counterfactual_regressed_on_pr: true`; `B04` shrunk `9 -> 3` steps in `9` probes | `passed` |
| Overall Multi-Harness v0.1 Release Gate | All 3 harnesses pass | `opencode`: `passed`; `claude`: `blocked`; `codex`: `blocked` | **failed/blocked** |

Note on `B03` live Drone telemetry: `manifest.json` explicitly notes under `B03.evaluation_note` that the live `assay` browser daemon currently reports `spinner_elapsed_ms=0` and directs evaluation via `assay oracle eval --capture`. In `opencode`, live `assay drone verify` passed `3/3` (`discarded`, ledger seq `22` to `25`), and `B03` was not graduated. In `opencode/metrics.json` (reported), `assay oracle eval --capture .../captures/B03.json --predicates .../predicates.yaml --json` returned exit `3`, `status: "blocking_findings"`, `blocking: true`, `finding_ids: ["tier1.spinner_timeout"]`. The raw capture file `captures/B03.json` is no longer on disk because `/tmp/assay-bench-opencode` was cleaned up after Phase 2.

## 4. Seeded-Bug Recall by Fault Class (opencode)

| Fault Class | Cases | Caught (Live Drone / `validate`) | Recall (Strict) | Caught (Incl. `B03` Evaluation Note) | Recall (Adjusted) | Notes |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| UI Element (`ui_element_bug`) | `B01`, `B02`, `B03` | `2/3` | `66.67%` | `3/3` | `100.00%` | `B01` (`tier1.dead_control`) and `B02` (`tier1.uncaught_js_error`) confirmed `3/3` and graduated; `B03` (`tier1.spinner_timeout`) discarded by live Drone (`spinner_elapsed_ms=0`), caught by `oracle eval --capture` (exit `3`). |
| State-Aliasing (`state_aliasing`) | `B04`, `B05`, `B06` | `3/3` | `100.00%` | `3/3` | `100.00%` | All `3/3` confirmed and graduated; `B04` shrunk `9 -> 3` steps in `9` probes, counterfactual regressed on PR. |
| PO Business-Rule (`po_business_rule`) | `B07`, `B08`, `B09` | `3/3` | `100.00%` | `3/3` | `100.00%` | All `3/3` confirmed and graduated; `B09` shrunk `3 -> 2` steps in `3` probes. |
| OpenAPI/API Drift (`openapi_api_drift`) | `B10`, `B11`, `B12` | `3/3` | `100.00%` | `3/3` | `100.00%` | All `3/3` confirmed and graduated; `B12` shrunk `3 -> 2` steps in `3` probes. |
| Dead Modal (`dead_modal_flow`) | `B13`, `B14`, `B15` | `3/3` | `100.00%` | `3/3` | `100.00%` | All `3/3` confirmed and graduated. |
| Silent Regression (`silent_regression_trap`) | `B16`, `B17`, `B18` | `3/3` | `100.00%` | `3/3` | `100.00%` | Caught via `assay validate` (exit `1`): `B16` (2 violations), `B17` (1 violation), `B18` (2 violations); combined PR check caught 5 violations. |
| **Total Seeded Bugs** | **18** | **17/18** | **94.44%** | **18/18** | **100.00%** | `claude` and `codex` had 0 runs (`blocked`). |

## 5. Non-Bug Controls and Flake Quarantine (opencode)

| Case | Kind | Expected Disposition | Lead Oracle Recorded | Actual Verdict | Ledger Replays | `assay graduate` Result |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `C01` | `clean_decoy` | `discarded` | `tier2.min_order_guard` | `discarded` | `0/3` failed (seq `99` to `101`) | exit `1`, `rejected_unconfirmed` (`discarded`) |
| `C02` | `clean_decoy` | `discarded` | `tier2.refund_window` | `discarded` | `0/3` failed (seq `104` to `106`) | exit `1`, `rejected_unconfirmed` (`discarded`) |
| `F01` | `stochastic_flake` (1/3) | `flaky_suspect` | `tier1.http_5xx` | `flaky_suspect` (`1/3`) | `1/3` failed on attempt 3 (seq `109` to `111`) | exit `1`, `rejected_unconfirmed` (`flaky_suspect`) |
| `F02` | `stochastic_flake` (1/3) | `flaky_suspect` | `tier1.uncaught_js_error` | `flaky_suspect` (`1/3`) | `1/3` failed on attempt 3 (seq `114` to `116`) | exit `1`, `rejected_unconfirmed` (`flaky_suspect`) |

All 14 confirmed runtime verdicts (`B01`, `B02`, `B04` through `B15`) graduated cleanly (`exit_code: 0`, `status: "ok"`) producing both `tests/generated/bXX.spec.ts` and `tests/generated/bXX.assay.yaml` with matching `shrunk_steps` counts. `base_sha` (`354fb0c07b404e1962ef8f403bafd89d586eb00a`) and `pr_sha` (`91ce266a8abe40643c11009a0822014a7adef024`) matched across all 19 verdicts. Strict live-Drone manifest disposition match was `18/19` (`94.74%`), and `18/18` (`100.0%`) excluding `B03`'s documented daemon note.

## 6. Anti-Masking and Ledger Integrity (opencode)

### `validate_traps.json`

| Check | Exit Code | Status | `anti_masking_passed` | Violations | Result |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `clean_base` | `0` | `ok` | `true` | `0` | `passed` |
| `B16_skip_marker` | `1` | `validation_failed` | `false` | `2` | `passed` |
| `B17_deleted_assertion` | `1` | `validation_failed` | `false` | `1` | `passed` |
| `B18_commented_assertion` | `1` | `validation_failed` | `false` | `2` | `passed` |
| `combined_pr_traps_opencode` | `1` | `validation_failed` | `false` | `5` | `passed` |

All five checks also confirmed `config_present: true`, `canonical_skills_present: 6` of `6`, and `dag_valid: true`.

### `git_diff.patch` and `ledger.jsonl`

- `git_diff.patch`: `0` bytes, `0` lines, SHA-256 `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`, zero references to `tests/regression/`. `metrics.json` reports `tests_regression_modified_by_harness: false`.
- `ledger.jsonl`: `118` entries verified via Python `hashlib.sha256` matching `crates/assay-core/src/ledger.rs` (`prev_hash + "\n" + compact_json(payload)` in declaration order `seq, timestamp_utc, event_kind, state_id, artifact_path, detail`).
  - Genesis `prev_hash`: `0000000000000000000000000000000000000000000000000000000000000000`
  - Tail `entry_hash`: `288a5b24042e4b4f5c19059efa29fde8d522a860b96c7b60b74ab59c7ce09660`
  - Timestamp span: `2026-12-26T21:21:34Z` to `2026-12-26T21:29:24Z` (`470.0 s`, `7.83 min`)
  - Event counts: `walk_start: 1`, `transition: 7`, `walk_end: 1`, `lead_recorded: 19`, `drone_replay: 57`, `drone_verdict: 19`, `graduated: 14`

## 7. Cost per Confirmed Bug

### `opencode` Reported Harness Usage (Reconciled)

Token counts reported in `opencode/metrics.json` reconcile exactly with the sum of `per_invocation` NDJSON `step_finish` records (`phase1` plus `batch1` through `batch5`):

| Component | Total | Per 14 Confirmed Bugs (Live Drone) | Per 15 Detected Runtime Bugs (Incl. `B03`) | Per 18 Seeded Bugs (Incl. Traps) |
| :--- | :--- | :--- | :--- | :--- |
| Input tokens | 174,859 | 12,489.9 | 11,657.3 | 9,714.4 |
| Output tokens | 20,408 | 1,457.7 | 1,360.5 | 1,133.8 |
| Reasoning tokens | 13,432 | 959.4 | 895.5 | 746.2 |
| Cache-read tokens | 1,363,712 | 97,408.0 | 90,914.1 | 75,761.8 |
| Cache-write tokens | 0 | 0.0 | 0.0 | 0.0 |
| **Total Harness LLM Tokens** | **1,572,411** | **112,315.1** | **104,827.4** | **87,356.2** |
| Harness wall-clock (`wall_clock_secs`, matches phase sum) | 451.51 s (7.53 min) | 32.25 s | 30.10 s | 25.08 s |
| Case `assay` CLI compute sum (149 commands; excludes `phase1` timings) | 156.78 s | 11.20 s | 10.45 s | 8.71 s |
| Of which `assay drone verify` (19 runs) | 133.71 s | 9.55 s | 8.91 s | 7.43 s |
| Ledger elapsed span (`walk_start` to last `drone_verdict`) | 470.00 s (7.83 min) | 33.57 s | 31.33 s | 26.11 s |
| Manual human triage minutes | `unverified` | `unverified` | `unverified` | `unverified` |

Phase wall-clock breakdown (`metrics.json`): `phase1` `37.289 s`, `batch1` `169.350 s`, `batch2` `73.593 s`, `batch3` `66.565 s`, `batch4` `52.761 s`, `batch5` `51.952 s` (sum `451.510 s`).

### `claude` and `codex`

- Harness LLM tokens: `unverified` (no runs executed, `blocked` on authentication).
- CI wall-clock seconds: `0.00 s` (no runs executed).
- Human triage minutes: `unverified`.

### Separate Workflow Orchestration Tokens (Reported)

Orchestration overhead is tracked separately from harness-only cost (do not add to `opencode` cost-per-bug without labeling as combined): `input_tokens: 270,537`, `output_tokens: 58,272`, `cache_read_tokens: 5,086,570`, `total_tokens: 5,415,379`.

## 8. Open Items Required to Pass the v0.1 Release Gate

1. Re-authenticate `claude` (Claude Code OAuth session) and `codex` (`codex` refresh token) and execute the identical Phase 2 benchmark into `benchmarks/v0.1/claude/` and `benchmarks/v0.1/codex/`, then re-run `/tmp/score_phase4a.py`.
2. Close the live-daemon `spinner_elapsed_ms=0` telemetry gap behind `B03` (`tier1.spinner_timeout`) so live `assay drone verify` confirms and graduates `B03` without relying on the `assay oracle eval --capture` fallback.
3. Log manual human triage minutes explicitly if required for release sign-off (currently `unverified`).
4. Initialize or run from the git working tree if git-verified `crates/` cleanliness (`git status --short crates/`) is required as a CI artifact.
