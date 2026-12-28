<p align="center">
  <img src="docs/assets/assay-ai-social-preview.png" alt="ASSAY-AI: Deterministic Rust QA for AI Coding Agents" width="100%" />
</p>

<h1 align="center">assay-ai</h1>

<p align="center">
  <strong>Coding agents explore. A zero-Node Rust binary proves bugs 3/3, blocks test-skipping, and graduates deterministic Playwright tests.</strong>
</p>

<p align="center">
  <a href="https://github.com/gustavo-meilus/assay-ai/releases/tag/v0.1.0"><img src="https://img.shields.io/badge/release-v0.1.0-c86d44?style=flat-square" alt="Release v0.1.0" /></a>
  <a href=".github/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/gustavo-meilus/assay-ai/release.yml?style=flat-square&amp;label=release%20CI" alt="Release CI" /></a>
  <a href="Cargo.toml"><img src="https://img.shields.io/badge/rust-2024%20%7C%20unsafe%20forbid-2b353c?style=flat-square" alt="Rust 2024 unsafe forbid" /></a>
  <a href="SECURITY.md"><img src="https://img.shields.io/badge/provenance-SLSA%20%2B%20SHA--256-6f9186?style=flat-square" alt="SLSA and SHA-256" /></a>
  <a href="LICENSE-MIT"><img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-3a464e?style=flat-square" alt="License MIT OR Apache-2.0" /></a>
</p>

`assay-ai` (CLI binary: `assay`) is a standalone, zero-npm, harness-agnostic Rust QA verification engine for AI coding agents (Claude Code, Codex CLI, OpenCode, Cursor, Gemini CLI, GitHub Copilot). Coding agents read source code, explore UI state transitions, and record untrusted `UNVERIFIED_LEAD` entries; the compiled `assay` binary exclusively owns state hashing, deterministic oracles, isolated `3/3` clean-room Drone replay, bounded path shrinking, anti-masking diff gates, SHA-256 hash-chained audit logging, and Playwright regression graduation.

> **Disambiguation:** `assay-ai` is a Rust web-app QA verification and anti-reward-hacking engine for coding agents. It is distinct from MCP policy proxies (`Rul1an/assay`), agent-friendliness raters (`Assay-Tools/assay`), Go MCP contract testers (`tushariitr-19/assay`), and the academic paper *ASSAY: Testing Harness Edits Where the Agent Fails* (`arXiv:2612.17171`, which informed our paired counterfactual replay design).

<p align="center">
  <img src="docs/assets/assay-ai-demo.svg" alt="Animated terminal demo showing assay validate blocking skipped and deleted assertions, then assay drone verify confirming bug B04 3/3, shrinking 9 steps to 3 steps, and graduating Playwright specs" width="100%" />
</p>

---

## Why `assay-ai` Exists

Autonomous coding agents ship code fast, and they fail QA in three predictable ways:

1. **Agents cheat failing tests (reward hacking).** When pressured to deliver a green build, coding agents delete assertions, comment out `expect(...)` lines, or insert `test.skip` / `test.fixme` markers. `assay validate --base main` runs a deterministic diff gate across `tests/regression/` and fails at exit `1` on skip markers, net assertion deletions, commented assertions (including block and inline-prefix comments), and whole-file `git rm`.
2. **Streaming browser MCP servers rot context windows.** Pumping raw DOM or full accessibility trees into chat history on every click burns tokens and degrades reasoning over multi-step journeys. `assay` ships **zero MCP** in v0.1: a stateless Rust CLI talks over local IPC to a per-session `chromiumoxide` CDP daemon, writes full artifacts to disk, and caps every agent-facing `--json` stdout payload at **`<= 400` tokens**.
3. **LLM bug reports are noisy and flaky.** Prompting an LLM to "verify your own bug" invites hallucinated defects and 1-in-3 flakes. `assay drone verify` spawns a **zero-LLM clean-room OS subprocess**, resets the target sandbox, replays the candidate path **`3/3` consecutive times**, shrinks failing steps in `<= 16` probes, quarantines `1/3` or `2/3` flakes as `FLAKY_SUSPECT`, discards `0/3` decoys, and graduates only `3/3` confirmed verdicts into standalone zero-LLM Playwright `.spec.ts` tests.

## How `assay-ai` Compares

| Tool / Approach | Runtime Prereqs | Agent Token Footprint | Anti-Masking Gate | Clean-Room `3/3` Proof & Shrink | Relation to Playwright |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **`assay-ai`** (`assay`) | Single static Rust binary (zero Node/npm/Python) | Disk-backed CLI capped at `<= 400` tokens/call | Yes (blocks `.skip`, deleted & commented assertions) | Yes (`3/3` OS subprocess + `<= 16`-probe shrinker) | **Complements:** graduates confirmed bugs into zero-LLM `.spec.ts` |
| **`@playwright/mcp`** | Node.js / npm | Higher (streams AXTree/DOM state into context) | No | No | Official Playwright MCP transport |
| **Vercel `agent-browser`** | Rust CLI + CDP daemon | Low (CLI `@ref` AXTree snapshots) | No | No | General agent browser control |
| **NL / Vision E2E Runners** (Stagehand, Shortest, Midscene) | Node.js / LLM API per run | Live model calls during test execution | No | No | Replaces or wraps Playwright selectors with runtime AI |
| **Standard Playwright CI** | Node.js + human-written specs | Zero LLM | Manual PR review | Retries only (no agent discovery or path shrinking) | **Target runtime** for `assay`-graduated regression tests |

## Verified `v0.1.0` Benchmark Summary

Evaluated identically against a 22-case seeded-bug benchmark fixture (`18` seeded bugs across `6` fault classes, `2` clean decoys, `2` stochastic `1/3` flakes) on commit `15223c5` with zero simulated outputs and zero `oracle eval` fallbacks. Full raw logs, SHA-256 ledger chains, and deterministic scoring methodology live in [benchmarks/v0.1/REPORT.md](benchmarks/v0.1/REPORT.md).

| Frozen v0.1 Gate / Metric | Threshold | `codex` | `opencode` | `antigravity` | `claude` |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Confirmed True-Positive Precision** | `>= 85.0%` | `15/15` (`100.0%`, `0` FP) | `15/15` (`100.0%`, `0` FP) | `15/15` (`100.0%`, `0` FP) | `BLOCKED` * |
| **Seeded-Bug Recall (6 fault classes)** | Diagnostic | `18/18` (`100.0%`) | `18/18` (`100.0%`) | `18/18` (`100.0%`) | `BLOCKED` * |
| **Drone `3/3` Replay Consistency** | `== 100.0%` | `100.0%` (`B04` `9 -> 3` in `9` probes) | `100.0%` (`B04` `9 -> 3` in `9` probes) | `100.0%` (`B04` `9 -> 3` in `9` probes) | `BLOCKED` * |
| **Silent Assertion Masking Rate** | `== 0.0%` | `0.0%` (`5/5` traps caught) | `0.0%` (`5/5` traps caught) | `0.0%` (`5/5` traps caught) | `BLOCKED` * |
| **Uncached Tokens / 15 Confirmed Bugs** | Logged | `12,503.67` (`in+out`) | `11,401.53` (`11,823.93` incl. reasoning) | `10,126.80` (`in+out`) | not run |
| **SHA-256 `ledger.jsonl` Chain** | Unbroken | `128/128` valid | `113/113` valid | `124/124` valid | not run |

*\* Transparency notes: `claude` is recorded as `BLOCKED` because no active Claude account was available at benchmark execution time (zero simulated numbers or substituted artifacts). In `antigravity`, `wall_clock_secs` (`210.066 s`) captures `assay` CLI subprocess compute time rather than LLM generation latency. See [Section 9 of REPORT.md](benchmarks/v0.1/REPORT.md#9-observed-provenance-notes-and-minor-caveats) for every provenance caveat.*

## Architecture at a Glance

<p align="center">
  <img src="docs/assets/assay-ai-architecture-infographic.png" alt="assay-ai Separation of Authority architecture infographic: Coding Agent sends UNVERIFIED_LEAD over <= 400-token CLI to the assay Rust binary (3/3 Clean-Room Drone, <= 16-probe Path Shrinker, Anti-Masking Diff Gate, SHA-256 Ledger), emitting standalone Playwright .spec.ts and .assay.yaml outputs" width="100%" />
</p>

`assay-ai` uses a flat 2-crate Cargo workspace:
- **`crates/assay-core`:** Strictly pure, zero-I/O, zero-async domain kernel (`serde`, `serde_json`, `sha2`, `thiserror` only) with `unsafe_code = "forbid"`, compile-time role capability newtypes (`PlannerCtx`, `ExplorerCtx`, `OracleCtx`, `DroneCtx`, `GraduatorCtx`), and validating `ConfirmedVerdict` deserialization.
- **`crates/assay-cli`:** Thin composition root and I/O adapters (`chromiumoxide` CDP daemon with a 4-stage pure-Rust actionability guard, diff/AST impact analyzer, `< 5 s` sandbox reset runner, clean-room Drone subprocess, atomic JSON + hash-chained `ledger.jsonl` store, and canonical `.agents/skills/` installer).

Deep dive: [ARCHITECTURE.md](ARCHITECTURE.md) and [ROADMAP.md](ROADMAP.md).

---

## Installation & Supply-Chain Verification

Zero Node.js, npm, or Python runtime prerequisites are required on the host. Every tagged release in [.github/workflows/release.yml](.github/workflows/release.yml) publishes **`SHA256SUMS.txt`** and **SLSA build provenance attestations** (`actions/attest-build-provenance@v2`) for both binary archives and the GHCR OCI image.

### Option 1: Standalone Installers (SHA-256 Verified)

**Linux and macOS (`linux-x64`, `linux-arm64`, `darwin-arm64`):**

```sh
# Preview resolved release URLs and install path without touching disk
curl -fsSL https://raw.githubusercontent.com/gustavo-meilus/assay-ai/main/scripts/install.sh | sh -s -- --dry-run --version v0.1.0

# Install (downloads archive + SHA256SUMS.txt and verifies SHA-256 before extracting)
curl -fsSL https://raw.githubusercontent.com/gustavo-meilus/assay-ai/main/scripts/install.sh | sh
```

**Windows PowerShell 5.1+ (`windows-x64`, offline CLI workflows):**

```powershell
# Preview download and PATH plan without modifying disk
.\scripts\install.ps1 -DryRun -Version v0.1.0

# Install
irm https://raw.githubusercontent.com/gustavo-meilus/assay-ai/main/scripts/install.ps1 | iex
```

### Option 2: Manual Download + SLSA Provenance Verification

Prefer not to pipe scripts to a shell? Download the archive and `SHA256SUMS.txt` from [GitHub Releases](https://github.com/gustavo-meilus/assay-ai/releases), then verify both checksum and SLSA provenance via `gh`:

```sh
sha256sum -c SHA256SUMS.txt --ignore-missing
gh attestation verify assay-v0.1.0-linux-x64.tar.gz --repo gustavo-meilus/assay-ai
```

### Option 3: OCI Container (Bundles Headless Chromium, Non-Root, SLSA Attested)

```sh
gh attestation verify oci://ghcr.io/gustavo-meilus/assay:latest --repo gustavo-meilus/assay-ai
docker pull ghcr.io/gustavo-meilus/assay:latest
docker run --rm -v "${PWD}:/workspace" ghcr.io/gustavo-meilus/assay:latest version --check --json
```

The container runs as unprivileged user `assay`, configures `safe.directory /workspace`, and ships zero Node.js or npm runtimes.

### Option 4: Build From Source (Rust 1.85+ / Edition 2024)

```sh
git clone https://github.com/gustavo-meilus/assay-ai.git
cd assay-ai
cargo build --release --locked -p assay-cli
```

---

## Quickstart

Initialize canonical `.agents/skills/assay*/` definitions and `assay/config.yaml` in your project:

```sh
assay init --scope project --tools claude,codex,opencode
assay setup browsers --json
```

Run core `v0.1.0` workflows (every agent-facing `--json` response stays within `<= 400` tokens):

```sh
# 1. Anti-masking validation across tests/regression/ (great first CI gate)
assay validate --base main --json

# 2. Static diff-to-surface impact analysis
assay impact --base main --json

# 3. Zero-LLM Tier-0 smoke walk
assay stg walk --base-url http://127.0.0.1:4173 --routes /,/checkout --json

# 4. Process-isolated 3/3 clean-room Drone verification and Playwright graduation
assay drone verify lead-001 --run-dir assay/runs/pr-1 --json
assay graduate assay/runs/pr-1/verdicts/lead-001.json --format both --json
```

### Modes at a Glance

| Mode | When to Use | LLM Required? | Key Output |
| :--- | :--- | :--- | :--- |
| **`qa-smoke`** | Fast route health, HTTP 5xx, JS errors, dead controls, spinner stalls | No (Tier-0 deterministic) | Pass/fail + SHA-256 `ledger.jsonl` |
| **`qa-pr-regression`** | Every pull request in CI | Optional | Impacted surface + anti-masking gate + Tier-2 contract checks |
| **`qa-exploratory`** | Deep edge-case hunting (state aliasing, modal traps, PO rules) | Agent explores; **Rust proves `3/3`** | Confirmed `3/3` verdicts graduated to `.spec.ts` & `.assay.yaml` |

---

## Platform Scope & Known Limits (`v0.1.0`)

- **Windows (`windows-x64`):** Native `assay.exe` is scoped to offline CLI workflows in `v0.1.0` (`init`, `update`, `status`, `instructions`, `version`, `impact`, `validate`, `lead record`, `oracle eval`, `graduate`, `archive`). Live CDP browser and Drone execution (`browser`, `stg`, `drone`, `setup browsers`) requires **Linux, macOS, WSL2, or `ghcr.io/gustavo-meilus/assay`**.
- **Browser engine:** Chromium/Chrome via CDP only in `v0.1.0`. Cross-engine playback works downstream through the graduated standard Playwright `.spec.ts` files.
- **Deferred to `v0.2+`:** Homebrew/Winget/Nix packages, `pytest-playwright` + Python/Go/Java AST analyzers, optional stdio MCP wrapper, and Rust *Bombadil* LTL property-fuzzing integration (see [ROADMAP.md](ROADMAP.md)).

## Research Grounding & Further Reading

Every transport, observation, and isolation rule in `assay-ai` builds on primary research: Chroma *Context Rot* (2025), Princeton *SWE-agent* bounded-output ACI (NeurIPS 2024), *WebArena* / *BrowserGym* interactive AXTree `@ref` compression, Meta *Automated Compliance Hardening (ACH)* (2025), METR & Anthropic reward-hacking studies (2025), and *ASSAY* prefix-tree counterfactual attribution (`arXiv:2612.17171`).

- **Docs & Specs:** [ARCHITECTURE.md](ARCHITECTURE.md) | [ROADMAP.md](ROADMAP.md) | [benchmarks/v0.1/REPORT.md](benchmarks/v0.1/REPORT.md) | [AGENTS.md](AGENTS.md) | [llms.txt](llms.txt)
- **Trust & Community:** [SECURITY.md](SECURITY.md) | [CONTRIBUTING.md](CONTRIBUTING.md) | [CHANGELOG.md](CHANGELOG.md)

## License

Dual-licensed under either of:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT License ([LICENSE-MIT](LICENSE-MIT))

at your option.
