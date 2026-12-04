# Cargo Supply Chain Review - 2026-12-04

## Executive Summary
- **Health Score**: 9/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 0
- **Estimated Remediation Effort**: 0 hours
- **Evidence Commands Run**: `cargo metadata --no-deps --format-version 1`; `cargo tree --locked -d`; `cargo tree --locked --target x86_64-pc-windows-msvc -e normal,build --depth 2`; `cargo tree --locked --target all -i winresource`; `git ls-files Cargo.lock`; `rg -n 'uses:' .github/workflows`; `command -v cargo-deny || true; command -v cargo-audit || true`.

## Dependency Posture Summary

`Cargo.lock` is tracked. Target-gated platform dependencies are declared in `Cargo.toml`, including `winresource` under the Windows build-dependencies and `x11rb` under Linux. `deny.toml` denies wildcard requirements and unknown sources; it records multiple versions as warnings with an explanatory baseline. CI runs a SHA-pinned cargo-deny action (`.github/workflows/ci.yml:124-127`). Release actions inspected are SHA-pinned and release write permissions are scoped to release jobs.

`cargo tree -d` shows transitive duplicates (including `objc2-app-kit 0.2.2` and `0.3.2`, and `syn 2.0.119` and `3.0.10` on this host). No vulnerability/advisory or measured binary-size impact was established from that output.

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium
No findings in this category.

### Low
No findings in this category.

## Quick Wins
No findings in this category.

## Recommended Actions
1. Keep `Cargo.lock` changes reviewed and locked release commands in place.
2. Revisit transitive duplicate-version warnings during relevant dependency upgrades; no immediate package change is justified by this review.

## Coverage
- Manifest/target gates/features: reviewed; no finding.
- Lockfile/reproducibility: tracked lockfile and `--locked` release commands; no finding.
- Advisories/licenses: `cargo deny check` and `cargo audit` were **Skipped: tools not installed locally**. CI’s cargo-deny action is configured; this is not a local clean result.
- Duplicate versions: observed, no demonstrated defect or measured cost.
- Build-time attack surface: `winresource` is target-gated; no finding.
- CI/release trust: SHA pins and job permissions inspected; no finding.
- Release artifact checksums/provenance/signature checks: inspected; no finding identified.

## Summary of Reports
See the [Comprehensive Review Summary](./COMPREHENSIVE_REVIEW_SUMMARY_2026-12-04.md) for links to all generated reports.
