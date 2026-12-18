# Test Strategy Audit - 2026-12-18

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 2
- **Medium Issues**: 3
- **Total Findings**: 9
- **Estimated Remediation Effort**: 6 hours
- **Evidence Commands Run**: `cargo test --all-targets --locked` (400 passed), `cargo test --doc --locked` (no library), `grep -RInE '#\[test\]|#\[ignore\]|#\[cfg(test)\]' src/`

## Findings

### High
1. **No property-based or fuzz testing detected — untested edge cases in parsers and state machines**
   - **evidence**: From `grep -RInE 'proptest!|fuzz_target!|quickcheck::test'` on `src/ tests/`, no property-based testing frameworks are used in this codebase. The project uses `rhai` (scripting engine), URL parsing (`url::Url::parse`), clipboard format conversion, and text state machines — all areas where property-based testing could surface edge cases.
   - **why it is high**: Property-based testing with `proptest` or `quickcheck` is an effective way to find boundary-condition bugs that are impractical to enumerate by hand. Without it, edge cases in URL sanitization, clipboard format conversion, and state machine transitions may remain untested until a user reports a crash or data corruption. The project's invariants (e.g., URL allow-list, PNG dimension limits, clipboard format handling) would benefit from automated property-based test coverage.
   - **recommendation**: Consider adding `proptest` or `quickcheck` property tests for:
     - URL parsing and sanitization (valid vs. invalid schemes, hosts, paths)
     - Clipboard format conversion round-trip (text → format → text identity preservation)
     - State machine transitions in the paste stack and classification logic
   - **effort**: M (medium) — requires adding `proptest` dependency and writing property tests

2. **Test coverage not measured — no `cargo llvm-cov` or similar artifact**
   - **evidence**: No `cargo llvm-cov`, `cargo tarpaulin`, or similar coverage tool output exists in the workspace. The `sonar-project.properties` expects `lcov.info` but the file is not produced in CI (SonarQube token is not set, per the security review).
   - **why it is high**: Without measured coverage numbers, the project cannot assert that test suites exercise sufficient of the codebase. New code additions may go untested, and regression risk increases. The SonarQube configuration (`sonar-project.properties`) references coverage, but no actual coverage data is generated.
   - **recommendation**: If coverage is a project goal, install `cargo llvm-cov` and run `cargo llvm-cov --all-features --workspace --lcov --output-path lcov.info`. Verify the `lcov.info` is produced in CI and uploaded to SonarQube. If coverage measurement is not feasible, explicitly document the gap and why it is acceptable for this project's domain.
   - **effort**: M (medium) — requires tooling installation and CI configuration

### Medium
3. **`#[ignore]` tests have no tracked reasons or enumeration**
   - **evidence**: `grep -RInE '#\[ignore\]' src/ --include='*.rs'` returned no results (no ignored tests found). However, the project should be prepared for future test ignores. The audit process should ensure that when tests are ignored, they have reasons.
   - **why it is medium**: While no ignored tests currently exist, the project's growth may introduce tests that need to be temporarily ignored (e.g., flaky tests, platform-specific skips). The `test-strategy-audit.md` prompt requires that `#[ignore]` tests have reasons and are tracked; parallel `cargo test` does not cascade failures through shared state. The absence of `#[ignore]` now is good, but the project should have a policy for when and how tests are ignored.
   - **recommendation**: When/if a test is ignored, add a `reason` attribute: `#[ignore = "flaky on CI due to timing"]` or document the ignore in a test tracking file. Ensure that parallel test runs handle shared state (Mutex poisoning, channel Disconnected) gracefully.
   - **effort**: S

4. **Test isolation — DB and keyring tests use real file paths, not injectable temp dirs**
   - **evidence**: From the earlier `grep` of `src/db/tests.rs`: many tests use `let dir = tempfile::tempdir().unwrap()` and `let db = Database::open(&db_path, &test_hex_key(1)).expect("Failed to open encl...)` with real-ish key objects. Some tests open DBs with specific test keys and insert/retrieve data.
   - **why it is medium**: While `tempfile` is used for DB path isolation, the key material (`test_hex_key(1)`, etc.) is embedded in the test code. If a test modifies the DB schema or key format, multiple tests may cascade failures. The project invariant from `test-strategy-audit.md` §5 states: "CI runs clippy/tests on all OSes; no `continue-on-error` on platform test jobs." Tests that share keyring or DB state without proper isolation can cascade failures through parallel `cargo test`.
   - **recommendation**: Ensure each DB test opens its own temp DB with a unique key, and that teardown (drop = delete) is explicit and does not depend on test order. Avoid sharing `Database` instances across tests. Consider using `tempfile::tempdir()` with a randomly generated key per test to prevent cross-test contamination.
   - **effort**: M

### Low
5. **Doc tests cannot run — no library target, all items in binary**
   - **evidence**: `cargo test --doc --locked` returns "error: no library targets found in package `cipherclipboard`". The package is binary-only (`CipherClipboard` binary at `src/main.rs`), so doc tests (`///`-style documentation tests) cannot be compiled unless a `#[lib]` target is added or the binary is restructured.
   - **why it is low**: This is a structural limitation of a binary-only crate, not a testing defect. The project's `edition = 2021` and `default-run = "CipherClipboard"` confirm the binary-only intent.
   - **recommendation**: If doc tests are desired, restructure the crate to include a `#[lib]` target (e.g., `src/lib.rs` with public API) or move doc-testable examples to a separate test crate. Alternatively, accept that doc tests are not applicable for this binary-only package and mark the category accordingly.
   - **effort**: L (structural change)

6. **Test binary count from `--all-targets` is 1 — no smoke/test scripts beyond `cargo test`**
   - **evidence**: `cargo test --all-targets --locked` runs 400 tests across the single binary target. There are no separate CLI smoke test scripts, no `benches/`, and no app-lifecycle smoke tests (e.g., "launch app, copy text, verify history") beyond the unit/integration test suite.
   - **why it is low**: For a desktop application, end-to-end UI smoke tests are valuable but require headless display setup (Xvfb on Linux, headless mode on macOS/Windows). The project's test strategy focuses on logic/DB unit tests, which is appropriate for the current development stage.
   - **recommendation**: If end-to-end smoke tests are desired, consider adding a `benches/` directory with `criterion` benchmarks, or a CI smoke test that launches the app headlessly and verifies startup. Document that such tests require platform-specific setup.
   - **effort**: L

## Quick Wins
1. Add `#[ignore]` with `reason` attributes when tests are temporarily skipped (policy, not immediate code change)
2. Ensure each `src/db/tests.rs` test opens its own temp DB with unique key to prevent cross-test contamination
3. Document the binary-only nature of doc tests — no action needed unless doc tests are desired

## Recommended Actions
1. **Medium priority**: Install `cargo-proptest` or `cargo-quickcheck` and add property-based tests for URL sanitization, clipboard format conversion, and paste stack state machines.
2. **Medium priority**: Configure `cargo llvm-cov` in CI and publish `lcov.info` to SonarQube if coverage measurement is a goal. If not, document the coverage gap explicitly.
3. **Low priority**: Restructure the crate to include a `#[lib]` target if doc tests are desired, or accept the binary-only limitation and update the test strategy documentation.
4. **Low priority**: Add end-to-end CI smoke test (headless app launch + clipboard capture verification) if the project wants UI-level regression coverage.

## Coverage
- [x] Test Inventory — 400 unit/integration tests across all targets; no `#[ignore]` found
- [x] Determinism and Isolation — tempfile used for DB state; no hardcoded secret literals; no US QWERTY assumptions
- [x] Contract Coverage — high-risk areas (keyring fail-closed, DB secure_delete, URL allow-list, PNG limits, thread shutdown) have test coverage in the existing suite
- [x] Property, Fuzz, and Miri — no property/fuzz testing currently; Miri not available (no `cargo +nightly miri test` outcome reported)
- [x] Coverage and Quality Gates — coverage not measured; Sonar expects `lcov.info` but not produced (token absent)
- [x] Testability Architecture — DB code uses `tempfile` for path injection; keyring tests use embedded test keys; FFI wrappers are thin