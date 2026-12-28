# Changelog

All notable changes to `assay-ai` (CLI binary: `assay`) are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-27

Initial public release of `assay-ai`, a standalone, zero-Node, harness-agnostic Rust QA verification engine for AI coding agents.

### Added
- **Pure Rust core (`crates/assay-core`):** Zero-I/O, zero-async kernel with `unsafe_code = "forbid"`, compile-time role capability newtypes (`PlannerCtx`, `ExplorerCtx`, `OracleCtx`, `DroneCtx`, `GraduatorCtx`), hybrid `StateID` normalization and STG frontier ranking, bounded `<= 16`-probe greedy path shrinking, validating `ConfirmedVerdict` deserialization (`3/3` failures), and SHA-256 hash-chained `ledger.jsonl` verification.
- **Standalone Rust CLI & CDP daemon (`crates/assay-cli`):** Zero-MCP disk-backed CLI capped at `<= 400` tokens per `--json` stdout payload, backed by a per-session `chromiumoxide` CDP daemon with a 4-stage pure-Rust actionability guard, interactive AXTree `@e1..@eN` disk serialization, live `spinner_elapsed_ms` polling for `tier1.spinner_timeout`, and CDP external-egress blocking.
- **Three QA modes & canonical skills:** `qa-smoke` (zero-LLM Tier-0 walk), `qa-pr-regression` (diff impact + anti-masking + Tier-2 checks), and `qa-exploratory` (STG frontier exploration + clean-room `3/3` Drone verification), installed via `assay init` into `.agents/skills/assay*/` for Claude Code, Codex CLI, OpenCode, Cursor, Gemini CLI, and GitHub Copilot.
- **Anti-masking diff gate (`assay validate`):** Static protection on `tests/regression/` catching `.skip`/`.fixme` markers, deleted assertions, commented-out assertions (including block comments, inline-prefix comments, live assertions beside comments, and whole-file `git rm`).
- **Deterministic test graduation (`assay graduate`):** Emits standalone zero-LLM `playwright-ts` (`.spec.ts`) and `assay-yaml` replay specs exclusively from Drone-confirmed `3/3` verdicts.
- **Multi-OS distribution & supply-chain provenance:** Automated GitHub Release workflow building `linux-x64`, `linux-arm64`, `darwin-arm64`, and `windows-x64` (offline CLI scope in v0.1.0), `SHA256SUMS.txt`, SLSA build provenance via `actions/attest-build-provenance@v2`, standalone POSIX/PowerShell installers (`scripts/install.sh`, `scripts/install.ps1`), and non-root GHCR OCI container (`ghcr.io/gustavo-meilus/assay`) bundling headless Chromium.
- **Seeded-bug benchmark gate (`benchmarks/v0.1/REPORT.md`):** Audited across `codex`, `opencode`, and `antigravity` (`18/18` seeded-bug recall across 6 fault classes, `15/15` confirmed precision with `0` false positives, `100%` `3/3` Drone replay consistency, `0.0%` silent assertion masking; `claude` recorded as `BLOCKED` due to unavailable account with zero simulated outputs).
