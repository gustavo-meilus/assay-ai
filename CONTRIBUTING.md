# Contributing to `assay-ai`

Contributions are welcome, especially bug reports with minimal reproducers, deterministic oracle improvements, anti-masking edge cases, and documentation fixes.

Before making architectural or contract changes, read [AGENTS.md](AGENTS.md), [ARCHITECTURE.md](ARCHITECTURE.md), [ROADMAP.md](ROADMAP.md), and [benchmarks/v0.1/REPORT.md](benchmarks/v0.1/REPORT.md).

## Core Invariants (Non-Negotiable)

1. **Keep `crates/assay-core` strictly pure and zero-I/O.** Allowed dependencies are `serde`, `serde_json`, `sha2`, and `thiserror` only. Do not add async, filesystem, browser, AST, SQLite, or MCP crates to `assay-core`.
2. **Preserve strict workspace lints:** `unsafe_code = "forbid"`, Clippy `all` + `pedantic`, `unwrap_used = "deny"`, `expect_used = "deny"`, and concise functions (`<= 100` lines).
3. **Preserve authority boundaries:** Keep compile-time role newtypes (`PlannerCtx`, `ExplorerCtx`, `OracleCtx`, `DroneCtx`, `GraduatorCtx`), validating `ConfirmedVerdict` deserialization (`3/3` failures, non-empty trimmed IDs, non-empty shrunk steps), the `<= 400`-token stdout cap on agent-facing `--json` payloads, and zero Node.js/npm/Python prerequisites for the compiled binary.
4. **Never weaken regression tests or anti-masking checks.** PRs that skip, comment out, or delete assertions under `tests/regression/` without explicit justification will be rejected.

## Local Development & Verification

Run Rust checks on Linux/macOS or inside WSL2 on Windows (keeping `CARGO_TARGET_DIR` on Linux ext4, never under `/mnt/c`):

```sh
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release --locked -p assay-cli
```

If you modify installer scripts:

- POSIX (`scripts/install.sh`): run `sh -n scripts/install.sh`, `bash -n scripts/install.sh`, `sh scripts/install.sh --dry-run --version v0.1.0`, and confirm file mode `100755` (`git ls-files -s scripts/install.sh`).
- Windows (`scripts/install.ps1`): parse with `[System.Management.Automation.Language.Parser]::ParseFile(...)` (`0` errors) and verify `-DryRun` and `-WhatIf`.

## AI-Assisted Contributions Policy

You may use coding agents (Claude Code, Codex CLI, OpenCode, Cursor, Gemini CLI, Copilot) while developing PRs, provided you follow three rules:

- **Own every line:** You must understand, review, and locally verify all submitted code and tests.
- **No drive-by AI slop:** Unverified, bloated, or generic LLM-generated PRs and speculative refactors will be closed without review.
- **Disclose AI assistance in the PR template:** Indicate which parts were AI-assisted and how you tested them.

## Licensing

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in `assay-ai` is dual-licensed under the Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE)) and the MIT License ([LICENSE-MIT](LICENSE-MIT)), without any additional terms or conditions.
