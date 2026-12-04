# Rust Static Analysis Review - 2026-12-04

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 1 (0 Critical, 0 High, 1 Medium, 0 Low)
- **Estimated Remediation Effort**: 1–2 hours
- **Evidence Commands Run**: `rustc --version` (`rustc 1.100.1`); `cargo --version` (`cargo 1.100.1`); `cargo fmt -- --check`; `cargo check`; `cargo check --all-targets --all-features --locked`; `cargo clippy --all-targets --all-features --locked -- -D warnings`; `cargo test --all-targets --locked`; `rg -n '#!?\[allow\(|\bunsafe\b' src Cargo.toml`.

## Gate Results

| Command | Status | Relevant output |
|---|---|---|
| `cargo fmt -- --check` | Pass | exit 0; no output |
| `cargo check` | Pass | `Finished dev profile ... in 0.56s` |
| `cargo check --all-targets --all-features --locked` | Pass | `Finished dev profile ... in 3.65s` |
| `cargo clippy --all-targets --all-features --locked -- -D warnings` | Pass | `cargo clippy: No issues found` |
| `cargo test --all-targets --locked` | Pass | `cargo test: 233 passed (1 suite, 2.72s)` |
| `cargo check --target aarch64-apple-darwin --all-targets --all-features --locked` | Pass | `Finished dev profile ... in 40.04s` |
| Windows MSVC / Linux cross-target checks | Skipped | `rustup target list --installed` returned `aarch64-apple-darwin` and `x86_64-pc-windows-gnu`; required MSVC/Linux triples are not installed |

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium

#### M1. Declared MSRV is not exercised by CI
- **Evidence** — `Cargo.toml:5` declares:
  ```toml
  rust-version = "1.95"
  ```
  `.github/workflows/ci.yml:29-32` sets up Rust with:
  ```yaml
  - name: Set up Rust toolchain
    uses: actions-rust-lang/setup-rust-toolchain@a188e68d0fd2bd36ad51dccb2b07ba6e75105f30 # v2
    with:
      components: rustfmt, clippy
  ```
  No `toolchain: "1.95"` CI job is configured.
- **Cause/risk** — current stable passes, but does not demonstrate that the declared minimum toolchain can build the locked dependency graph.
- **Recommendation** — add a CI job using Rust 1.95 for `cargo check --all-targets --locked`, or revise the declared MSRV when dependencies require a newer compiler.
- **Status** — configuration finding; current-host gates pass.

### Low
No findings in this category.

## Quick Wins
1. Add a small MSRV check job using the declared `rust-version`.

## Recommended Actions
1. Validate whether all locked dependencies support Rust 1.95.
2. Add the explicit MSRV job and keep the stable matrix for current compiler coverage.

## Coverage
- Lint configuration: `unsafe_code = "deny"` and Clippy groups inspected; no finding.
- Formatting/compiler/Clippy: all current-host commands above passed.
- Target coverage: CI has Linux/macOS/Windows jobs; local cross-target limits noted above.
- Edition/MSRV: edition 2021; M1.
- Static-analysis suppressions: no new broad suppression finding.
- Doc tests: `cargo test --doc --locked` returned “no library targets found” for the binary-only package.

## Summary of Reports
See the [Comprehensive Review Summary](./COMPREHENSIVE_REVIEW_SUMMARY_2026-12-04.md) for links to all generated reports.
