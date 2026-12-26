# `assay` v0.1 POC: Implementation Plan (WSL2, Phase-by-Phase)

## Goal Description

`assay` is a standalone, zero-npm, harness-agnostic **Grey-Box Neuro-Symbolic QA Engine** compiled as a single static Rust binary and integrated into AI coding agents (Claude Code, Codex CLI, OpenCode, Cursor, Gemini CLI, GitHub Copilot) via OpenSpec 2.x's canonical `.agents/skills/` layout.

The design unifies two constraints:
1. **Empirical AI Efficiency Research**: Context Rot (Chroma, July 2025), *SWE-agent* bounded-output ACI (NeurIPS 2024), *WebArena* / *BrowserGym* AXTree `@ref` compression, disk-backed CLI vs. streaming MCP token benchmarks (`vercel-labs/agent-browser`), Meta *ACH* catching tests (2025), *ASSAY* prefix-tree counterfactual attribution (Dec 2026), Antithesis *Bombadil* state extractors, and METR/Anthropic anti-reward-hacking isolation (2025).
2. **Minimum-Sufficient Rust Architecture**: A flat **2-crate Cargo workspace** (`crates/assay-core` pure kernel + `crates/assay-cli` thin I/O adapters), zero OOP inheritance, conditional nesting depth `<= 1`, zero MCP in v0.1, zero SQLite in v0.1, and compile-time static extension wiring.

## Locked Architecture & Execution Constraints

| Branch | Locked Decision |
| :--- | :--- |
| **Core Runtime** | Rust (Cargo workspace), `edition = "2024"`, `unsafe_code = "forbid"`, Clippy `unwrap_used = "deny"` and `expect_used = "deny"`. |
| **Microkernel & Bundles** | 2-crate modular monolith (`assay-core` pure zero-I/O/zero-async kernel + `assay-cli` `pub(crate)` boundary adapters). No dynamic OSGi/WASM plugin loader in v0.1. |
| **Browser Engine** | Pure Rust CDP (`chromiumoxide`) + per-session background daemon (no `playwright-driver` / zero embedded Node.js) + ~200-line 4-stage Rust actionability guard. |
| **Agent Transport** | CLI-only disk-backed ACI (`assay ... --json`, `<= 400` tokens stdout budget). **No MCP (`rmcp`) in v0.1.** |
| **Sandbox & Storage** | `< 5 s` `config.yaml` reset command hook + native CDP external-egress blocker + atomic JSON + SHA-256 hash-chained `ledger.jsonl`. Optional `window.__ASSAY_STATE_DIGEST__()` with `{}` fallback. **No SQLite in v0.1.** |
| **Grey-Box & Graduation** | TS/JSX AST analyzer (`tree-sitter-typescript` if `cc`/`gcc` exists in WSL2, else pure-Rust `oxc_parser`) + OpenAPI/path-glob diffing; `playwright-ts` and `assay-yaml` graduation. |
| **v0.1 Spine vs. v0.2** | Core 5 workflows + Router + 3 built-in DAG schemas + `cargo-dist` GitHub Releases in v0.1. Org `presets`, `stores`, `schema fork`, `custom` workflows, `assay upgrade`, and OS package registries deferred to v0.2 post-benchmark. |

### Approved WSL2 & Cross-Platform Constraints

1. **WSL2 Cargo Execution**: Run all `cargo` / `rustc` commands inside WSL2 against `/mnt/c/Disk/github/assay-ai`, sourcing `$HOME/.cargo/env` (or prepending `$HOME/.cargo/bin` to `PATH`) and setting `CARGO_TARGET_DIR="$HOME/.cache/assay-target"` on fast Linux ext4.
2. **Socket & Windows Abstraction Boundaries**: On Linux/WSL2, store per-session CDP daemon Unix domain sockets strictly under `$XDG_RUNTIME_DIR/assay` or `/tmp/assay-<uid>` (never `/mnt/c`). Isolate Windows-specific code paths (managed-copy `.agents/skills/` fallback and authenticated loopback TCP IPC) behind unit-testable abstractions (`SkillLinker`, `DaemonEndpoint`) covered in Linux `cargo test`.
3. **Phase-2 AST Backend Fallback**: Keep `tree-sitter-typescript` behind `ImpactAnalyzer` if `cc`/`gcc` is installed in WSL2; otherwise fall back immediately to pure-Rust `oxc_parser`.
4. **Phase 1 Split**: Execute Phase 1A and Phase 1B separately, with Phase 1A followed by Phase 1B before Phase 2.

## Proposed Phased Changes

### Pre-Phase-1A Bootstrap (Current Step)
- `[NEW]` [Cargo.toml](file:///C:/Disk/github/assay-ai/Cargo.toml)
- `[NEW]` [ARCHITECTURE.md](file:///C:/Disk/github/assay-ai/ARCHITECTURE.md)
- `[NEW]` [ROADMAP.md](file:///C:/Disk/github/assay-ai/ROADMAP.md)
- `[NEW]` [implementation_plan.md](file:///C:/Disk/github/assay-ai/implementation_plan.md)
- Run read-only WSL2 toolchain & browser check and stop.

### Phase 1A: Pure Kernel, CLI Skeleton & Skills Installer (`Complex/Standard`)
- `crates/assay-core/`: `Cargo.toml`, `src/lib.rs`, `src/model.rs` (component structs, closed-enum `FacetKind` extension bag, role newtypes, private-constructor `ConfirmedVerdict`), `src/stg.rs` (hybrid `StateID`, `Zero | One | Many` bucketing, `15`-state cap, frontier ranking), `src/oracle.rs` (Tier-1/2/3 pure evaluators), `src/verify.rs` (`3/3` Drone gate, `<= 16`-probe greedy path shrinker, anti-masking diff checker), `src/dag.rs` (Kahn topological readiness over `qa-smoke`, `qa-pr-regression`, `qa-exploratory`), `src/graduate.rs` (`playwright-ts` + `assay-yaml`), and `src/ledger.rs` (SHA-256 hash chain).
- `crates/assay-cli/`: `Cargo.toml`, `src/main.rs`, `src/cli.rs` (`clap` non-interactive commands with `<= 400`-token `--json` envelope), `src/skills/installer.rs` (embedded `SKILL.md` templates + `SkillLinker` POSIX symlink and Windows managed-copy fallback), and `src/endpoint.rs` (`DaemonEndpoint` Unix socket under `$XDG_RUNTIME_DIR`/`/tmp` + Windows authenticated loopback TCP IPC).
- `skills/`: canonical `assay`, `assay-charter`, `assay-smoke`, `assay-regress`, `assay-explore`, `assay-verify` `SKILL.md` files.

### Phase 1B: CDP Daemon, Actionability & Zero-LLM `qa-smoke` (`Complex/Standard`)
- `crates/assay-cli/src/browser/`: `daemon.rs` (`chromiumoxide` background daemon, 15-min idle reaper, CDP `Network`/`Fetch` egress blocker, AXTree `@e1..@eN` disk serializer with DOM label fallback, optional `__ASSAY_STATE_DIGEST__()` reader, embedded `axe.min.js`) and `actionability.rs` (4-stage check: resolve, visible/enabled/pointer-events, 2-frame stable bbox, `elementFromPoint` hit-test).
- `crates/assay-cli/src/sandbox/runner.rs`: `< 5 s` `sandbox.resetCommand` + `healthUrl` probe.
- `crates/assay-cli/src/ledger/store.rs`: atomic temp-file-rename JSON writer and OS-locked append-only `ledger.jsonl`.
- 5-route local HTTP fixture web app + `assay stg walk` smoke test catching seeded HTTP 500 and uncaught JS throw faults.

### Phase 2: Grey-Box Risk Compiler & Targeted PR Regression (`Complex/Standard`)
- `crates/assay-cli/src/impact/`: `ImpactAnalyzer` backed by `tree-sitter-typescript` (if `cc`/`gcc` available in WSL2) or pure-Rust `oxc_parser`, plus OpenAPI and `config.yaml` backend path-glob diffing.
- Tier-2 declarative PO predicate & JSON-Schema wiring, anti-masking diff gate on `tests/regression/`, and `assay-charter` + `assay-regress` runs.

### Phase 3: Element-State Explorer, 3/3 Drone & Graduation (`Complex/Deep`)
- `assay stg snapshot`, `assay lead record`, OS-isolated `crates/assay-cli/src/drone/supervisor.rs` (`3/3` clean-room replay, `<= 16`-probe path shrinking, optional base-worktree counterfactual check), `assay graduate` (`playwright-ts` + `assay-yaml`), and `assay archive`.

### Phase 4: Seeded-Bug Calibration & Standalone Binary Release (`Bounded/Deep`)
- `cargo-dist` release pipeline (`linux-x64`, `linux-arm64`, `darwin-arm64`, `windows-x64`), `scripts/install.sh`, `scripts/install.ps1`, `docker/Dockerfile` (`ghcr.io/<org>/assay` with headless Chromium), and 15-to-20 seeded-bug benchmark across Claude Code, Codex CLI (`--sandbox read-only`), and OpenCode.
- Frozen Acceptance: Confirmed True-Positive Precision `>= 85%`, Drone `3/3` replay consistency `100%`, Silent assertion masking `0%`, and full token + CI compute + triage cost telemetry.

## Verification Plan

### Automated Tests (WSL2)
```bash
if [ -f "$HOME/.cargo/env" ]; then . "$HOME/.cargo/env"; fi
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="$HOME/.cache/assay-target"
cd /mnt/c/Disk/github/assay-ai

cargo test -p assay-core
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p assay-cli
cargo test --workspace --test e2e_smoke_and_drone -- --ignored
```

### Manual Verification
1. Inspect workspace root (`Cargo.toml`, `ARCHITECTURE.md`, `ROADMAP.md`) and verify `crates/assay-core/Cargo.toml` contains zero async, browser, AST, SQLite, MCP, or filesystem dependencies.
2. Run `assay init --scope project --tools agents` in a scratch repo and confirm `.agents/skills/assay*/SKILL.md` and `assay/config.yaml` match the OpenSpec 2.x layout.

## Re-plan If
1. WSL2 lacks `rustc`/`cargo` or has `rustc < 1.85.0` (incompatible with `edition = "2024"`) without authorization to install/update.
2. WSL2 lacks a Linux `chromium` or `google-chrome` binary when starting Phase 1B.
3. The 4-stage Rust CDP actionability loop shows `> 5%` flake rate on React/Next.js portals or Shadow DOM controls.
4. `cc`/`gcc` is unavailable or fails compiling `tree-sitter-typescript` in Phase 2 (fallback: `oxc_parser`).
5. Target sandbox reset exceeds `5 s` latency.
