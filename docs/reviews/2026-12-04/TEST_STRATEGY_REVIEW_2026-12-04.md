# Test Strategy Review - 2026-12-04

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 3 (0 Critical, 0 High, 2 Medium, 1 Low)
- **Estimated Remediation Effort**: 4–6 hours
- **Evidence Commands Run**: `cargo test --all-targets --locked`; `cargo test --doc --locked`; `rg -n '#\[test\]|#\[ignore\]|proptest|quickcheck|fuzz_target|criterion|nextest|llvm-cov|miri' Cargo.toml .github src`.

## Test Inventory Summary

- `cargo test --all-targets --locked`: **233 passed**.
- `cargo test --doc --locked`: returned `error: no library targets found in package 'cipherclipboard'` (the package is binary-only; this is not a failing doctest).
- Coverage was not measured locally.
- `cargo nextest`, `cargo llvm-cov`, Miri, property tests, and fuzz targets are not installed/configured locally; CI does run `cargo llvm-cov` for Sonar.

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium

#### M1. Clipboard monitor text/image and retry paths lack direct unit tests
- **Evidence** — `src/monitor.rs:418-425` starts the test module and its sole test is `files_read_captures_deduplicates_skips_and_blocks_rejected_fallthrough`. Production paths include `poll_clipboard_text` (`:267-319`), `init_clipboard_with_retry` (`:192-208`), and the main monitor loop; there are no corresponding test functions in this module.
- **Gap/risk** — text/image deduplication, transient `Occupied`, and shutdown/disconnect behavior can regress without a focused contract test.
- **Recommendation** — extract pure read handlers and test duplicate, oversized, occupied, and disconnect outcomes independently of a real OS clipboard.

#### M2. Untrusted-input parsers have no property/fuzz harness
- **Evidence** — `Cargo.toml:139-141` has only `tempfile` under `[dev-dependencies]`; `docs/TESTING.md:19-24` marks property testing and fuzzing “Not configured.”
- **Gap/risk** — `[Inferred]` example tests do not explore broad malformed/adversarial input spaces for clipboard URLs, files, image headers, and text transforms.
- **Recommendation** — add property tests for bounded/panic-free parsing first; add fuzz targets only where parser complexity justifies the maintenance cost.

### Low

#### L1. Test guide count is stale
- **Evidence** — `docs/TESTING.md:7` reports 101 tests; this review’s command output was `233 passed`.
- **Recommendation** — remove the fixed count or update it with a dated measurement.

## Quick Wins
1. Add tests around `poll_clipboard_text` and transient `Occupied`/disconnect paths.
2. Correct or remove the stale count in `docs/TESTING.md`.
3. Add a small property-test suite for pure parsers before introducing fuzz infrastructure.

## Recommended Actions
1. Cover monitor text/image/retry contracts in unit tests.
2. Add property tests for untrusted parsing and bounds.
3. Track coverage only when a measured artifact is generated; no coverage percentage is claimed here.

## Coverage
- Test inventory and run: 233 tests passed.
- Determinism/isolation: current monitor test uses a temporary database; no finding.
- Contract coverage: M1.
- Property/fuzz/Miri: M2; local tools skipped/unavailable.
- Coverage gates: CI generates `lcov.info`; local coverage not measured.
- Testability: monitor read paths can be separated from OS clipboard reads; M1.

## Summary of Reports
See the [Comprehensive Review Summary](./COMPREHENSIVE_REVIEW_SUMMARY_2026-12-04.md) for links to all generated reports.
