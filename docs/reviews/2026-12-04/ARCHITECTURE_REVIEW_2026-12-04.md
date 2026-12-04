# Architecture Review - 2026-12-04

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 2 (0 Critical, 0 High, 2 Medium, 0 Low)
- **Estimated Remediation Effort**: 4–6 hours
- **Evidence Commands Run**: `cargo metadata --no-deps --format-version 1`; `cargo tree --locked -e features`; `find src -maxdepth 2 -name '*.rs' -print | sort`; `wc -l src/app/mod.rs src/platform/mod.rs`; `rg -n '^pub |thread::Builder|Arc<|Mutex<|RwLock<|thread_local!|impl eframe::App|fn logic\(|fn ui\(' src`.

## Architecture Summary

`src/main.rs:3-23` declares a binary-only application with `app`, `db`, `crypto`, `monitor`, `hotkey`, `platform`, `settings`, and transform/domain modules. `src/platform/mod.rs:12-25` selects a target backend and exposes it through `backend`; `src/app/mod.rs:2374-2482` implements the `eframe::App` logic/UI lifecycle. Cargo uses one binary target and edition 2021 (`Cargo.toml:1-15`).

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium

#### M1. `platform::mod` is substantially more than a thin dispatch facade
- **Evidence** — measured output: `2813 src/platform/mod.rs`. It defines `PasteWorker` (`src/platform/mod.rs:1461`), `PasteNextWorker` (`:1708`), and `build_drag_payload` (`:1964`), alongside target-backend dispatch (`:12-25`). `docs/MULTIPLATFORM_LESSONS.md:9` requires `src/platform/mod.rs` to remain “a thin, 100% safe facade.”
- **Architectural impact** — worker lifecycle and payload serialization are coupled to OS dispatch, enlarging the surface that must be audited for platform changes.
- **Recommendation** — move worker and drag-payload implementations to safe sibling modules; leave backend selection and cross-platform capability functions in `mod.rs`.
- **Migration risk** — low to medium; preserve current `pub(crate)` entry points and tests.

#### M2. Cross-platform application/media code contains OS-specific lint gates
- **Evidence**:
  ```rust
  // src/app/mod.rs:227
  #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
  ```
  ```rust
  // src/media.rs:99
  #[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
  ```
  The normative rule is `docs/MULTIPLATFORM_LESSONS.md:10`: “Eliminate platform `#[cfg]` blocks outside `src/platform/`.”
- **Architectural impact** — weakens the platform boundary and creates platform-specific maintenance in application/media modules.
- **Recommendation** — use a platform capability or a shared helper so the code is used uniformly, or move platform-only behavior into a backend.
- **Migration risk** — low; validate all three CI targets.

### Low
No findings in this category.

## Quick Wins
1. Remove the two out-of-boundary `cfg_attr` allowances after checking target usage.
2. Extract worker and drag-payload code into safe `src/platform/` submodules.

## Recommended Actions
1. Resolve M2 in a narrow patch.
2. Refactor M1 incrementally, running all-platform Clippy/tests at each step.

## Coverage
- Crate/target structure: reviewed; binary-only package, tracked lockfile, and locked CI/release Cargo commands.
- Module boundaries: M1.
- Platform facade: M1 and M2.
- Concurrency ownership: OCR is now a named, bounded worker joined on shutdown (`src/app/mod.rs:295-335`); no finding.
- UI event loop: background events are in `logic()` and input/UI work is in `ui()` (`src/app/mod.rs:2382-2457`); no finding.
- Error/data flow: no additional architectural finding.
- Public API: no public library API surface found.

## Summary of Reports
See the [Comprehensive Review Summary](./COMPREHENSIVE_REVIEW_SUMMARY_2026-12-04.md) for links to all generated reports.
