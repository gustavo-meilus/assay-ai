# AGENTS.md

Operational invariants and verified toolchain guidance for `assay` (`C:\Disk\github\assay-ai`, WSL2 path `/mnt/c/Disk/github/assay-ai`).

Before architectural decisions, contract changes, or material-risk reviews, read `ARCHITECTURE.md`, `ROADMAP.md`, and `benchmarks/v0.1/REPORT.md`. Do not duplicate those documents here.

## Core Purity & Security Invariants

- **`crates/assay-core/Cargo.toml` purity:** Keep `assay-core` strictly pure and zero-I/O (`serde`, `serde_json`, `sha2`, `thiserror` only). Do not add async, filesystem, browser, AST, SQLite, or MCP dependencies.
- **Workspace lints:** Preserve `unsafe_code = "forbid"`, Clippy `all` and `pedantic`, `unwrap_used = "deny"`, and `expect_used = "deny"`. Keep functions concise (`<= 100` lines to satisfy `too_many_lines`).
- **Authority boundaries:**
  - Preserve compile-time role newtypes (`PlannerCtx`, `ExplorerCtx`, `OracleCtx`, `DroneCtx`, `GraduatorCtx`).
  - Keep validating deserialization on `ConfirmedVerdict` (`3/3` failures, non-empty trimmed `lead_id` and `oracle_id`, non-empty `shrunk_steps`).
  - Keep all agent-facing `--json` stdout payloads within the `<= 400`-token ceiling.
  - Preserve the anti-masking gate on `tests/regression/`, covering whole-file `git rm` (`--- a/...` to `+++ /dev/null`), real `git diff` context-line block comments, inline-prefix comments, live assertions beside comments, and removed `-- ` lines inside hunks.
  - Keep zero Node.js, npm, or Python runtime prerequisites for the compiled `assay` binary.
- **Platform scope (v0.1.0 baseline):** Native `windows-x64` `assay.exe` supports offline CLI workflows only (`init`, `update`, `status`, `instructions`, `version`, `impact`, `validate`, `lead record`, `oracle eval`, `graduate`, `archive`). Live CDP/Drone execution (`browser`, `stg`, `drone`, `setup browsers`) requires Linux/macOS, WSL2, or `ghcr.io/gustavo-meilus/assay`.

## WSL2 Rust, Chromium, & Docker Toolchain

Run `cargo`, `git`, POSIX shell checks, and `docker` inside WSL2 at `/mnt/c/Disk/github/assay-ai` with:

```sh
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="$HOME/.cache/assay-target"
export LD_LIBRARY_PATH="$HOME/.cache/assay/syslibs/usr/lib/x86_64-linux-gnu:$LD_LIBRARY_PATH"
```

- **Filesystem placement:** Keep `CARGO_TARGET_DIR` on Linux ext4 (`$HOME/.cache/assay-target`) and Linux Unix domain sockets under `$XDG_RUNTIME_DIR` or `/tmp` (never under `/mnt/c`).
- **Headless Chromium in WSL2:** Uses the cached Chromium binary paired with extracted system libraries under `~/.cache/assay/syslibs`.
- **DrvFs executable bits:** After editing POSIX scripts such as `scripts/install.sh`, verify mode `100755` with `git ls-files -s scripts/install.sh` (restore via `git update-index --chmod=+x scripts/install.sh` if DrvFs cleared it).
- **Headless agent CLI stdin:** Close stdin (`stdin=DEVNULL` or `< /dev/null`) when invoking `codex exec` or `opencode run` to avoid hanging on stdin.
- **Verified check commands:**
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
  - `cargo build --release` (confirm `$HOME/.cache/assay-target/release/assay` mtime is newer than every file under `crates/`)
  - `sh -n scripts/install.sh` and `bash -n scripts/install.sh` and `sh scripts/install.sh --dry-run --version v0.1.0`
  - `docker build -f docker/Dockerfile -t ghcr.io/gustavo-meilus/assay:v0.1.0-local .` (includes `git config --system --add safe.directory /workspace` for bind mounts as non-root user `assay`)

## Windows PowerShell 5.1 Interop & `.ps1` Hygiene

- **Chaining & quoting:** Do not use `&&` or `||` outside quotes in Windows PowerShell 5.1. Do not rely on inner double quotes surviving `wsl.exe -e bash -lc '...'`. Pass multi-line WSL2 scripts via base64-encoded `python3`:

```powershell
$b64 = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($py))
wsl.exe -e python3 -c "import base64,sys; exec(base64.b64decode(sys.argv[1]))" $b64
```

- **Script contract:** Target `#Requires -Version 5.1` and `Set-StrictMode -Version 3.0` in `.ps1` scripts. Guard state-changing or networked installer paths with `if ($DryRun -or $WhatIfPreference)` before temp-dir creation or downloads. Remember PowerShell uses backtick `` ` `` (not `\`) for string escaping, so `\\` inside double quotes passes verbatim to .NET regex engines.
- **Verification:** Validate `.ps1` edits on Windows with `[System.Management.Automation.Language.Parser]::ParseFile(...)` (`0` errors) plus `-DryRun` and `-WhatIf`.

## Git, Release, & Prose Boundaries

- Never run `git push`, `git tag`, `gh repo create`, or other external mutations without explicit user confirmation.
- Keep newly generated Markdown and prose free of U+2014 em dashes.
