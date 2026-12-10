# Architecture Review - 2026-12-10

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 2
- **Estimated Remediation Effort**: 2 hours
- **Evidence Commands Run**: `cargo metadata --no-deps --format-version 1`; `cargo tree --locked -e features` (not fully dumped); `find src -maxdepth 2 -type f | sort`; `grep -RInE '^pub |...|impl eframe::App|fn logic\(|fn ui\(' src`

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium
1. **Title** — Windows unsafe allow is inherited by backend submodules, widening the named exception boundary
   - **Severity**: Medium
   - **Evidence**: `src/platform/windows/mod.rs:1-8`
     ```rust
     #![allow(unsafe_code)]

     mod autostart;
     mod clipboard;
     mod dpapi;
     mod drag;
     mod ocr;
     mod tray;
     ```
     `Cargo.toml:185-189`
     ```toml
     [lints.rust]
     unsafe_code = "deny"
     missing_debug_implementations = "warn"
     unreachable_pub = "warn"
     ```
   - **Architectural impact**: The normative invariant names `src/platform/windows/mod.rs` as the allowed unsafe island, but the inherited allow makes `src/platform/windows/{autostart,clipboard,dpapi,drag,ocr,tray}.rs` unsafe-capable as descendants. The actual layout is reasonable (Windows backend split), but the documented boundary and the real boundary are slightly misaligned.
   - **Recommendation**: Either document that “windows/mod.rs and its Windows-only submodules” form the Windows unsafe island, or add explicit narrow allows/comments per submodule.
   - **Migration risk**: Low; documentation/structure only.

### Low
1. **Title** — `platform/mod.rs` carries broad dead-code/clippy allows for cross-platform facade
   - **Severity**: Low
   - **Evidence**: `src/platform/mod.rs:8-12`
     ```rust
     #![allow(clippy::missing_const_for_fn)]

     use std::time::Duration;

     pub(crate) mod fs_security;
     ```
     `src/platform/mod.rs:153-157`
     ```rust
     #[allow(dead_code)]
     #[must_use]
     #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
     pub(crate) fn shell_history_sources_linux() -> Vec<crate::shell_history::HistorySource> {
     ```
   - **Architectural impact**: Minor maintainability noise; the facade intentionally hosts cross-platform stubs/selectors, but repeated allows can hide genuinely dead code over time.
   - **Recommendation**: [Inferred] Periodically prune stale `allow(dead_code)` markers by building/checking target-specific code paths in CI (already partly covered by OS matrix).
   - **Migration risk**: Low.

## Quick Wins
- Add one clarifying comment documenting the Windows unsafe-submodule boundary.
- Audit `platform/mod.rs` dead_code allows during next platform refactor.

## Recommended Actions
1. Align the documented unsafe boundary with the actual Windows submodule layout.
2. Keep facade stubs explicit and safe; avoid adding logic outside platform backends.

## Coverage
- Crate/target structure: reviewed (`Cargo.toml` package/bin/bundle/lints/profiles; `deny.toml` targets).
- Module boundaries: reviewed (`find src -maxdepth 2 -type f`, `mod` declarations in `src/platform/mod.rs` and `src/platform/windows/mod.rs`).
- Platform facade: reviewed. `src/platform/mod.rs` is safe facade; OS backends are target-gated.
- Concurrency ownership: sampled (`grep` for thread/Arc/Mutex/RwLock; `logic()`/`ui()` present). No finding.
- UI event-loop architecture: verified `App::logic()`/`App::ui()` exist (`src/app/mod.rs:2979`, `3032`).
- Error/data flow: sampled (DB clear/VACUUM/WAL path uses transaction/explicit errors; see Error Handling/Security reports).
- Public library API surface: `No public library API surface found.` (`cargo test --doc --locked` => `error: no library targets found in package `cipherclipboard``).
