# Rust Static Analysis Review - 2026-12-10

## Executive Summary
- **Health Score**: 9/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 1
- **Estimated Remediation Effort**: 0.5 hours
- **Evidence Commands Run**: `rustc --version`; `cargo --version`; `cargo fmt -- --check`; `cargo check --all-targets --all-features --locked`; `cargo clippy --all-targets --all-features --locked -- -D warnings`; `cargo test --all-targets --locked`

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium
No findings in this category.

### Low
1. **Title** — Doc tests not applicable (binary-only crate)
   - **Severity**: Low
   - **Evidence**: `cargo test --doc --locked` output:
     ```text
     cargo test: 1 errors, 0 warnings (0 crates)
     error: no library targets found in package `cipherclipboard`
     ```
   - **Cause**: Package exposes a binary target only (`Cargo.toml:13-16`).
   - **Recommendation**: Treat doc tests as N/A; no action unless a library API is introduced.
   - **Status**: Skipped (not applicable).

## Quick Wins
- None required; gates passed.

## Recommended Actions
1. Keep running fmt/check/clippy/test gates with `--locked`.
2. Keep target-OS clippy/test coverage in CI for target-gated code.

## Coverage
- Lint configuration: reviewed (`Cargo.toml:185-194` sets `unsafe_code = "deny"`, warns on missing debug/unreachable_pub, clippy warn groups).
- Formatting: Pass.
- Compiler/clippy gates: Pass.
- Target coverage: CI matrix covers Linux/macOS/Windows (`.github/workflows/ci.yml:56-63`); this local run executed on macOS.
- Edition/MSRV policy: edition 2021 (`Cargo.toml:4`), `rust-version = "1.95"` (`Cargo.toml:5`). No MSRV-file audit beyond manifest.
- Static analysis complement: Sonar reviewed separately.

## Gate Results
| Gate | Status | Evidence |
|---|---|---|
| `rustc --version` / `cargo --version` | Pass | `rustc 1.100.1 (20ddd0171 2026-11-25) (Homebrew)` / `cargo 1.100.1 (3acc79c0c 2026-11-05) (Homebrew)` |
| `cargo fmt -- --check` | Pass | `EXIT=0` |
| `cargo check --all-targets --all-features --locked` | Pass | `Finished \`dev\` profile [unoptimized + debuginfo] target(s) in 10.16s` |
| `cargo clippy --all-targets --all-features --locked -- -D warnings` | Pass | `cargo clippy: No issues found` |
| `cargo test --all-targets --locked` | Pass | `cargo test: 308 passed (1 suite, 5.71s)` |
| `cargo test --doc --locked` | N/A | `error: no library targets found in package \`cipherclipboard\`` |
