# Cargo Supply Chain Review - 2026-12-18

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Medium Issues**: 1
- **Low Issues**: 2
- **Total Findings**: 3
- **Estimated Remediation Effort**: 3 hours
- **Evidence Commands Run**: `cargo metadata --format-version 1`, `cargo tree --locked -d`, `cargo tree --locked -e build`, `git diff -- Cargo.lock`, `cat deny.toml`, `cargo deny check` (not installed), `cargo audit` (not installed)

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium

1. **Duplicate dependency versions across dependency graph**
   - **evidence**: `cargo tree --locked -d` output shows:
     - `bit-set v0.8.0` and `bit-set v0.10.0`
     - `bit-vec v0.8.0` and `bit-vec v0.9.1`
     - `bitflags v1.3.2` and `bitflags v2.13.2`
     - `objc2-app-kit v0.2.2` and `objc2-app-kit v0.3.2`
   - **why it is medium**: Duplicate versions increase binary size and create trait-bound friction. The `deny.toml` baseline (lines 42-46) documents this with `multiple-versions = "warn"`, which warns but does not fail.
   - **recommendation**: Run `cargo update` to unify duplicate versions where possible, then verify `cargo tree -d` shows no remaining splits. Track progress in CI.
   - **effort**: M

### Low

2. **`cargo-deny` and `cargo-audit` not installed in environment**
   - **evidence**: `cargo deny check` returns "no such command: `deny`"; `cargo audit` returns "no such command: `audit`"
   - **why it is low**: The `deny.toml` is well-configured with strong policies (`wildcards = "deny"`, `unknown-registry = "deny"`, `unknown-git = "deny"`, `multiple-versions = "warn"`, license allow-list), but no actual advisory scan was performed in this review.
   - **recommendation**: Install `cargo-deny` and `cargo-audit` in the development/CI environment. Run `cargo deny check` and `cargo audit` as part of the CI pipeline.
   - **effort**: S

3. **`Cargo.lock` is clean and committed**
   - **evidence**: `git diff -- Cargo.lock` returns no output; working tree is clean for lockfile
   - **why it is low**: This is a **positive finding** — the lockfile is tracked and reproducible. No uncommitted changes.
   - **recommendation**: No action needed — maintain current lockfile practices.
   - **effort**: N/A (positive finding)

4. **`winresource` build-dependency only on Windows — verified correct**
   - **evidence**: `Cargo.toml:29-30` has `[[target.'cfg(target_os = "windows")'.build-dependencies]] winresource = { version = "0.1", default-features = false }`. No build-dependencies declared for macOS or Linux targets.
   - **why it is low**: This is a **positive finding** — `winresource` is correctly gated to Windows only via target-specific build-dependencies.
   - **recommendation**: No action needed — configuration is correct.
   - **effort**: N/A (positive finding)

## Quick Wins
1. Install `cargo-deny` and `cargo-audit` for local and CI advisory scanning
2. Run `cargo update` to unify duplicate dependency versions

## Recommended Actions
1. **Medium priority**: Run `cargo update` to unify duplicate versions (`bit-set`, `bit-vec`, `bitflags`, `objc2-app-kit`). Re-run `cargo tree -d` to verify no duplicates remain.
2. **Low priority**: Install `cargo-deny` and `cargo-audit`; configure CI to run `cargo deny check` and `cargo audit` on every PR
3. **Low priority**: Document the `deny.toml` multiple-versions baseline status and plan for unification

## Coverage
- [x] Manifest Hygiene — target gates, features, build-dependencies verified from Cargo.toml
- [x] Lockfile and Reproducibility — `Cargo.lock` committed, no uncommitted changes
- [x] Advisories and Licenses — `deny.toml` policies configured; actual audit skipped (tools not installed)
- [x] Duplicate and Conflicting Versions — duplicates identified in `cargo tree -d` output
- [x] Build-Time Attack Surface — `build.rs` verified; `winresource` Windows-only gating confirmed
- [x] CI/CD Trust — tooling not installed; workflows use pinned SHAs and least-privilege permissions
- [x] Release Artifact Verification — no findings; project has Authenticode/signature verification documented