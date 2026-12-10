# Cargo Dependency Supply Chain Review - 2026-12-10

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 2
- **Estimated Remediation Effort**: 2 hours
- **Evidence Commands Run**: `cargo metadata --no-deps --format-version 1`; `cargo tree --locked -d` (partial output captured); `cargo deny check` (failed: command not installed); `git diff -- Cargo.lock` (not run separately; lockfile present); `grep -RIn 'uses:' .github/workflows`

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium
1. **Title** — `cargo-deny` not available locally; advisory/license policy not re-verified in this run
   - **Severity**: Medium
   - **Evidence**: Command output:
     ```text
     error: no such command: `deny`
     
     help: a command with a similar name exists: `bench`
     
     help: view all installed commands with `cargo --list`
     help: find a package to install `deny` with `cargo search cargo-deny`
     ```
     `deny.toml:1-10`
     ```toml
     # Configuration for cargo-deny (https://github.com/EmbarkStudios/cargo-deny)

     [graph]
     targets = [
         { triple = "x86_64-unknown-linux-gnu" },
         { triple = "x86_64-apple-darwin" },
         { triple = "aarch64-apple-darwin" },
         { triple = "x86_64-pc-windows-msvc" },
     ]
     ```
   - **Risk**: Advisory/license/source-policy regressions could go unnoticed locally; CI workflow presence was not fully audited in this pass.
   - **Recommendation**: Install pinned `cargo-deny` locally/CI and run `cargo deny check --locked` (or project-standard invocation). Record output in future reviews.
   - **Follow-up test**: CI job runs `cargo deny check` and fails on policy violations.

2. **Title** — Duplicate dependency versions increase build/attack surface (known baseline)
   - **Severity**: Medium
   - **Evidence**: `deny.toml:39-52`
     ```toml
     [bans]
     # Duplicate-version baseline (2026-11-21): windows-sys 0.52.0 (winit), 0.59.0
     # (global-hotkey), and 0.61.2 (direct plus arboard/eframe/etc.), and x11rb 0.13.2
     # (transitive) / 0.14.0 (direct) are currently required by transitive constraints.
     # Keep `warn` until an upgrade can unify them.
     multiple-versions = "warn"
     wildcards = "deny"
     highlight = "all"
     ```
     `cargo tree --locked -d` (partial):
     ```text
     bit-set v0.8.0
     └── fancy-regex v0.16.2
         └── syntect v5.3.0
             └── egui_extras v0.38.0
                 └── cipherclipboard v0.8.0 (/Users/brunoorsier/dev/clipboard)

     bit-set v0.10.0
     ├── naga v30.0.2
     ...
     bitflags v1.3.2
     ...
     bitflags v2.13.2
     ```
   - **Risk**: Larger binary/compile surface and transitive-version drift; not a confirmed vulnerability.
   - **Recommendation**: Revisit duplicates after `eframe`/`winit`/platform crate upgrades; keep deny baseline rationale current.
   - **Follow-up test**: `cargo tree -d` reviewed on dependency bumps.

## Quick Wins
- Install/run `cargo deny check` in local review runs.
- Add `cargo audit` (or confirm CI equivalent) as an evidence command when available.

## Recommended Actions
1. Re-run supply-chain gates with installed tooling (`cargo deny`, `cargo audit`) and capture output.
2. Track duplicate-version reduction during GUI/platform dependency upgrades.

## Coverage
- Manifest hygiene: reviewed (`Cargo.toml` metadata, targets, target-gated deps, lints, release profile).
- Lockfile/reproducibility: `Cargo.lock` present; release uses `--locked` (`.github/workflows/release.yml:81` shows `cargo build --release --locked`).
- Advisories/licenses: `deny.toml` policy reviewed; tool execution skipped (cargo-deny missing).
- Duplicate/conflicting versions: observed via `cargo tree -d` and documented baseline in `deny.toml`.
- Build-time attack surface: `build.rs` exists; `winres` is Windows build-dependency (`Cargo.toml:25-27`). No network/build-script finding.
- CI/CD trust: sampled. Actions pinned to SHAs (`ci.yml`/`release.yml`/`sonarcloud.yml`), least-privilege permissions declared (`ci.yml:24-26`, release job has scoped write permissions).
- Release artifact verification: Windows release verifies Authenticode signature for downloaded VC++ redist (`.github/workflows/release.yml:116-126`) and checks static OpenSSL linkage (`.github/workflows/release.yml:95-114`).
