# Cargo Build Health Review - 2026-12-04

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 2 (0 Critical, 0 High, 2 Medium, 0 Low)
- **Estimated Remediation Effort**: 2–4 hours, excluding optional macOS release packaging work
- **Evidence Commands Run**: `cargo metadata --no-deps --format-version 1`; `cargo tree --locked -e features`; `cargo tree --locked --target all -i winresource`; `cargo check --all-targets --all-features --locked`; `cargo build --release --locked --timings`; `find . -name build.rs -not -path './target/*' -print`; `rg -n 'cargo build|cargo clippy|cargo test|cargo deny' .github/workflows scripts`.

## Build Configuration Summary

`cipherclipboard` v0.6.2 is an edition-2021 binary with `rust-version = "1.95"` (`Cargo.toml:1-15`). `Cargo.lock` is tracked. The release profile uses opt-level 3, thin LTO, one codegen unit, abort-on-panic, and stripping (`Cargo.toml:156-162`). `winresource` is target-scoped; the build script emits explicit rerun directives (`build.rs:1-7`). Release workflow commands use `--locked`.

## Command Results

| Command | Status | Output |
|---|---|---|
| `cargo metadata --no-deps --format-version 1` | Pass | exit 0 |
| `cargo check --all-targets --all-features --locked` | Pass | exit 0 |
| `cargo build --release --locked --timings` | Pass | `Finished release profile ... in 39.24s` |
| `cargo deny check` | Skipped | `cargo-deny` not installed locally; CI action is configured |

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium

#### M1. Local preflight is weaker than CI and contradicts its guide
- **Evidence** — `scripts/preflight.sh:32`:
  ```bash
  cargo clippy --all-targets --all-features -- -D warnings
  ```
  and `scripts/preflight.sh:54`:
  ```bash
  cargo test
  ```
  CI uses `cargo clippy --all-targets --all-features --locked -- -D warnings` and `cargo test --all-targets --locked --verbose` (`.github/workflows/ci.yml:38,83`). `docs/TESTING.md:36` claims local preflight uses locked resolution.
- **Failure mode/impact** — local preflight may update the lockfile and omit non-default test targets while appearing to match CI.
- **Recommendation** — align the script with CI’s `--locked` and `--all-targets` flags.

#### M2. macOS release packaging is not automated
- **Evidence** — release workflow defines Windows and Linux jobs (`.github/workflows/release.yml:21-24,186-190`) but no macOS job; macOS bundle metadata is configured in `Cargo.toml:17-27`.
- **Impact** — release artifacts for macOS require the local installer path rather than the automated Windows/Linux workflow.
- **Recommendation** — add a macOS packaging/signing job or document the intentional manual release process.

### Low
No findings in this category.

## Quick Wins
1. Update preflight Clippy/test commands to match CI.
2. Clarify whether macOS releases are manual or add a packaging job.

## Recommended Actions
1. Fix M1 and revise `docs/TESTING.md` in the same patch.
2. Decide on macOS release automation separately; no build failure was observed.

## Coverage
- Manifest correctness and features: reviewed; no finding.
- Dependency graph/build script: target-specific `winresource` and `build.rs` rerun directives present; no finding.
- Lockfile/reproducibility: tracked lockfile and locked release jobs; M1 is local-only.
- Native prerequisites/resources: release workflow checks reviewed; no finding.
- Profiles/artifacts: no mismatch found.
- Cross-target matrix: M2.
- Quality gates: CI gates configured; local `cargo-deny` skipped because unavailable.

## Summary of Reports
See the [Comprehensive Review Summary](./COMPREHENSIVE_REVIEW_SUMMARY_2026-12-04.md) for links to all generated reports.
