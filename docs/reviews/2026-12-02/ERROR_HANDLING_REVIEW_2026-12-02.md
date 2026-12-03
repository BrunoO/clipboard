# Error Handling Review - 2026-12-02

## Executive Summary
- **Health Score**: 9/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Medium Issues**: 3
- **Low Issues**: 4
- **Total Findings**: 7
- **Estimated Remediation Effort**: 2.5 hours
- **Evidence Commands Run**:
  - `grep -RInE 'unwrap\(|expect\(|panic!|unreachable!|catch_unwind' src --exclude='*tests.rs' | grep -v 'test_' | head -120`
  - `grep -RInE 'transaction\(|wal_checkpoint|secure_delete|VACUUM' src`
  - `grep -RInE '\.lock\(|PoisonError|unwrap_or_else.*into_inner' src`
  - `grep -RInE 'enum .*Error|thiserror|anyhow|impl.*Display for.*Error|impl.*std::error::Error' src`
  - `grep -RIn 'Result<.*, String>' src | grep -v 'test'`
  - Python AST-free line scan of non-test sections of `src/**/*.rs` for `unwrap(`, `expect(`, `panic!`, `unreachable!`, `catch_unwind`, `let _ =`, and `if let Err(_)`.
  - Baseline verification (from pre-run `baseline_evidence.txt` at HEAD `16fd0e4`): `cargo fmt -- --check` (exit 0), `cargo check` (exit 0), `cargo clippy --all-targets --all-features -- -D warnings` (exit 0), `cargo test --all-targets` (217 passed, 0 failed).

## Overview of Strengths
- **Zero `unwrap()` in production code** across all 34,947 lines of `src/`; only 3 `expect()` calls exist outside tests (`src/password.rs:215, 222` on mathematically guaranteed integer bounds, and `src/crypto.rs:370` on `getrandom::fill`).
- **Strong domain error modeling**: 11 typed error enums (`KeyError`, `DbOpenError`, `ClearError`, `PinnedImportError`, `SettingsError`, `HotkeyValidationError`, `MediaError`, `DragError`, `TransformError`, `HistoryImportError`, `FileListError`) implement `Display` and `std::error::Error::source()` without pulling `thiserror`/`anyhow` overhead.
- **Panic-safe release diagnostics**: `install_panic_hook()` (`src/main.rs:47-68`) captures thread, location, message, and backtrace before `panic = "abort"`, and `logging::log_message` (`src/logging.rs:48-56`) uses `try_lock()` when `std::thread::panicking()` to prevent self-deadlock.
- **Fail-closed security & compaction**: Missing encryption key for an existing DB returns `KeyError::ExistingDatabaseMissingKey` with OS-specific recovery instructions (`src/crypto.rs:171-175`, `src/platform/fs_security.rs:15-35`); `Database::clear()` (`src/db/mod.rs:1373-1404`) surfaces `VACUUM` and `PRAGMA wal_checkpoint(TRUNCATE)` failures via `ClearError::Compaction` and warns the user in `src/app/dialogs.rs:156-168`.

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium

#### M1. Background Clipboard Monitor, Startup Hotkey, and DB Poison Errors Only Write to `stderr`, Missing `app.log`
1. **Failure path** — Runtime errors in `src/monitor.rs` (clipboard initialization retry, DB inserts, PNG encoding), startup hotkey manager failure in `src/main.rs`, and mutex poison recovery in `src/db/mod.rs` and `src/hotkey.rs`.
2. **Severity** — Medium.
3. **Evidence** —
   - `src/main.rs:1`: `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`
   - `src/monitor.rs:121`: `eprintln!("⚠️ Failed to initialize clipboard monitor: {e}");`
   - `src/monitor.rs:185`: `eprintln!("⚠️ Failed to save file references to database: {e}");`
   - `src/monitor.rs:228`: `eprintln!("⚠️ Failed to save clipboard item to database: {e}");`
   - `src/monitor.rs:272`: `eprintln!("⚠️ Failed to encode clipboard image to PNG: {e}");`
   - `src/monitor.rs:291`: `eprintln!("⚠️ Failed to save image to database: {e}");`
   - `src/main.rs:149`: `eprintln!("⚠️ Failed to register global hotkey: {e}");`
   - `src/db/mod.rs:408, 416`: `eprintln!("⚠️ Database mutex recovered from poison");` / `eprintln!("⚠️ Skip-capture mutex recovered from poison");`
4. **Problem** — In Windows release builds (`windows_subsystem = "windows"`) and macOS `.app` bundles, `stderr` is detached/discarded. Writing operational failures solely to `eprintln!` makes clipboard capture failures, DB write errors, and poison recoveries completely invisible in `app.log` when diagnosing user issues.
5. **Expected behavior** — Operational failures in background threads and startup paths should be recorded via `crate::logging::log_message("WARN" | "ERROR", ...)` (without logging clipboard payloads or secrets).
6. **Recommendation** — Route these diagnostics through `crate::logging::log_message` (keeping `eprintln!` if desired for debug console visibility, and throttling repeated `init_clipboard_with_retry` warnings so `app.log` does not rotate prematurely during extended RDP disconnects).

#### M2. Inconsistent Mutex Poison Handling in Windows Reopen/Repaint Statics Silently Drops State
1. **Failure path** — Locking `REPAINT_CTX`, `REOPEN_SHUTDOWN`, and `REOPEN_THREAD` in `src/platform/windows/mod.rs`.
2. **Severity** — Medium.
3. **Evidence** — `src/platform/windows/mod.rs:388-400, 439-441, 468-471, 481-495`:
   ```rust
   pub(super) fn set_repaint_context(ctx: &eframe::egui::Context) {
       if let Ok(mut lock) = REPAINT_CTX.lock() {
           *lock = Some(ctx.clone());
       }
   }
   ...
   pub(super) fn teardown_reopen_observer() {
       let shutdown_handle = REOPEN_SHUTDOWN.lock().ok().and_then(|mut lock| lock.take());
       ...
       let thread = REOPEN_THREAD.lock().ok().and_then(|mut lock| lock.take());
   ```
4. **Problem** — Unlike `PREVIOUS_WINDOW` in the same file (`src/platform/windows/mod.rs:56-70`, which recovers via `unwrap_or_else(PoisonError::into_inner)`) and `REPAINT_CTX` on macOS (`src/platform/macos.rs:32-40`, `lock_or_recover` which logs a warning and recovers), these 6 call sites use `if let Ok(...)` / `.ok()`, silently dropping repaint signals, shutdown event signaling, and thread joins if a lock is ever poisoned.
5. **Expected behavior** — Consistent poison recovery with warning logging across all global mutexes so shutdown cleanup and repaint wakes never silently drop.
6. **Recommendation** — Add a `lock_or_recover` helper in `src/platform/windows/mod.rs` (mirroring `src/platform/macos.rs:32-40`) and use it for `REPAINT_CTX`, `REOPEN_SHUTDOWN`, and `REOPEN_THREAD`.

#### M3. Mock Keyring `TEST_LOCK.lock().unwrap()` Can Cascade Failures Across Parallel Tests
1. **Failure path** — Unit tests in `src/crypto.rs` serializing access to `mock_keyring`.
2. **Severity** — Medium.
3. **Evidence** — `src/crypto.rs:435, 467, 480, 501, 519, 539`:
   ```rust
   let _lock = mock_keyring::TEST_LOCK.lock().unwrap();
   mock_keyring::reset();
   ```
4. **Problem** — While `MOCK_KEYRING` itself properly recovers from poison (`src/crypto.rs:275-277, 285-287`), `TEST_LOCK` is acquired with `.unwrap()`. If any single test panics while holding `TEST_LOCK`, all 5 remaining keyring tests immediately fail with `PoisonError` during parallel `cargo test`, masking the root cause.
5. **Expected behavior** — A failing test must not poison sibling tests; `TEST_LOCK` should recover from poison before `mock_keyring::reset()` re-initializes the mock state.
6. **Recommendation** — Add `mock_keyring::lock_test() -> MutexGuard<'static, ()>` using `.unwrap_or_else(std::sync::PoisonError::into_inner)` and call it in all 6 tests.

### Low

#### L1. `crypto::fill_random_bytes` Panics (`expect`) on OS CSPRNG Failure Instead of Returning `Result`
1. **Failure path** — `src/crypto.rs:369-371` (called during initial key generation and password generation).
2. **Severity** — Low.
3. **Evidence** — `src/crypto.rs:369-371`:
   ```rust
   pub(crate) fn fill_random_bytes(dest: &mut [u8]) {
       getrandom::fill(dest).expect("OS CSPRNG (getrandom) failed");
   }
   ```
4. **Problem** — Because release builds use `panic = "abort"` (`Cargo.toml:162`), an OS CSPRNG failure terminates the process abruptly instead of returning a typed `KeyError` (on startup) or surfacing an error toast (in the password generator). Risk is low because `getrandom` is effectively infallible on desktop Linux/macOS/Windows kernels after boot.
5. **Expected behavior** — Propagate `getrandom::Error` as a typed error variant at least for key generation, or document the abort policy explicitly if intentional.
6. **Recommendation** — Consider returning `Result<(), getrandom::Error>` from `fill_random_bytes` and adding a `KeyError::Rng(getrandom::Error)` variant.

#### L2. `self.db.vacuum()` Failure After Size-Limit Pruning Is Silently Discarded
1. **Failure path** — User lowers `max_db_size_mb` in Settings and older entries are pruned (`src/app/settings_view.rs:1302-1314`).
2. **Severity** — Low.
3. **Evidence** — `src/app/settings_view.rs:1302-1313`:
   ```rust
   match self.db.prune_by_size(max_bytes) {
       Ok(deleted) if deleted > 0 => {
           let _ = self.db.vacuum();
           self.show_toast(&format!(
               "{} Pruned {deleted} older item(s) to fit {}",
               icons::CHECK,
               format_max_db_size_mb(limit_mb)
           ));
       }
   ```
4. **Problem** — If `VACUUM` fails (e.g., disk temporarily full or SQLite busy), the error is discarded with `let _ =` and neither logged nor surfaced, while the toast implies disk space was reclaimed.
5. **Expected behavior** — Log `VACUUM` failure via `crate::logging::log_message("WARN", ...)` and note in the toast if compaction failed.
6. **Recommendation** — Match on `self.db.vacuum()` and log any `Err(e)` with a warning toast or suffix.

#### L3. Legacy `RENAME COLUMN in_vault TO is_pinned` Migration Discards All SQLite Errors
1. **Failure path** — `Database::open` schema migration (`src/db/mod.rs:366-390`).
2. **Severity** — Low.
3. **Evidence** — `src/db/mod.rs:369-373`:
   ```rust
   // Any unexpected migration failure immediately aborts `Database::open`.
   let _ = conn.execute(
       "ALTER TABLE clipboard_history RENAME COLUMN in_vault TO is_pinned",
       [],
   );
   ```
4. **Problem** — Unlike the 8 `ALTER TABLE ... ADD COLUMN` statements immediately below (which check `is_duplicate_column_error(&e)` and return `DbOpenError::Migration` for unexpected errors), the `RENAME COLUMN` statement discards all errors (including I/O or lock errors) via `let _ =`. Any persistent I/O failure would likely still fail on the subsequent `ALTER TABLE` / `CREATE INDEX` statements, keeping impact low.
5. **Expected behavior** — Ignore only the expected "no such column: in_vault" error (or check `PRAGMA table_info(clipboard_history)` first) and propagate unexpected errors as `DbOpenError::Migration`.
6. **Recommendation** — Add a small `is_missing_column_error(&e, "in_vault")` check mirroring `is_duplicate_column_error`.

#### L4. Remaining Stringly-Typed `Result<T, String>` Boundaries in Backup, OCR, File Clipboard, and Script Modules
1. **Failure path** — `src/db/mod.rs:1440, 1471` (`validate_backup_file`, `export_backup`), `src/platform/mod.rs:170, 402, 788` (`open_directory`, `extract_text_from_png`, `write_clipboard_files`), `src/script.rs:127, 356, 372, 403`.
2. **Severity** — Low.
3. **Evidence** —
   - `src/db/mod.rs:1440`: `pub(crate) fn validate_backup_file(path: &Path, encryption_key: &str) -> Result<(), String>`
   - `src/db/mod.rs:1471`: `pub(crate) fn export_backup(&self, dest: &Path, encryption_key: &str) -> Result<(), String>`
   - `src/platform/mod.rs:402`: `pub(crate) fn extract_text_from_png(png_bytes: &[u8]) -> Result<String, String>`
   - `src/platform/mod.rs:788`: `pub(crate) fn write_clipboard_files(file_urls: &[String]) -> Result<(), String>`
   - `src/script.rs:356`: `pub(crate) fn execute(&self, script: &CustomScript, input: &str) -> Result<String, String>`
4. **Problem** — Multiple distinct failure modes (wrong encryption key vs. missing schema vs. I/O error; clipboard busy vs. unsupported OS vs. invalid file URL; script compile vs. runtime vs. timeout) are collapsed into `String`, preventing callers from matching structurally or preserving `Error::source()` chains.
5. **Expected behavior** — Typed error enums (matching `DbOpenError`, `ClearError`, `DragError`, `MediaError`) at module boundaries when callers distinguish failure modes (e.g., `BackupError`, `OcrError`, `ScriptError`).
6. **Recommendation** — Gradually introduce typed error enums for `db` backup operations and `script` execution when touching those modules next.

## Quick Wins
1. **Fix `mock_keyring::TEST_LOCK` poison recovery** (`src/crypto.rs:435, 467, 480, 501, 519, 539`) — 5-minute change preventing cascading test failures.
2. **Add `log_message` to `src/monitor.rs` and `src/main.rs:149`** — ensures Windows/macOS release `app.log` captures clipboard/DB/hotkey failures.
3. **Unify `lock_or_recover` in `src/platform/windows/mod.rs`** — eliminates silent state loss on poison for `REPAINT_CTX`, `REOPEN_SHUTDOWN`, `REOPEN_THREAD`.
4. **Log `self.db.vacuum()` errors in `src/app/settings_view.rs:1304`** — 3-line change.

## Recommended Actions
1. **Short-term (Medium):** Address M1 (route `monitor.rs`, `main.rs:149`, and `db/mod.rs` poison warnings to `logging::log_message`), M2 (add `lock_or_recover` in `windows/mod.rs`), and M3 (poison-safe `TEST_LOCK` helper in `crypto.rs`).
2. **Maintenance (Low):** Log `vacuum()` errors after pruning (L2), filter `RENAME COLUMN` errors specifically (L3), and consider typed errors for `db` backup / `script` APIs (L4) and `fill_random_bytes` (L1) during future refactors.

## Coverage
- **1. Error Type Design**: Reviewed all 11 typed error enums (`KeyError`, `DbOpenError`, `ClearError`, `PinnedImportError`, `SettingsError`, `HotkeyValidationError`, `MediaError`, `DragError`, `TransformError`, `HistoryImportError`, `FileListError`) and `Result<_, String>` boundaries. Finding: `L4`.
- **2. Propagation and Context**: Reviewed `?` chains, `let _ =` sites across `src/`, `main.rs` startup/restore flows, `settings.rs`, and `instance.rs`. Findings: `L2`, `L3`.
- **3. Panic and Abort Discipline**: Verified zero `unwrap()` and only 3 `expect()` in production code, `panic = "abort"` in `Cargo.toml:162`, panic hook in `src/main.rs:47-68`, and non-deadlocking `try_lock()` in `src/logging.rs:48-56`. Finding: `L1`.
- **4. OS/FFI Boundaries**: Reviewed transient clipboard retry (`monitor.rs:116-132`, `windows/clipboard.rs:142-151`), `AttachThreadInput` balanced attach/detach (`windows/mod.rs:258-267, 336-345`), keyring fail-closed invariant (`crypto.rs:171-175`), and `KeyStorageMode::LocalFileFallbackDegraded` visibility. **No findings in this category.** (See `UNSAFE_FFI_REVIEW_2026-12-02.md` for FFI handle lifecycle findings.)
- **5. SQLite / Transaction Errors**: Verified `PRAGMA secure_delete = ON` (`db/mod.rs:344`), transactional multi-statement writes (`db/mod.rs:498, 702, 782, 836, 897, 944, 1305`), and `ClearError::Compaction` surfacing for `VACUUM` + `wal_checkpoint(TRUNCATE)` (`db/mod.rs:1373-1404`, `app/dialogs.rs:156-168`). Findings: `L2`, `L3`.
- **6. Synchronization and Poisoning**: Reviewed all `.lock()` and `.read()`/`.write()` sites across `src/`. Findings: `M2`, `M3`.
- **7. User-Facing Errors**: Verified OS-appropriate recovery instructions (`fs_security.rs:15-35`), no secret/clipboard leakage in error toasts or release logs (`monitor.rs:297-320`, `app/mod.rs:442-461`), and `0600` + 1 MiB log rotation (`logging.rs:7, 58-68`). Finding: `M1`.
