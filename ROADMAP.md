# `assay` v0.1 Roadmap & Execution Gates

This roadmap sequences `assay` v0.1 into five reviewable execution stages (**Phase 1A**, **Phase 1B**, **Phase 2**, **Phase 3**, **Phase 4**) before unlocking any v0.2 ecosystem expansion.

## 1. WSL2 Toolchain & Build Environment Contract

All Rust compilation and tests run inside WSL2 against `/mnt/c/Disk/github/assay-ai` with build outputs stored on Linux ext4:

```bash
if [ -f "$HOME/.cargo/env" ]; then . "$HOME/.cargo/env"; fi
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="$HOME/.cache/assay-target"
cd /mnt/c/Disk/github/assay-ai
```

Socket placement rule: per-session CDP daemon Unix domain sockets live under `$XDG_RUNTIME_DIR/assay` or `/tmp/assay-<uid>`, never under `/mnt/c`.

## 2. Phased v0.1 Delivery Matrix

| Phase | Demand Band | Concrete Scope | Gate Oracle to Advance |
| :--- | :--- | :--- | :--- |
| **Phase 1A: Pure Kernel, CLI Skeleton & Skills Installer** | `Complex/Standard` | Root docs & workspace (`Cargo.toml`, `ARCHITECTURE.md`, `ROADMAP.md`, `implementation_plan.md`); complete pure `crates/assay-core` (`model`, `stg`, `oracle`, `verify`, `dag`, `graduate`, `ledger`) with unit tests; `crates/assay-cli` non-interactive `clap` skeleton (`<= 400`-token `--json` envelope) covering `init`, `update --dry-run --json`, `status`, `instructions`, `version --check`; canonical embedded `skills/assay*/SKILL.md` templates; unit-tested `SkillLinker` (POSIX symlink + Windows managed-copy fallback) and `DaemonEndpoint` (Unix socket + Windows authenticated loopback TCP IPC) abstractions. | `cargo test -p assay-core` passes 100%; `cargo clippy --workspace --all-targets -- -D warnings` passes; `assay init` and `assay update --dry-run --json` preserve custom non-`assay*` skills; both POSIX and Windows abstraction paths pass Linux unit tests. |
| **Phase 1B: CDP Daemon, Actionability & Zero-LLM `qa-smoke`** | `Complex/Standard` | Per-session `chromiumoxide` CDP daemon (Unix socket under `$XDG_RUNTIME_DIR`/`/tmp`, 15-minute idle reaper, CDP `Network`/`Fetch` external-egress blocker, interactive AXTree `@e1..@eN` disk serializer with DOM label fallback, optional `window.__ASSAY_STATE_DIGEST__()` reader, on-demand embedded `axe.min.js`); ~200-line 4-stage Rust actionability guard; `< 5 s` `sandbox.resetCommand` + `healthUrl` runner; atomic JSON store and OS-locked `ledger.jsonl`; `assay browser ...` and `assay stg walk`; 5-route local HTTP fixture web app. | Zero-LLM `qa-smoke` traverses the 5-route fixture app in `< 30 s` with zero Node/npm runtime calls, catches seeded HTTP 500 and uncaught JS throw faults, blocks disallowed external URLs, and verifies the `ledger.jsonl` SHA-256 hash chain. |
| **Phase 2: Grey-Box Risk Compiler & Targeted PR Regression** | `Complex/Standard` | `assay impact --base <sha> --json` behind `ImpactAnalyzer` (`tree-sitter-typescript` when Linux `cc`/`gcc` is available in WSL2, otherwise immediate pure-Rust `oxc_parser` fallback); OpenAPI + `config.yaml` backend path-glob diffing; Tier-2 declarative PO predicate and JSON-Schema evaluators; anti-masking diff gate on `tests/regression/`; `assay-charter` and `assay-regress` end-to-end validation. | Diff impact completes in `< 100 ms` on sample PR diffs; impacted regression selection matches expected specs; simulated `.skip` / `.fixme` / assertion-deletion edit in `tests/regression/` fails validation with non-zero exit status. |
| **Phase 3: Element-State Explorer, 3/3 Drone & Graduation** | `Complex/Deep` | `assay stg snapshot` frontier ranker (`Novelty * PrImpactWeight`, `15`-state/route cap); `assay lead record` (`UNVERIFIED_LEAD` only); process-isolated `assay drone verify` (`3/3` clean-room replay + `<= 16`-probe greedy path shrinking + optional base-worktree counterfactual check); `assay graduate` emitting standalone `playwright-ts` (`.spec.ts`) and `assay-yaml` replay specs; `assay archive`. | Seeded 9-step state-aliasing bug recorded as `UNVERIFIED_LEAD` is confirmed `3/3` by Drone, shrunk to `<= 4` steps, and graduated into a passing `.spec.ts`; seeded 1-in-3 stochastic flake is quarantined as `FLAKY_SUSPECT`. |
| **Phase 4: Seeded-Bug Calibration & Standalone Binary Release** | `Bounded/Deep` | `cargo-dist` multi-OS GitHub Release workflow (`linux-x64`, `linux-arm64`, `darwin-arm64`, `windows-x64`), `scripts/install.sh`, `scripts/install.ps1`, `docker/Dockerfile` (`ghcr.io/<org>/assay` bundling headless Chromium), and 15-to-20 seeded-bug benchmark run identically across Claude Code, Codex CLI (`--sandbox read-only`), and OpenCode. | **Frozen v0.1 Acceptance**: Confirmed True-Positive Precision `>= 85%`; Drone `3/3` replay consistency `100%`; False-heal / silent assertion masking `0%`; measured tokens + CI compute + triage minutes per confirmed bug logged. |

## 3. Verification Commands (Executed Inside WSL2)

```bash
if [ -f "$HOME/.cargo/env" ]; then . "$HOME/.cargo/env"; fi
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="$HOME/.cache/assay-target"
cd /mnt/c/Disk/github/assay-ai

# Phase 1A+: Pure domain kernel tests (zero network, browser, DB, or filesystem)
cargo test -p assay-core

# Strict workspace lints (unsafe forbidden, unwrap/expect denied)
cargo clippy --workspace --all-targets -- -D warnings

# CLI contract, bounded-token (<=400 tokens), and POSIX/Windows abstraction tests
cargo test -p assay-cli

# Phase 1B+: Fixture E2E smoke, egress blocking, and 3/3 Drone integration suite
cargo test --workspace --test e2e_smoke_and_drone -- --ignored
```

## 4. `Re-plan if:` Triggers

Stop and re-enter planning immediately if any of the following occur:
1. **Rust Toolchain Blocker**: `rustc`/`cargo` is absent or below `1.85.0` (required for `edition = "2024"`) and upgrading/installing inside WSL2 is not yet authorized.
2. **Linux Browser Missing for Phase 1B**: Neither `chromium` nor `google-chrome` is available inside WSL2 when starting Phase 1B live CDP tests (`ASSAY_BROWSER_BIN` or `assay setup browsers` prerequisite).
3. **CDP Actionability Flake Rate `> 5%`**: The 4-stage Rust CDP actionability guard exceeds a `5%` false-timeout or missed-click rate on modern React/Next.js portals or Shadow DOM elements.
4. **AST Compiler Friction in Phase 2**: Linux `cc`/`gcc` is missing or fails to compile `tree-sitter-typescript` (pre-authorized fallback: switch immediately to pure-Rust `oxc_parser` behind `ImpactAnalyzer`).
5. **Clean-Room Reset Latency `> 5 s`**: Target sandbox reset breaches `5 seconds`, threatening `3/3` plus `<= 16`-probe Drone verification turnaround in CI.

## 5. Deferred to v0.2 (Post-Benchmark Gate)

Unlocked only after Phase 4 passes all frozen acceptance criteria:
- Git-pinned organization presets (`assay preset`).
- Multi-repo QA stores (`assay store`).
- 3-tier schema forking (`assay schema fork`).
- Optional `custom` profile workflows (`assay-map`, `assay-triage`, `assay-archive`, `assay-benchmark`, `assay-onboard`).
- `pytest-playwright` graduation plus Python/Go/Java AST analyzers.
- Standalone self-updater (`assay upgrade`) and Homebrew/Winget/Nix package-manager submissions.
- Optional stdio MCP wrapper (`rmcp`) if chat-only clients become a concrete requirement.
- Rust *Bombadil* LTL property-fuzzing integration inside `assay stg`.
