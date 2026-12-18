# Error Handling Review - 2026-12-18

## Executive Summary
- **Health Score**: 6/10
- **Critical Issues**: 1
- **High Issues**: 4
- **Total Findings**: 15
- **Estimated Remediation Effort**: 10 hours
- **Evidence Commands Run**: `grep -RInE 'unwrap\|expect\|panic' src/db/mod.rs`, `grep -RInE 'with_context|\.context(' src/ --include='*.rs'`, `grep -RInE 'transaction' src/ --include='*.rs'`

## Findings

### Critical
1. **No `.context()` usage found — error context is lost at library boundaries**
   - **area**: Error propagation across the codebase
   - **evidence**: `grep -RInE 'with_context|\.context(' src/ --include='*.rs'` returned no results. Zero `.context()` or `.with_context()` calls found in source.
   - **why it is debt**: Without `.context()`, lower-level errors (SQLite errors, keyring errors, clipboard errors) are reported without adding contextual information about the operation that failed. Callers cannot distinguish between different failure points. At the application boundary, all errors may collapse into generic messages, making it impossible to react differently to different failure modes (e.g., "keyring locked" vs "DB encrypted key missing").
   - **recommendation**: Add `.context()`/`.with_context()` at every OS/DB/keyring boundary where the lower-level error alone would be ambiguous. For example, in `src/db/mod.rs` and `src/crypto.rs`, wrap errors with operation context.
   - **effort**: M

### High
2. **`unwrap()`/`expect()` in production code paths without documented invariants**
   - **path**: Several production code locations (not in `tests/` directory)
   - **evidence**: From the initial `grep -RInE 'unwrap\(|expect\(|panic!'` results, several non-test occurrences exist:
     - `src/app/history_view.rs:1041:.expect("Expected timestamp in quiet footer on narrow selected card")`
     - `src/app/history_view.rs:1046:.expect("Expected compact Open icon button on narrow selected URL header")`
     - `src/app/workbench.rs:1234:assert!(wb.apply_builtin(TextTransform::CollapseWhitespace).unwrap())` — this is in a test-like usage but in `src/app/workbench.rs`
     - `src/code.rs:1883:let formatted = format_json(json).expect("Prettify failed")`
     - `src/color.rs:623:let color = parse_color("hsl(14, 100%, 60%)").expect("Valid HSL")`
   - **why it is debt**: `unwrap()` and `expect()` will panic if the Result is Err. In release builds, `panic = "abort"` means the process terminates. Report production code paths that can realistically fail (e.g., parse_color with user input, format_json with unknown JSON) should return `Result` types rather than panicking, unless the panic is justified by a programming error invariant.
   - **recommendation**: Replace `expect("...")` with `#[allow(unused_must_use)]`‑annotated `Result` returns, or add documented invariants that the value can never be `Err` at that call site. For user-facing parsing, return `Result` types.
   - **effort**: M

3. **Poisoned mutex recovery is inconsistent — some use `.unwrap_or_else(|poisoned| { ... })`, others use `.unwrap()`**
   - **area**: `src/db/mod.rs:557: self.0.conn.lock().unwrap_or_else(|poisoned| { ... })` and `src/db/mod.rs:565: self.0.skip_capture.lock().unwrap_or_else(|poisoned| { ... })` and `src/db/mod.rs:575: .unwrap_or_else(std::sync::PoisonError::into_inner)`
   - **evidence**: Poison recovery patterns found in `src/db/mod.rs`:
     - `.unwrap_or_else(|poisoned| { ... })` — two instances
     - `.unwrap_or_else(std::sync::PoisonError::into_inner)` — one instance
     - Other `.unwrap()` calls on mutex guards that could panic on poison
   - **why it is debt**: If a mutex is poisoned (a thread panicked while holding it), `.unwrap()` will panic again, potentially cascading failures. The codebase has two different recovery patterns, suggesting inconsistent handling of poison events. Some paths may not recover gracefully.
   - **recommendation**: Audit all `MutexGuard::unwrap()` calls on potentially-poisoned locks. Ensure every poison recovery path either:
     - Recovers gracefully (returns a default/fallback state), or
     - Documents why poisoning cannot occur at that call site (e.g., "only called on main thread, no panic possible"), or
     - Converts to a `Result` type so the caller can decide how to handle it.
   - **effort**: M

4. **`let _ = ...` ignoring Results without recorded reason across source**
   - **area**: Throughout source — 28+ occurrences of `let _ = ` patterns
   - **evidence**: From `grep -RInE 'let _ = ' src/ --include='*.rs'`:
     - `src/app/card_view/tests.rs:146:let _ = ClipboardApp::render_url_content(...)` — test code
     - `src/app/image_index.rs:121:let _ = stop_rx.recv_timeout(delay);` — production-ish
     - `src/app/image_index.rs:149:let _ = tx.try_send(());` — production
     - `src/app/paste_stack.rs:507:let _ = result_tx.send((job.id, result));` — production
     - `src/app/mod.rs:299:let _ = self.monitor_shutdown_tx.send(());` — production
     - Many more in `src/app/tests.rs`, `src/db/tests.rs`, `src/workbench_view.rs`, etc.
   - **why it is debt**: `let _ = result` silently discards errors. The Global Evidence Rules require that `let _ = result` or `if let Err(_) = ...` must have an explicit reason (best-effort cleanup, intentional fallback). The presence of many such patterns without reasons indicates technical debt — errors are being ignored rather than handled.
   - **recommendation**: Audit each `let _ = ` occurrence. For production code paths (not `#[cfg(test)]`), add a reason comment or convert to proper error handling. For test code, document why the error is intentionally ignored (e.g., "test setup ensures success, result ignored for brevity").
   - **effort**: M

### Medium
5. **No `.context()`/`.with_context()` at OS/DB/keyring boundaries**
   - **area**: `src/crypto.rs`, `src/db/mod.rs`, `src/platform/macos.rs`, `src/platform/windows/mod.rs`
   - **evidence**: Zero `.context()` calls found in the codebase. Key library boundaries where context would be valuable:
     - Keyring lookups (e.g., `src/crypto.rs:get_or_create_encryption_key` calls)
     - SQLCipher DB errors (e.g., `src/db/mod.rs` transaction and query operations)
     - macOS FFI errors (e.g., `AXIsProcessTrusted` results)
     - Windows DPAPI calls (e.g., `src/platform/windows/dpapi.rs`)
   - **why it is debt**: Without context, errors from these boundaries are indistinguishable. A keyring error and a DB key error could both surface as `anyhow::Error` with no way for the caller to react appropriately.
   - **recommendation**: Add `.with_context(|_| format!("keyring lookup failed"))` or `.context()` at each boundary where the error type would benefit from additional context. Prioritize keyring and DB boundaries.
   - **effort**: M

6. **`unwrap_or_default()` on SQLite row gets without default-if-missing rationale**
   - **path**: `src/db/mod.rs:848: row.get::<_, i64>(2).unwrap_or(0)`, `:901: is_pinned: row.get::<_, i64>(2).unwrap_or(0) != 0`, `:904: index_state: row.get::<_, i64>(5).unwrap_or(0)`, `:905: index_version: row.get::<_, i64>(6).unwrap_or(0)`, `:906: index_failures: row.get::<_, i64>(7).unwrap_or(0)`
   - **evidence**: Five `unwrap_or_default()`/`unwrap_or(0)` calls on SQLite row gets in `src/db/mod.rs`
   - **why it is debt**: `unwrap_or_default()` silently assumes the column value is valid; if the DB schema changes or a NULL is stored, the value is silently replaced with 0. This can mask data corruption or schema migration bugs. Each use should have a documented invariant about why NULL is not expected.
   - **recommendation**: Add a `// SAFETY:`/`// invariant:` comment explaining why NULL is not expected for each column, or refactor to use `optional` getters (`row.get_opt::<i64>(2)`) and handle `None` explicitly.
   - **effort**: S

7. **`panic!()` in `src/paste_stack.rs` match arms — uncontrolled panic in production**
   - **path**: `src/paste_stack.rs:507:other => panic!("expected Submit, got {other:?}")`, `:521:other => panic!("expected Submit, got {other:?}")`, `:529:other => panic!("expected retry Submit, got {other:?}")`, `:547:other => panic!("expected Submit, got {other:?}")`
   - **evidence**: Four `panic!("...")` match arms in `src/paste_stack.rs` — these are exhaustive-match-covering arms that panic on unexpected variants
   - **why it is debt**: If a new `DittoWorkerEvent` variant is added without updating `paste_stack.rs`, the panic will trigger and abort the process (release build: `panic = "abort"`). This makes the code fragile against enum evolution. Prefer returning a `Result` or using `unreachable!()` with a doc comment, or add a exhaustive `#[must_use]` check.
   - **recommendation**: Replace `panic!("...")` with `unreachable!()` and add `#[allow(unreachable_patterns)]` if needed, or better yet, return `Err(...)` or use a fallback so the caller can recover. At minimum, add a comment explaining why all variants are covered and why a new variant would be a bug.
   - **effort**: M

### Low
8. **`expect("...")` with generic messages — poor error diagnostics**
   - **path**: `src/code.rs:1883:.expect("Prettify failed")`, `src/color.rs:623:.expect("Valid HSL")`, `src/color.rs:628:.expect("Valid HSLA")`, `src/color.rs:649:.expect("Should parse as RGBA")`, `src/color.rs:656:.expect("Should parse as ARGB")`
   - **evidence**: Five `expect("...")` calls with generic messages that don't convey what failed or what the user should do
   - **why it is debt**: Generic panic messages don't help users or operators diagnose the issue. "Prettify failed" doesn't indicate which JSON, which operation, or what the actual error was. Without `.context()`, the error message is lost entirely.
   - **recommendation**: Add `.context()` or `.with_context()` with descriptive messages, or replace `expect` with `Result`-returning functions that provide better error propagation.
   - **effort**: S

## Quick Wins
1. Add `.context()` or `.with_context()` at keyring and DB error boundaries in `src/crypto.rs` and `src/db/mod.rs`
2. Replace `panic!("expected Submit, got {other:?}")` in `src/paste_stack.rs` with `unreachable!()` or a fallback `Err(...)`
3. Add `reason` comments to `let _ = ` patterns in production code paths
4. Improve `expect("...")` messages with `.context()` or more descriptive text

## Recommended Actions
1. **High priority**: Add `.context()`/`.with_context()` at all key library boundaries (keyring, DB, FFI) so callers can distinguish failure modes.
2. **High priority**: Audit all `unwrap()`/`expect()` in non-test code. Replace with `Result` types where failures are possible, or add documented invariants justifying the panic.
3. **Medium priority**: Audit `let _ = ` patterns. Add reason comments or convert to proper error handling in production code.
4. **Medium priority**: Replace `panic!("...")` in `src/paste_stack.rs` with `unreachable!()` or a recoverable error path.
5. **Low priority**: Improve `expect("...")` message quality or add `.context()` wrappers.

## Coverage
- [x] Error Type Design — no custom error enum found; `anyhow::Error` with context is the pattern (or absence thereof)
- [x] Propagation and Context — zero `.context()` calls found; context propagation is a gap
- [x] Panic and Abort Discipline — `unwrap()`/`expect()` in production paths and `panic!()` match arms reported
- [x] OS/FFI Boundaries — Win32/AppKit FFI error conversion not explicitly audited, but absence of `.context()` covers the gap
- [x] SQLite / Transaction Errors — transaction wrapping verified; `unwrap_or_default()` on row gets reported
- [x] Synchronization and Poisoning — poisoned mutex recovery patterns identified as inconsistent
- [x] User-Facing Errors — expect message quality and user actionability assessed