# assay

`assay` is a standalone, zero-npm, harness-agnostic Grey-Box Neuro-Symbolic QA Engine written in Rust. Coding agents read code and specs to plan risks, explore UI transitions, and record candidate leads; the compiled `assay` binary owns state hashing, deterministic oracles, isolated `3/3` clean-room Drone replay, append-only audit logging, and merge gates.

## Installation

Zero Node.js, npm, or Python runtime prerequisites are required on the host.

### Linux and macOS (`linux-x64`, `linux-arm64`, `darwin-arm64`)

```sh
curl -fsSL https://raw.githubusercontent.com/gustavo-meilus/assay-ai/main/scripts/install.sh | sh
```

Install a specific version or preview resolved URLs first:

```sh
sh scripts/install.sh --dry-run --version v0.1.0
```

### Windows PowerShell 5.1+ (`windows-x64`)

```powershell
irm https://raw.githubusercontent.com/gustavo-meilus/assay-ai/main/scripts/install.ps1 | iex
```

Preview the download and `PATH` update plan without modifying disk:

```powershell
.\scripts\install.ps1 -DryRun -Version v0.1.0
```

### OCI Container (bundles headless Chromium)

```sh
docker pull ghcr.io/gustavo-meilus/assay:latest
docker run --rm -v "${PWD}:/workspace" ghcr.io/gustavo-meilus/assay:latest version --check --json
```

The container runs as non-root user `assay`, sets `git config --system --add safe.directory /workspace`, and includes no Node.js or npm runtime.

## Quickstart

Initialize canonical `.agents/skills/assay*/` skills and `assay/config.yaml`:

```sh
assay init --scope project --tools claude,codex,opencode
assay setup browsers --json
```

Run core v0.1.0 workflows (every agent-facing command supports `--json` capped at `<= 400` tokens):

```sh
# Zero-LLM Tier-0 smoke walk
assay stg walk --base-url http://127.0.0.1:4173 --routes /,/checkout --json

# Static diff-to-surface impact analysis
assay impact --base main --json

# Anti-masking validation across tests/regression/
assay validate --base main --json

# Process-isolated 3/3 clean-room Drone verification and regression graduation
assay drone verify lead-001 --run-dir assay/runs/pr-1 --json
assay graduate assay/runs/pr-1/verdicts/lead-001.json --format both --json
```

## v0.1.0 Capabilities

- **Modes:** `qa-smoke` (deterministic Tier-0), `qa-pr-regression` (diff impact + Tier-2 isolated checks), and `qa-exploratory` (hybrid STG frontier exploration + `3/3` Drone proof).
- **Pure kernel (`crates/assay-core`):** zero I/O, zero async, `unsafe_code = "forbid"`, compile-time role newtypes, validating `ConfirmedVerdict` deserialization (`3/3` failures, non-empty IDs, non-empty shrunk steps), and anti-masking diff checks (including whole-file deletion and block-comment assertion traps).
- **Evidence integrity:** SHA-256 hash-chained `ledger.jsonl`, live `spinner_elapsed_ms` polling for `tier1.spinner_timeout`, and bounded `<= 16`-probe greedy path shrinking.
- **Graduated specs:** standalone zero-LLM `playwright-ts` (`.spec.ts`) and `assay-yaml` outputs emitted exclusively from Drone-confirmed `3/3` verdicts.
- **Further reading:** [ARCHITECTURE.md](ARCHITECTURE.md), [ROADMAP.md](ROADMAP.md), and [benchmarks/v0.1/REPORT.md](benchmarks/v0.1/REPORT.md).

## Windows v0.1.0 Platform Support

Native Windows `assay.exe` (`windows-x64`) is scoped to offline CLI workflows in v0.1.0:

- **Supported natively on Windows:** `init`, `update`, `status`, `instructions`, `version`, `impact`, `validate`, `lead record`, `oracle eval`, `graduate`, and `archive`.
- **Requires WSL2 or `ghcr.io/gustavo-meilus/assay`:** live CDP browser and Drone execution (`browser`, `stg`, `drone`, and `setup browsers`).

## License

Dual-licensed under either of:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT License ([LICENSE-MIT](LICENSE-MIT))

at your option.
