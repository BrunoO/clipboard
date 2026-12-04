# Platform Compatibility Review - 2026-12-04

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 2 (0 Critical, 0 High, 1 Medium, 1 Low)
- **Estimated Remediation Effort**: 3–6 hours if automated macOS distribution is intended
- **Evidence Commands Run**: `rg -n '#\[cfg|cfg_attr|target_os|unix\)' src Cargo.toml deny.toml`; `rustup target list --installed`; `cargo check --target aarch64-apple-darwin --all-targets --all-features --locked`; `cargo tree --locked -d`; inspection of `.github/workflows/ci.yml`, `.github/workflows/release.yml`, and `scripts/install-macos.sh`.

## Target Matrix

| Target | CI coverage | Automated release package | Local check this review |
|---|---|---|---|
| macOS ARM64 | macOS matrix job | No; local installer script exists | `aarch64-apple-darwin` check passed |
| macOS x86_64 | macOS OS job; no explicit target command | No | Not installed |
| Windows x64 MSVC | Windows matrix job | Yes | MSVC target not installed |
| Linux x86_64 GNU | Linux matrix job | Yes | Linux target not installed |

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium

#### M1. macOS has no automated release packaging job
- **Evidence** — `.github/workflows/release.yml:21-24` defines `release-windows`; line 186 starts `release-linux`. `Cargo.toml:17-27` defines macOS bundle metadata, and `scripts/install-macos.sh:16` is a local `cargo build --release --locked` path.
- **Compatibility impact** — Windows/Linux artifacts are automated, while macOS distribution depends on the local installer path. This is a release-parity gap, not evidence that the macOS build is broken.
- **Recommendation** — either add a macOS packaging/signing job or document that macOS releases are intentionally local/manual.

### Low

#### L1. Platform-only lint exceptions remain in application/media files
- **Evidence** — `src/app/mod.rs:227` has `#[cfg_attr(not(target_os = "windows"), allow(dead_code))]`; `src/media.rs:99` has `#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]`. The project rule is `docs/MULTIPLATFORM_LESSONS.md:10`.
- **Impact** — small boundary inconsistency; no cross-platform compile defect was demonstrated.
- **Recommendation** — use shared capability helpers or move the platform-only details to `src/platform/`.

## Quick Wins
1. Decide and document whether macOS release artifacts are intentionally manual.
2. Resolve the two `cfg_attr` exceptions.

## Recommended Actions
1. Keep Linux live-desktop behavior marked unverified as README currently does; do not claim live X11/Wayland validation from CI.
2. Add a macOS package job only if release distribution is meant to be symmetric.
3. Use the existing three-OS CI matrix for FFI and target-gated code changes.

## Coverage
- Configuration consistency: target predicates/target dependencies reviewed; L1.
- Safe facade discipline: safe platform facade and Windows OCR deny boundary reviewed; no unsafe leakage identified.
- Windows: CI/release coverage configured; local MSVC cross-check unavailable.
- macOS: ARM64 check passed; M1.
- Linux: CI/release configured, but live desktop not tested (README disclosure).
- Cross-cutting UI/clipboard behavior: no additional compatibility finding.
- CI verification: three-OS matrix and macOS quit smoke test are configured.

## Summary of Reports
See the [Comprehensive Review Summary](./COMPREHENSIVE_REVIEW_SUMMARY_2026-12-04.md) for links to all generated reports.
