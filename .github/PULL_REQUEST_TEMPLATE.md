## Summary

- What problem does this PR solve?
- Link related issue(s): Closes #

## Verification

- [ ] `cargo clippy --workspace --all-targets -- -D warnings` passes
- [ ] `cargo test --workspace` passes
- [ ] `crates/assay-core` remains strictly pure and zero-I/O (no async, FS, browser, AST, SQLite, or MCP deps)
- [ ] Agent-facing `--json` stdout payloads stay within `<= 400` tokens
- [ ] No assertions in `tests/regression/` were skipped, commented out, or deleted without explicit review
- [ ] Newly authored Markdown/prose contains zero U+2014 em dashes

## AI Assistance Disclosure

- [ ] Human-authored only
- [ ] AI-assisted (every changed line was reviewed and locally verified by the author)
