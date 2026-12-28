# Security Policy

## Reporting a Vulnerability

Please do not open public GitHub issues for suspected security vulnerabilities (including sandbox bypasses, CDP egress-blocklist escapes, installer script flaws, or anti-masking bypasses).

Use GitHub's **Private Vulnerability Reporting** (Security Advisories) on `gustavo-meilus/assay-ai`:

- Navigate to the repository's **Security** tab -> **Advisories** -> **Report a vulnerability**.
- Include the affected version (`assay version --json`), OS/runtime (`linux-x64`, `linux-arm64`, `darwin-arm64`, `windows-x64`, WSL2, or OCI), reproduction steps, and impact assessment.

Maintainers aim to acknowledge private reports within 72 hours and coordinate a fix before public disclosure.

## Supported Versions

| Version | Supported | Notes |
| :--- | :--- | :--- |
| `0.1.x` | Yes | Current v0.1 baseline (`windows-x64` scoped to offline CLI workflows; live CDP requires Linux, macOS, WSL2, or OCI) |

## Supply-Chain Verification

Every tagged release published by [.github/workflows/release.yml](.github/workflows/release.yml) ships two independent verification layers:

1. **SHA-256 Checksums (`SHA256SUMS.txt`):** Verified automatically by `scripts/install.sh` and `scripts/install.ps1`, or manually with `sha256sum -c SHA256SUMS.txt`.
2. **SLSA Build Provenance Attestations (`actions/attest-build-provenance@v2`):** Signed via GitHub Actions OIDC for release archives, `SHA256SUMS.txt`, and the GHCR OCI image.

Verify downloaded release artifacts with the GitHub CLI (`gh`):

```sh
gh attestation verify assay-v0.1.0-linux-x64.tar.gz --repo gustavo-meilus/assay-ai
gh attestation verify SHA256SUMS.txt --repo gustavo-meilus/assay-ai
```

Verify the OCI container image before running it:

```sh
gh attestation verify oci://ghcr.io/gustavo-meilus/assay:latest --repo gustavo-meilus/assay-ai
```

## Runtime Security Model

`assay-ai` enforces defense in depth across agent-assisted QA runs:

- **Memory safety & lints:** Workspace-wide `unsafe_code = "forbid"`, `unwrap_used = "deny"`, and `expect_used = "deny"`.
- **Pure kernel isolation:** `crates/assay-core` performs zero I/O, zero async execution, zero network calls, and zero subprocess execution.
- **Strict authority separation:** Coding agents operate read-only and can only record `UNVERIFIED_LEAD` entries. Confirming defects requires `assay drone verify`, a zero-LLM clean-room OS child process enforcing `3/3` consecutive replays.
- **CDP external-egress blocking:** Live browser sessions block outbound network requests to disallowed external hosts to prevent accidental mutation of production services.
- **Tamper-evident audit ledger:** Run events append to a SHA-256 hash-chained `ledger.jsonl` verifiable offline.
- **Non-root container execution:** `ghcr.io/gustavo-meilus/assay` runs as unprivileged user `assay` with zero Node.js or npm runtime installed.
