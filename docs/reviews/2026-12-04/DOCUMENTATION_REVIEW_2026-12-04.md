# Documentation Maintenance Review - 2026-12-04

## Executive Summary
- **Health Score**: 7/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 4 (0 Critical, 0 High, 2 Medium, 2 Low)
- **Estimated Remediation Effort**: 1–2 hours
- **Evidence Commands Run**: `cargo test --doc --locked`; `cargo doc --no-deps --all-features --locked`; `rg -n 'windows\.rs|db\.rs|transform\.rs|REOPEN_OBSERVER|locked dependency resolution' README.md AGENTS.md docs scripts`.

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium

#### M1. Active review prompts name a Windows source file that no longer exists
- **Evidence** — `docs/prompts-review/architecture-review.md:18`, `unsafe-ffi-review.md:15`, and `security-review.md:18` describe `src/platform/windows.rs` as the unsafe backend. The actual module root is `src/platform/windows/mod.rs`; the safe OCR submodule is `src/platform/windows/ocr.rs`.
- **Drift/impact** — these prompts are referenced by the master orchestrator, so reviewers can use an obsolete path and miss the current Windows module/submodule boundary.
- **Recommendation** — update the active prompts and `docs/prompts-review/RUST_REVIEW_CONSIDERATIONS.md:63` to name `src/platform/windows/mod.rs` and the `src/platform/windows/` unsafe island.

#### M2. Testing guide claims locked preflight resolution, but the script does not use `--locked`
- **Evidence** — `docs/TESTING.md:36` says: “This runs formatting, Clippy, tests, and the repository's other guardrails with locked dependency resolution.”
  `scripts/preflight.sh:32,54` runs:
  ```bash
  cargo clippy --all-targets --all-features -- -D warnings
  ```
  ```bash
  cargo test
  ```
- **Drift/impact** — the documented local preflight does not match CI’s locked Clippy/test commands and can update the lockfile or omit non-default targets.
- **Recommendation** — add `--locked` to Clippy and `cargo test --all-targets --locked`, then keep the guide aligned.

### Low

#### L1. Architecture diagram names a module file that no longer exists
- **Evidence** — `README.md:93` says “Built-in transforms & AI prompt presets (transform.rs)”; `src/main.rs:22` declares `mod transform;` and the actual implementation is in `src/transform/`.
- **Drift** — the diagram implies a single `src/transform.rs` file.
- **Recommendation** — label the directory as `transform/`.

#### L2. Concurrency lesson gives an outdated concrete macOS observer type
- **Evidence** — `docs/CONCURRENCY_AND_PERF_LESSONS.md:24` describes `thread_local! { Cell<*mut Object> }`; `src/platform/macos.rs:207-210` now defines `thread_local! { RefCell<Option<Retained<ReopenObserver>>> }`.
- **Drift/impact** — the threading principle remains correct, but the example no longer matches implementation.
- **Recommendation** — update the example to the retained thread-local observer type.

## Quick Wins
1. Update active prompt references to `src/platform/windows/`.
2. Align `scripts/preflight.sh` and `docs/TESTING.md`.
3. Correct the README transform path and update the macOS observer example.

## Recommended Actions
1. Fix M1 and M2 in a docs/tooling change.
2. Update L2 while editing the concurrency guide.
3. `docs/DOCUMENTATION_INDEX.md` does not exist, so no index update was made.

## Coverage
- Rustdoc: `cargo doc --no-deps --all-features --locked` passed; `cargo test --doc --locked` is not applicable to this binary-only package.
- README/quick start: reviewed; L1.
- Project lessons sync: L2.
- Prompts/reports: M1; orchestrator references were checked; dated reports are in the specified folder.
- Release/operations: M2; no additional finding.

## Summary of Reports
See the [Comprehensive Review Summary](./COMPREHENSIVE_REVIEW_SUMMARY_2026-12-04.md) for links to all generated reports.
