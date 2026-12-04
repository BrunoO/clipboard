# Technical Debt Review - 2026-12-04

## Executive Summary
- **Health Score**: 7/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 3 (0 Critical, 0 High, 2 Medium, 1 Low)
- **Estimated Remediation Effort**: 4–6 hours
- **Evidence Commands Run**: `wc -l src/app/mod.rs src/platform/mod.rs src/app/settings_view.rs src/app/card_view.rs src/db/mod.rs src/platform/macos.rs src/platform/windows/mod.rs`; `rg -n 'cfg_attr|TODO|FIXME|HACK|XXX|#\[allow|#!\[allow|let _ =|thread::spawn|thread::Builder|format_json|code_language\(\)' src Cargo.toml .github/workflows`; `cargo tree --locked -d`; `cargo check --all-targets --all-features --locked`.

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium

#### M1. Large application and platform modules still combine unrelated responsibilities
- **Evidence** — measured command output:
  ```text
  3026 src/app/mod.rs
  2813 src/platform/mod.rs
  ```
  Structural examples from the same source search:
  ```text
  src/platform/mod.rs:1461: struct PasteWorker {
  src/platform/mod.rs:1708: struct PasteNextWorker {
  src/platform/mod.rs:1964: pub(crate) fn build_drag_payload(
  src/app/mod.rs:2374: impl eframe::App for ClipboardApp {
  ```
- **Why it is debt** — the platform facade owns worker state machines and drag payload construction as well as dispatch; the application module combines UI lifecycle with clipboard, OCR, and persistence orchestration. This increases the review surface for changes in those areas.
- **Recommendation** — extract safe platform worker/drag helpers and app clipboard/OCR operations into focused modules, preserving existing facades and behavior.
- **Effort** — M; staged internal module moves and regression tests.

#### M2. Platform `cfg_attr` allowances leak outside `src/platform/`
- **Evidence** — current source search returned:
  ```rust
  src/app/mod.rs:227: #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
  src/media.rs:99: #[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
  ```
  `docs/MULTIPLATFORM_LESSONS.md:10` says: “Eliminate platform `#[cfg]` blocks outside `src/platform/`.”
- **Why it is debt** — these exceptions contradict the documented module boundary and make platform-only usage harder to reason about outside the platform layer.
- **Recommendation** — expose an OS-agnostic helper or make the functions/fields used uniformly; keep target-specific behavior inside `src/platform/`.
- **Effort** — S/M; confirm target uses before removing allowances.

### Low

#### L1. Repository test guide understates the current test suite
- **Evidence** — `docs/TESTING.md:7` says “101 unit tests (102 across platforms) … as of 2026-11-21”; this review’s `cargo test --all-targets --locked` output was `233 passed (1 suite, 2.72s)`.
- **Why it is debt** — contributors get an inaccurate baseline from a maintained testing guide.
- **Recommendation** — remove the brittle fixed count or update it with a dated measurement.
- **Effort** — S.

## Quick Wins
1. Update `docs/TESTING.md` to avoid the stale count.
2. Resolve the two out-of-platform `cfg_attr` allowances with platform-neutral helpers.
3. Extract the biggest cohesive worker/clipboard responsibilities from the application and platform modules.

## Recommended Actions
1. **Small maintenance PR:** correct the testing guide and audit the two `cfg_attr` uses.
2. **Follow-up refactor:** split platform workers/drag encoding and app clipboard/OCR operations behind existing internal APIs.

## Coverage
- Debt markers and suppressions: reviewed with `rg`; the actionable items are M2.
- Module and ownership cohesion: reviewed; finding M1.
- API/type debt: binary-only package; no public library API surface found.
- Error/panic debt: dedicated coverage in [Error Handling](./ERROR_HANDLING_REVIEW_2026-12-04.md).
- Cargo/features: manifest, lockfile, and duplicate tree inspected; no additional finding.
- Platform/testing debt: M2 and L1.
- Documentation debt: L1.

## Summary of Reports
See the [Comprehensive Review Summary](./COMPREHENSIVE_REVIEW_SUMMARY_2026-12-04.md) for links to all generated reports.
