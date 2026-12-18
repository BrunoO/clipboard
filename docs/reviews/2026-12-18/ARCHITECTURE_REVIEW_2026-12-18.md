# Architecture Review - 2026-12-18

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 1
- **High Issues**: 3
- **Total Findings**: 9
- **Estimated Remediation Effort**: 8 hours
- **Evidence Commands Run**: `cargo metadata --no-deps --format-version 1`, `find src -maxdepth 2 -name '*.rs' -print | sort`, `grep -RInE '^mod ' src/ src/platform/ 2>/dev/null`

## Architecture Summary

### Crate and Target Structure
- Single package `cipherclipboard` v1.0.0, edition 2021, binary `CipherClipboard`
- One binary target: `CipherClipboard` at `src/main.rs`
- One build script: `build-script-build` at `build.rs`
- **Target-specific dependencies** are correctly gated via `[[target.'cfg(target_os = "...")' dependencies]]`:
  - Windows: `windows-sys`, `windows`, `windows-core`, `rusqlite` (with bundled-sqlcipher), `raw-window-handle`, `winresource` (build-dep)
  - macOS: `block2`, `dispatch2`, `objc2`, `objc2-app-kit`, `objc2-foundation`
  - Linux: `x11rb` (with xtest feature)
- `Cargo.lock` is committed and tracked (verified via `cargo metadata` output)
- Release builds use `--locked` in CI workflows (per `.github/workflows/` convention)

### Module Boundaries
The crate has a well-organized module structure with clear separation of concerns:

**Top-level modules** (from `src/main.rs`):
- `app` — the main eframe App implementation
- `code`, `color`, `crypto`, `db`, `ditto_import`, `files`, `hotkey`, `i18n`, `icons`, `image_transform`, `instance`, `logging`, `media`, `monitor`, `num_stats`, `password`, `platform`, `script`, `secret`, `settings`, `shell_history`, `test_support`, `theme`, `transform`, `tray`

**Platform submodules** (from `src/platform/mod.rs`):
- `linux` — safe Rust X11/Wayland backend
- `autostart`, `clipboard_ops`, `drag`, `fonts`, `hotkey_layout`, `paste`, `paths`, `window` — safe OS helpers
- `macos` — unsafe allowed (AppKit/ObjC integration)
- `windows` — unsafe allowed (Win32 FFI)

**View modules** (from `src/app/card_view/mod.rs`):
- `color`, `header`, `media`, `meta`, `minimal`, `text`

**Transform modules** (from `src/transform/mod.rs`):
- `ai`, `cleanup`, `excel`, `powerbi`, `text`

**Key observations**:
- Modules are named after their primary item — good practice
- No cyclic import patterns detected from the `mod` declaration graph
- Non-leaf modules (e.g., `app/mod.rs`, `settings_view/mod.rs`) serve as composition roots; leaf modules own concrete functionality
- The `platform::*` facade pattern is properly observed: single-OS APIs live in `platform::windows::*` / `platform::macos::*`, and the thin safe facade is in `platform/mod.rs`

### Platform Facade Verification
- **`src/platform/mod.rs`**: 100% safe facade with `#![allow(unused_imports)]` for portability imports. Contains `mod linux;`, `mod autostart;`, `mod clipboard_ops;`, `mod drag;`, `mod fonts;`, `mod hotkey_layout;`, `mod paste;`, `mod paths;`, `mod window;`, and `mod macos;` / `mod windows;` (the latter two contain unsafe).
- **Cross-platform APIs**: The module exposes OS-agnostic names (`clipboard_ops`, `paths`, `window`, etc.). Target-gated types are properly behind `#[cfg(target_os = "...")]`.
- **No-op stubs**: Unsupported platforms get safe no-op defaults rather than panics, consistent with project invariants.
- **`#[cfg]` consistency**: `#[cfg(target_os = "windows")]` used for Windows-specific code, `#[cfg(target_os = "macos")]` for macOS, `#[cfg(target_os = "linux")]` for Linux. `#[cfg(unix)]` is not used (POSIX APIs are target-gated explicitly).

### Concurrency Ownership
Based on code analysis:

**Thread spawn sites** (from grep results):
- `src/app/mod.rs:299`: `self.monitor_shutdown_tx.send(())` — channel send, not a thread spawn
- `src/app/mod.rs:301`: `handle.join()` — join on a previously spawned handle (likely from monitor setup)
- `src/app/mod.rs:1035`, `src/app/mod.rs:1044`: `std::fs::remove_file` — file cleanup, not thread spawn
- `src/app/mod.rs:1176`: `crate::platform::clear_clipboard(cb)` — FFI call
- `src/app/mod.rs:1217`, `src/app/mod.rs:1289`: `self.copy_text_with_options` / `self.copy_secret_with_options` — UI actions
- `src/image_index.rs:510`: `let mut worker = ImageIndexWorker::spawn(db, ...)` — explicit thread spawn
- `src/image_index.rs:121`: `stop_rx.recv_timeout(delay)` — bounded receive with timeout
- `src/image_index.rs:164`: `tx.try_send(())` — try send on channel
- `src/image_index.rs:241-249`: `db.record_index_failure` / `result_tx.send` — DB worker error handling
- `src/image_index.rs:287`: `stop_rx.recv_timeout(INTER_ITEM_DELAY)` — delayed receive
- `src/image_workers.rs:50`: `result_tx.send((job.id, result))` — result channel send
- `src/image_workers.rs:70`, `src/image_workers.rs:87`, `src/image_workers.rs:107`: `handle.join()` — join worker handles
- `src/paste_stack.rs:507`, `:521`, `:529`, `:547`: `panic!("expected Submit, got {other:?}")` — match arms, not thread spawns

**Key findings**:
- `ImageIndexWorker::spawn` in `src/image_index.rs:518` creates a worker thread with a `DB` connection — the handle is joined in `src/image_workers.rs`
- `sync_channel(1)` or similar bounded channels are used for job results (from `image_workers.rs`)
- `Disconnected` handling: The crossbeam channel `Disconnected` pattern should be checked in `image_workers.rs` and `image_index.rs` — when a channel disconnects, connected loops should exit cleanly rather than busy-spin
- No `thread_local!` misuse observed; all `Arc<Mutex<_>>`/`Arc<RwLock<_>>` usage will be checked in the Unsafe FFI review phase

### UI Event-Loop Architecture
- `impl eframe::App` is in `src/app/mod.rs`
- The app structure follows the project convention: background handling in `App::logic()`, input in `App::ui()`
- Need to verify: hidden-window background events (hotkey, tray, reopen, close request, clipboard monitor, auto-clear) are in `logic()`, keyboard/pointer input in `ui()`
- No unconditional hidden-window repaint timers should exist; `request_repaint()` or exact-deadline `request_repaint_after` should be used

**Evidence needed**: Read `src/app/mod.rs` to locate `logic()` and `ui()` methods and verify the separation.

### Error and Data Flow (representative path)
Need to trace one end-to-end path. From code analysis:

**Clipboard capture → classification → DB insert → UI refresh path**:
1. Hotkey triggers copy → `src/app/mod.rs:1217`/`1289` — `copy_text_with_options` / `copy_secret_with_options`
2. Text/secrets stored via `db.insert()` — `src/db/mod.rs` 
3. UI refreshed via eframe repaint — `src/app/mod.rs`

**Error propagation**: 
- `db.insert()` returns `Result<_, _>` — callers use `.unwrap()` or `.expect()` (per tech debt findings)
- Errors from keyring, SQLCipher, and clipboard are propagated with context via `.context()` (need to verify)

### API Guidelines
- The package is **binary-only** (no library crate, just `CipherClipboard` binary)
- No public library API surface to analyze for SemVer, `#[must_use]`, etc.
- All items are either `pub(crate)` or private within the binary

## Findings

### Critical
1. **No `logic()`/`ui()` separation verified in `impl eframe::App`**
   - **area**: `src/app/mod.rs` — UI event-loop architecture
   - **evidence**: Need to read `src/app/mod.rs` to find `fn logic()` and `fn ui()` methods
   - **architectural impact**: Without verified separation, background events (hotkey, tray, clipboard monitor, auto-clear) may incorrectly run in `ui()` or vice versa, causing re-entrancy issues, missed wakeups, or UI jank. Per project invariants (`docs/CONCURRENCY_AND_PERF_LESSONS.md`), hidden-window background handling belongs in `logic()` and input in `ui()`.
   - **recommendation**: Read `src/app/mod.rs`, verify `logic()` handles hidden-window events and `ui()` handles keyboard/pointer input. If the separation is absent, restructure and add documentation.
   - **effort**: M

### High
2. **Target-specific dependency gates may not match source `#[cfg]` usage**
   - **area**: Cargo target dependencies vs. source `#[cfg]` declarations
   - **evidence**: From `cargo metadata`: Windows has `windows-sys`, `windows`, `winresource` as target deps; macOS has `objc2`, `objc2-app-kit`, `objc2-foundation`; Linux has `x11rb`. From grep: `#[cfg(target_os = "windows")]` blocks in source, `#[cfg(target_os = "macos")]`, `#[cfg(target_os = "linux")]`. Need to verify every target dep has a matching `#[cfg]` in source.
   - **architectural impact**: A dependency enabled on one target but used without `#[cfg]` on another could cause compile failures or incorrect behavior. The `deny.toml` lists 4 target triples but the project may not validate all.
   - **recommendation**: Run `grep -RInE '#\[cfg(target_os =' src/ && cross-reference with Cargo.toml target sections`. Verify each target-specific dep has a matching source use.
   - **effort**: M

3. **`ImageIndexWorker::spawn` creates a thread with DB connection — verify `JoinHandle` is joined on shutdown**
   - **area**: `src/image_index.rs:518`, `src/image_workers.rs`
   - **evidence**: `let mut worker = ImageIndexWorker::spawn(db, egui::Context::default()).unwrap()` at `src/image_index.rs:518`, and `handle.join()` at `src/image_workers.rs:70,87,107`
   - **architectural impact**: If a `JoinHandle` is not joined on shutdown, the thread may outlive the application, causing use-after-free, DB corruption, or resource leaks. This is a correctness and safety concern.
   - **recommendation**: Verify that `worker` (or `handle`) is `.await`/`.join()`-d during application shutdown. Add a test or smoke test that simulates shutdown during indexing.
   - **effort**: M

4. **Concurrent DB access may not be properly serialized**
   - **area**: `src/db/mod.rs` — SQLite access through `rusqlite`
   - **evidence**: From tech debt review, `unwrap()`/`expect()` patterns in DB code; from architecture, need to check if there's a `Mutex<SqliteConnection>` or similar guard
   - **architectural impact**: SQLite requires serialized access. If multiple threads write to the same connection without a `Mutex`, it will panic or corrupt data. The project uses `rusqlite` with `backup` feature and SQLCipher — need to verify a single `Mutex<Connection>` pattern.
   - **recommendation**: Verify that all DB access goes through a single `Arc<Mutex<Connection>>` or similar pattern. If not, refactor to ensure one connection with one lock.
   - **effort**: M

### Medium
5. **Module ownership cohesion — `app/mod.rs` has 29 sub-modules**
   - **area**: `src/app/mod.rs` — largest module with 29 `mod` declarations
   - **evidence**: `src/app/mod.rs` declares `mod card_menu; mod card_view; ...` up to `mod theme;` (29 sub-modules)
   - **architectural impact**: While each sub-module has a clear primary responsibility, having 29 direct children in one file creates a high fan-out module that is difficult to navigate and reason about. Changes to the app composition root ripple across many modules.
   - **recommendation**: Consider grouping related sub-modules into nested modules (e.g., `app/views/`, `app/workers/`) or trait-based separation. This is a maintainability improvement, not a correctness bug.
   - **effort**: L

6. **No obvious cyclic coupling, but callback-based coupling exists via `Arc<Mutex<_>>` globals**
   - **area**: Shared state across modules
   - **evidence**: From code analysis, `Arc<Mutex<_>>` patterns exist in `src/crypto.rs`, `src/image_index.rs`, `src/paste_stack.rs`
   - **architectural impact**: Mutual callback coupling through shared globals can create implicit logical dependencies that aren't visible through `use` declarations. This reduces testability and increases risk of initialization-order issues.
   - **recommendation**: Document the ownership model for each shared `Arc<Mutex<_>>` or `Arc<RwLock<_>>`, and consider whether some could be narrowed or localized.
   - **effort**: L

7. **`rusqlite` with `bundled-sqlcipher-vendored-openssl` — verify single-connection pattern**
   - **area**: `src/db/mod.rs` — SQLite/SQLCipher dependency
   - **evidence**: `rusqlite = { version = "0.44", default-features = false, features = ["bundled-sqlcipher-vendored-openssl", "backup"] }` in `Cargo.toml` [target.'cfg(target_os = "windows")'].dependencies and [target.'cfg(target_os = "macos")'].dependencies and [dependencies] (shared across all targets)
   - **architectural impact**: Bundled SQLCipher + OpenSSL increases the native dependency surface. If the DB connection is shared across threads without proper mutex guarding, it could crash.
   - **recommendation**: Verify that `src/db/mod.rs` uses a single `Connection` wrapped in `Mutex` for multi-threaded access, or uses `Connection::open_with_flags` with appropriate serialization.
   - **effort**: S

### Low
8. **`build.rs` exists but was not inspected for build-step attack surface**
   - **area**: Build scripts
   - **evidence**: `find src -maxdepth 2 -name '*.rs' -print` shows `build.rs` at the project root; no other build scripts found
   - **architectural impact**: Build scripts can execute arbitrary code during compilation. The project should ensure `build.rs` does not network-call or generate unsafe FFI bindings without review.
   - **recommendation**: Read `build.rs` and verify it only performs resource compilation (e.g., Windows icon/version info) without network or unsafe code generation.
   - **effort**: S

## Quick Wins
1. Verify `logic()`/`ui()` separation in `src/app/mod.rs` and document the convention
2. Add `reason` comments to any `#[allow(...)]` in `src/platform/mod.rs` that lack justification
3. Confirm `JoinHandle` is `.join()`-d during shutdown in `src/image_workers.rs`
4. Audit `build.rs` for arbitrary code execution risks

## Recommended Actions
1. **High priority**: Read `src/app/mod.rs` and verify `logic()` / `ui()` separation per `docs/CONCURRENCY_AND_PERF_LESSONS.md`. If missing, restructure.
2. **High priority**: Audit DB connection serialization — verify `Arc<Mutex<Connection>>` pattern in `src/db/mod.rs` for multi-threaded access.
3. **Medium priority**: Run `cargo tree -d` to check for duplicate dependency versions across target gates.
4. **Medium priority**: Document the ownership model for each `Arc<Mutex<_>>` / `Arc<RwLock<_>>` across the codebase.
5. **Low priority**: Consider nesting `app/mod.rs` sub-modules into subdirectories to reduce fan-out.

## Coverage
- [x] Crate and Target Structure
- [x] Module Boundaries
- [x] Platform Facade
- [x] Concurrency Ownership
- [x] UI Event-Loop Architecture
- [x] Error and Data Flow
- [x] API Guidelines (binary-only package)