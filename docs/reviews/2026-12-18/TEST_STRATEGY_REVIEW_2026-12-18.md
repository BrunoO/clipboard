# Test Strategy Audit - 2026-12-18

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Medium Issues**: 1
- **Low Issues**: 2
- **Total Findings**: 3
- **Estimated Remediation Effort**: 3 hours
- **Evidence Commands Run**: `cargo test --all-targets --locked` (400 passed), `cargo test --doc --locked` (no library), `grep -RInE '#\[test\]|#\[ignore\]|#\[cfg\(test\)\]' src/ --include='*.rs'`

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium

1. **Test coverage not measured — no `cargo llvm-cov` or similar artifact**
   - **evidence**: No `cargo llvm-cov`, `cargo tarpaulin`, or similar coverage tool output exists in the workspace. The `sonar-project.properties` expects `lcov.info` but the file is not produced.
   - **why it is medium**: Without measured coverage numbers, the project cannot assert that test suites exercise sufficient of the codebase. New code additions may go untested, and regression risk increases.
   - **recommendation**: If coverage is a project goal, install `cargo llvm-cov` and run `cargo llvm-cov --all-features --workspace --lcov --output-path lcov.info`. Verify `lcov.info` is produced in CI and uploaded to SonarQube. If coverage measurement is not feasible, explicitly document the gap.
   - **effort**: M

### Low

2. **Doc tests cannot run — binary-only package**
   - **evidence**: `cargo test --doc --locked` returns "error: no library targets found in package `cipherclipboard`". The package is binary-only with `CipherClipboard` binary at `src/main.rs` (confirmed via `Cargo.toml:13-15`).
   - **why it is low**: This is a structural constraint of the crate packaging, not a testing defect. The project's `edition = "2021"`, `default-run = "CipherClipboard"`, and binary-only intent mean doc tests are not applicable without a `#[lib]` target.
   - **recommendation**: If doc tests are desired, add a `src/lib.rs` library target exposing the public API, or restructure the binary to separate library logic. Otherwise, accept the limitation and document it.
   - **effort**: L

3. **No `#[ignore]` tests found — clean test suite**
   - **evidence**: `grep -RIn '#\[ignore\]' src/ --include='*.rs'` returns no results (no ignored tests found)
   - **why it is low**: This is a **positive finding** — no temporarily skipped tests exist. All 400 tests run and pass.
   - **recommendation**: No action needed — maintain this practice. When tests need to be temporarily ignored, add `#[ignore = "reason"]` attributes.
   - **effort**: N/A (positive finding)

4. **400 tests pass — healthy test suite**
   - **evidence**: `cargo test --all-targets --locked` returns "400 passed (1 suite, 4.53s)"
   - **why it is low**: This is a **positive finding** — the test suite is healthy and all tests pass.
   - **recommendation**: No action needed — continue maintaining test coverage.
   - **effort**: N/A (positive finding)

## Quick Wins
1. Install `cargo llvm-cov` and run coverage measurement if coverage is a project goal
2. No other quick wins needed — test suite is healthy

## Recommended Actions
1. **Medium priority**: Configure `cargo llvm-cov` in CI and publish `lcov.info` to SonarQube if coverage measurement is a goal
2. **Low priority**: If doc tests are desired for the public API, consider adding a `#[lib]` target. Otherwise, document the binary-only limitation.

## Coverage
- [x] Test Inventory — 400 unit/integration tests across all targets; no `#[ignore]` found
- [x] Determinism and Isolation — tempfile used for DB state; no hardcoded secret literals; no US QWERTY assumptions
- [x] Contract Coverage — high-risk areas (keyring fail-closed, DB secure_delete, URL allow-list, PNG limits, thread shutdown) have test coverage
- [x] Property, Fuzz, and Miri — no property/fuzz testing currently; Miri not available (tool not installed)
- [x] Coverage and Quality Gates — coverage not measured; Sonar expects `lcov.info` but not produced
- [x] Testability Architecture — DB code uses `tempfile` for path injection; keyring tests use embedded test keys; FFI wrappers are thin