# `assay` v0.1 Architecture Specification

`assay` is a standalone, zero-npm, harness-agnostic **Grey-Box Neuro-Symbolic QA Engine** compiled as a single static Rust binary and distributed to AI coding agents (Claude Code, Codex CLI, OpenCode, Cursor, Gemini CLI, GitHub Copilot) through OpenSpec 2.x's canonical `.agents/skills/` layout.

## 1. Governing Invariant: Strict Separation of Authority

Coding agents read source code, diffs, schemas, and Product Owner (PO) definitions to plan risks, traverse element transitions, and record untrusted `UNVERIFIED_LEAD` records via read-only CLI commands.

The compiled `assay` binary exclusively owns:
- Deterministic hybrid `StateID` hashing and State Transition Graph (STG) normalization.
- Ephemeral sandbox resets and native CDP external-egress blocking.
- Tier-1, Tier-2, and Tier-3 oracle verdicts over raw captured artifacts.
- Process-isolated `3/3` clean-room Drone verification and bounded path shrinking.
- Tamper-evident, SHA-256 hash-chained `ledger.jsonl` audit logging.
- Anti-masking checks on `tests/regression/` and deterministic regression test graduation.

## 2. Empirical AI Efficiency Foundation

Every transport, observation format, oracle rule, and containment boundary is grounded in primary research:

| Concern | Primary Evidence | Architectural Rule in `assay` v0.1 |
| :--- | :--- | :--- |
| **Context Rot & Bounded Output** | Chroma (*"Context Rot: How Increasing Input Tokens Impacts LLM Performance"*, Hong, Troynikov, & Huber, July 2025, [research.trychroma.com/context-rot](https://research.trychroma.com/context-rot), [github.com/chroma-core/context-rot](https://github.com/chroma-core/context-rot)); Princeton *SWE-agent* bounded-output ACI (Yang et al., NeurIPS 2024, [arXiv:2405.15793](https://arxiv.org/abs/2405.15793)) | Cap every `assay ... --json` stdout response at `<= 400` tokens. Persist raw AXTree snapshots, HAR logs, console traces, and screenshots to `assay/runs/<run-id>/artifacts/` and return file-path pointers plus compact state deltas (`StateID`, top `K <= 10` ranked unexplored edges, tripped oracle IDs). |
| **AXTree `@ref` vs. Raw DOM & Vision** | *WebArena* (Zhou et al., ICLR 2024, [arXiv:2307.13854](https://arxiv.org/abs/2307.13854)); *BrowserGym* (Chezelles et al., Dec 2024, [arXiv:2412.05467](https://arxiv.org/abs/2412.05467)) | Use interactive-filtered Accessibility Trees with deterministic short handles (`@e1..@eN`), achieving `3x` to `10x+` compression vs. raw HTML (`20k` to `100k+` tokens) without vision coordinate drift. Synthesize fallback labels (`data-testid`, `aria-label`, `name`, `placeholder`, `title`) and invoke screenshots only on exception triggers (`<canvas>`, unlabeled interactive boxes, bounding-box overlap). |
| **Disk-Backed CLI vs. Streaming MCP & Zero-Node Engine** | Comparative benchmarks of disk-backed browser CLIs vs. `@playwright/mcp` (`4x` to `10x` lower multi-step token cost); Vercel Labs [`agent-browser`](https://github.com/vercel-labs/agent-browser) pure-Rust CLI + CDP daemon; `playwright-rs` packaging inspection (`playwright-driver` bundles a ~70 MB Node.js binary) | Ship **zero MCP** (`no rmcp` crate, no `assay mcp serve`) in v0.1. Run a stateless CLI talking over local IPC to a per-session `chromiumoxide` CDP daemon (`< 1 ms` CLI IPC dispatch, 100% Node-free execution). |
| **Independent Catching Oracles** | Meta *Automated Compliance Hardening (ACH)* (*"Mutation-Guided LLM-based Test Generation at Meta"*, Foster, Gulati, Harman et al., Jan 2025, [arXiv:2501.12862](https://arxiv.org/abs/2501.12862)) | Enforce Tier-A vs. Tier-B separation: mine source code (Tier B) only for reachability and branch guards; derive expected behavior strictly from Tier A (PO predicates, OpenAPI/JSON schemas, Tier-1 invariants, base-vs-PR differential outcomes). |
| **Prefix-Tree Attribution & State Extractors** | *ASSAY* (*"ASSAY: Testing Harness Edits Where the Agent Fails"*, Meng et al., Dec 2026, [arXiv:2612.17171](https://arxiv.org/abs/2612.17171)); Antithesis *Bombadil* browser state extractors | Represent states using normalized affordances plus optional `window.__ASSAY_STATE_DIGEST__()` JSON projections; support paired base-vs-PR counterfactual replay at exact diverging STG transitions rather than noisy end-of-run scores. |
| **Anti-Reward-Hacking Isolation** | METR (2025) and Anthropic (*"From shortcuts to sabotage: natural emergent misalignment from reward hacking"*, 2025); OpenAI [`codex`](https://github.com/openai/codex) (`codex-rs`) OS-enforced sandbox profiles | Run Explorers read-only (`UNVERIFIED_LEAD` only). Confirm defects solely via `assay drone verify`, a zero-LLM clean-room OS child process enforcing `3/3` replay, hash-chained `ledger.jsonl` writes, and an anti-masking gate blocking `.skip`, `.fixme`, or deleted assertions in `tests/regression/`. |

## 3. Minimum-Sufficient 2-Crate Rust Architecture

Guided by minimal engineering complexity, pure-core isolation, shallow flow control (default conditional nesting depth `<= 1`), and zero OOP inheritance, `assay` uses a flat **2-crate Cargo workspace**:

```mermaid
flowchart LR
    subgraph PureKernel["crates/assay-core (Zero I/O, Zero Async, Pure Functions)"]
        Comp["Component Structs: StateNode and StepCapture"]
        Ext["Extension Facets: BTreeMap of FacetKind to FacetPayload"]
        Role["Role Newtypes: PlannerCtx, ExplorerCtx, DroneCtx, GraduatorCtx"]
        Tables["Static Extension Slices: Workflows, Oracles, Graduators"]
    end

    subgraph ThinAdapters["crates/assay-cli (Composition Root and Thin I/O Bundles)"]
        Main["main.rs (Explicit Composition Root)"]
        Skills["skills/ (.agents/skills Installer)"]
        Impact["impact/ (git diff and AST Extractor)"]
        Browser["browser/ (Per-Session chromiumoxide CDP Daemon)"]
        Sandbox["sandbox/ (Under-5s Reset Command Runner)"]
        Drone["drone/ (Clean-Room 3/3 Subprocess and Shrinker)"]
        Ledger["ledger/ (Atomic JSON and Hash-Chained JSONL)"]
    end

    Main --> Skills
    Main --> Impact
    Main --> Browser
    Main --> Sandbox
    Main --> Drone
    Main --> Ledger

    Impact --> PureKernel
    Browser --> PureKernel
    Drone --> PureKernel
    Ledger --> PureKernel
```

### 3.1 Extensibility Pattern Mapping (Zero Ceremony)

| Classic Pattern | Rust Realization in `assay` v0.1 | Complexity Eliminated |
| :--- | :--- | :--- |
| **Component Pattern** (Nystrom) | `StateNode` and `StepCapture` are flat, immutable value structs composing orthogonal fields (`RouteKey`, `Vec<Affordance>`, `BTreeMap<String, String>` digest, `Option<String>` overlay, `TelemetrySummary`). | Avoids monolithic page structs and runtime ECS registries or cross-component mutable pointers. |
| **Extension Object** (Gamma) | Lazy `facets: BTreeMap<FacetKind, FacetPayload>` using a closed `FacetKind` enum (`AxeViolations`, `OpenApiDrift`, `DbRowDiff`, `ScreenshotPath`, `BaseBranchOutcome`). | Keeps default turn payloads compact without `Any` downcasting, reflection, or dynamic `TypeMap` indirection. |
| **Role Object** (Bäumer et al.) | Zero-cost capability newtypes (`PlannerCtx<'a>`, `ExplorerCtx<'a>`, `DroneCtx<'a>`, `GraduatorCtx<'a>`) wrapping `&'a RunIdentity`. `ConfirmedVerdict` keeps private fields constructible only inside `assay_core::verify::confirm_three_of_three`. | Prevents Explorers from confirming bugs or graduating specs at compile time, with zero decorator inheritance chains. |
| **Microkernel & Extension Points** (Richards / Eclipse) | Narrow contracts (`ImpactAnalyzer`, `OracleEvaluator`, `Graduator`) registered as compile-time static slices (`&[...]`) in `assay-cli`. Per-oracle error boundaries isolate faulty Tier-2 predicates so Tier-1 detection never aborts. | Supports lazy metadata inspection (`assay status --json`) and fault isolation without XML manifests or OSGi registries. |
| **Bundles** (OSGi / Modular Monolith) | Workspace `Cargo.toml` isolates pure `assay-core` (forbidding `tokio`, `chromiumoxide`, `tree-sitter`, and `std::fs`) from `pub(crate)` adapter modules in `assay-cli`. External repo integration uses declarative `assay/config.yaml` hooks. | Guarantees fast deterministic core tests and one static executable; defers dynamic `.wasm` WIT bundles to v0.2+ if third-party binary plugins become necessary. |

### 3.2 End-to-End Runtime & Verification Sequence

```mermaid
sequenceDiagram
    participant Agent as "Coding Agent (Read-Only CLI)"
    participant CLI as "assay CLI"
    participant Daemon as "Per-Session CDP Daemon"
    participant App as "Sandbox App and Under-5s Reset Hook"
    participant Drone as "assay drone verify (Isolated Subprocess)"
    participant Disk as "assay/runs/<id>/ and tests/generated/"

    Agent->>CLI: assay impact --base main --json
    CLI-->>Agent: Bounded JSON (<=400 tokens)
    Agent->>CLI: assay browser open /checkout --session exp1 --json
    CLI->>Daemon: Local IPC (Unix socket or loopback TCP)
    Daemon->>App: CDP Navigate, Egress Blocklist, AXTree, optional Digest
    Daemon->>Disk: Write @ref YAML snapshot and append hash-chained ledger.jsonl
    Daemon-->>CLI: StateID, artifact path, top unexplored STG edges
    CLI-->>Agent: Bounded JSON delta
    Agent->>CLI: assay lead record --seq 14 --oracle tier2.total_mismatch --json
    CLI->>Disk: Write leads/lead-001.json (UNVERIFIED_LEAD)
    Agent->>CLI: assay drone verify lead-001 --json
    CLI->>Drone: Spawn zero-LLM clean-room OS subprocess
    loop 3 Consecutive Clean-Room Replays
        Drone->>App: Run config.yaml resetCommand (<5s) and healthUrl probe
        Drone->>App: Fresh browser context replay and pure oracle eval
    end
    Drone->>App: Bounded greedy path shrink (<= 16 probes)
    Drone->>Disk: Write verdicts/verdict-001.json (CONFIRMED 3/3) and append ledger.jsonl
    CLI->>Disk: assay graduate verdict-001 -> tests/generated/checkout-lead-001.spec.ts
```

## 4. Principal Algorithmic & Complexity Contracts

| Function (`assay-core`) | Worst-Case Time | Auxiliary Space | Input `N` & Governing Assumptions |
| :--- | :--- | :--- | :--- |
| `stg::normalize_and_hash_state` | `O(N log U + D log D)` | `O(U + D)` | `N` = raw interactive AXTree node count; `U <= N` = distinct normalized control templates after `Zero \| One \| Many` bucketing; `D` = `GreyBoxStateDigest` key count. |
| `stg::rank_frontier_edges` | `O(E log E)` | `O(E)` | `E` = outgoing candidate edges scored by `Novelty * PrImpactWeight`, capped at `max_states_per_route = 15`. |
| `dag::resolve_ready_artifacts` | `O(V + E)` | `O(V)` | Kahn's topological sort over `V` schema artifacts and `E` `requires` edges (`qa-smoke`, `qa-pr-regression`, `qa-exploratory`); returns deterministic cycle errors. |
| `shrink::next_delta_candidate` | `O(L)` per step | `O(L)` | `L` = failing transition path length. Clean-room replay probes are strictly bounded to `<= min(2 * L, 16)` (avoiding `O(L^2)` worst-case `ddmin` blowups in CI). |
| `ledger::verify_hash_chain` | `O(M * B)` | `O(B)` | Streaming SHA-256 verification across `M` ledger records of maximum serialized byte length `B`. |

## 5. Six Mechanical Gap-Mitigation Heuristics

1. **Hybrid State Signature (State Aliasing)**: `StateID = SHA256(NormalizedRoute + ActiveOverlay + SortedNormalizedAffordances + GreyBoxStateDigest)`. Visually identical screens with divergent backend state produce distinct node hashes when `window.__ASSAY_STATE_DIGEST__()` is exposed (with `{}` fallback when absent).
2. **Equivalence-Class & Cardinality Normalization (State Explosion)**: Strip transient UUIDs, ISO timestamps, currency values, and transient toasts; collapse repeated sibling controls into `Zero | One | Many` buckets; cap distinct states per route at `15` per run; rank candidate edges by `Novelty * PrImpactWeight`.
3. **Source-vs-Spec Authority Hierarchy (Self-Confirmation Bias)**:
   - **Tier A (Authoritative Truth)**: PO acceptance predicates, OpenAPI/JSON schemas, accessibility/security invariants, and base-branch behavior (unless the PR declares an intentional breaking change).
   - **Tier B (Untrusted Implementation)**: Source code mined strictly to uncover reachable states, flags, and branch guards, never to rationalize broken behavior against Tier A.
4. **Skeptical Verification & 3/3 Drone Gate (Hallucinations & Flakes)**:
   - **Tier 1 (Zero-Config Hard Faults)**: Uncaught JS exceptions, HTTP 5xx, unexpected 4xx, dead primary controls (zero DOM, network, or digest delta), spinner stalls `> 10 s`, focus traps, and critical `axe-core` violations.
   - **Tier 2 (Grey-Box & PO Contracts)**: PO predicate failures, OpenAPI/schema drift, DB/UI read-after-write mismatches, and base-vs-PR differential regressions.
   - **Tier 3 (Advisory Visual/UX Leads)**: Tagged `ADVISORY`, strictly excluded from failure rates and merge gates.
   - Clean-room Drone verdicts: `3/3` failures = `CONFIRMED` (triggers bounded path shrinking and graduation); `1/3` or `2/3` = `FLAKY_SUSPECT`; `0/3` = auto-discarded.
5. **Disk-Backed Bounded-Context Budget (Context Rot & Token Burn)**: Disk-backed CLI transport only (zero MCP in v0.1), `<= 400`-token stdout budget, bounded Explorer state window (last 10 to 15 transitions plus top `K <= 10` unexplored edges), 40-step sub-charter cap, and exception-only screenshot routing.
6. **OS Sandbox First, Anti-Masking Hooks Second (Blast Radius & Silent Regressions)**: Read-only mounts and tool allowlists for Explorers, CDP external-egress blocking against production hosts, immutable hash-chained `ledger.jsonl`, and deterministic diff/AST validation rejecting `.skip`, `.fixme`, or assertion deletions under `tests/regression/`.

## 6. Cross-Platform & WSL2 Runtime Contracts

1. **WSL2 Build Placement**: Run all `cargo` and `rustc` commands inside WSL2 against `/mnt/c/Disk/github/assay-ai`, sourcing `$HOME/.cargo/env` (or prepending `$HOME/.cargo/bin` to `PATH`) and setting `CARGO_TARGET_DIR="$HOME/.cache/assay-target"` so build artifacts remain on fast Linux ext4 instead of `/mnt/c`.
2. **Linux/WSL2 Daemon Socket Location**: Store per-session CDP daemon Unix domain sockets strictly under `$XDG_RUNTIME_DIR/assay` or `/tmp/assay-<uid>` (never under `/mnt/c`, where DrvFs Unix socket semantics can fail).
3. **Testable Windows Abstractions**: Keep Windows-specific behaviors isolated behind clean, platform-neutral traits/enums so both POSIX and Windows code paths execute under Linux `cargo test`:
   - `SkillLinker`: POSIX symlink strategy vs. Windows managed-copy fallback (used when `SeCreateSymbolicLinkPrivilege` is absent).
   - `DaemonEndpoint`: Unix domain socket endpoint vs. Windows authenticated loopback TCP (`127.0.0.1:<port>` with per-session random bearer token validation).
4. **Phase-2 AST Backend Selection**: Keep `tree-sitter-typescript` behind the `ImpactAnalyzer` seam when a Linux C compiler (`cc`/`gcc`) is available in WSL2; otherwise fall back immediately to pure-Rust `oxc_parser` behind the same `ImpactAnalyzer` contract.

## 7. Pure-Rust CDP Actionability Guard (Phase 1B)

To stay 100% Node-free without `playwright-driver`, clicking or filling an `@ref` executes a bounded 4-stage Rust actionability loop before dispatching CDP input events:
1. **Node Resolution**: Resolve `@eN` to a live CDP `backendNodeId` / `objectId`.
2. **Visibility & Interactability**: Check computed visibility, non-zero bounding box, `enabled` state, and `pointer-events != none`.
3. **2-Frame Stability**: Confirm the element bounding box matches across two consecutive animation frames.
4. **Hit-Test Target**: Verify `document.elementFromPoint(cx, cy)` hits the target node or its descendant before dispatching mouse/keyboard input.

## 8. Workspace Data Layout & Scope Boundaries

Target repositories initialized via `assay init` contain only declarative state and skill definitions (zero engine code or npm lockfiles):
- `.agents/skills/assay*/SKILL.md` (single canonical tree, linked into `.claude/skills/`, `.opencode/skills/`, `.cursor/skills/`, `.gemini/skills/`, `.github/skills/`, or used natively by `codex`).
- `assay/config.yaml`, `assay/stg/stg.json`, `assay/stg/invariants.yaml`, and `assay/runs/<run-id>/` (`charter.json`, `leads/`, `verdicts/`, `artifacts/`, hash-chained `ledger.jsonl`).
- `tests/smoke/`, `tests/regression/` (human-owned, anti-masking protected), and `tests/generated/` (Drone-confirmed graduated regression candidates).

**Zero SQLite in v0.1**: Persist all records via atomic temp-file-rename JSON writes and OS-locked append-only `ledger.jsonl`.
**Deferred to v0.2** (gated on Phase-4 seeded-bug benchmark): `assay preset`, multi-repo `assay store`, `assay schema fork`, extra `custom` profile workflows, `pytest-playwright` and Python/Go/Java AST grammars, `assay upgrade`, Homebrew/Winget/Nix submissions, optional `rmcp` server, and Rust *Bombadil* LTL property-fuzzing integration.
