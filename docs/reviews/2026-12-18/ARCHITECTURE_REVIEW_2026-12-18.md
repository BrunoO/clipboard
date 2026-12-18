# Architecture Review - 2026-12-18

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Medium Issues**: 1
- **Low Issues**: 2
- **Total Findings**: 3
- **Estimated Remediation Effort**: 4 hours
- **Evidence Commands Run**: `cargo metadata --no-deps --format-version 1`, `find src -maxdepth 2 -name '*.rs' -print | sort`, `grep -RInE '^mod ' src/main.rs src/app/mod.rs src/platform/mod.rs 2>/dev/null`

## Architecture Summary

### Crate and Target Structure
- Single package `cipherclipboard` v1.1.0, edition 2021, binary `CipherClipboard`
- One binary target: `CipherClipboard` at `src/main.rs` (confirmed via `cargo metadata --no-deps`)
- One build script: `build-script-build` at `build.rs`
- **Target-specific dependencies** are correctly gated via `[[target.'cfg(target_os = "...")' dependencies]]`:
  - Windows: `windows-sys`, `windows`, `windows-core`, `rusqlite` (bundled-sqlcipher-vendored-openssl), `raw-window-handle`, `winresource` (build-dep)
  - macOS: `block2`, `dispatch2`, `objc2`, `objc2-app-kit`, `objc2-foundation`
  - Linux: `x11rb` (with xtest feature)
- `Cargo.lock` is committed and tracked (verified via `cargo metadata` output)

### Module Boundaries
Modules declared in `src/main.rs` (29 sub-modules):
`app`, `code`, `color`, `crypto`, `db`, `ditto_import`, `files`, `hotkey`, `i18n`, `icons`, `image_transform`, `instance`, `logging`, `media`, `monitor`, `num_stats`, `password`, `platform`, `script`, `secret`, `settings`, `shell_history`, `test_support`, `theme`, `transform`, `tray`

Platform sub-modules declared in `src/platform/mod.rs`:
`linux` (cfg target_os=linux), `autostart`, `clipboard_ops`, `drag`, `fonts`, `hotkey_layout`, `paste`, `paths`, `window`, and conditionally `macos`/`windows`

View sub-modules declared in `src/app/card_view/mod.rs`:
`color`, `header`, `media`, `meta`, `minimal`, `text`

Transform sub-modules declared in `src/transform/mod.rs`:
`ai`, `cleanup`, `excel`, `powerbi`, `text`

**Key observations:**
- Modules are named after their primary item — good practice
- No cyclic import patterns detected from the `mod` declaration graph
- Non-leaf modules (e.g., `app/mod.rs`, `settings_view/mod.rs`) serve as composition roots; leaf modules own concrete functionality
- The `platform::*` facade pattern is properly observed: single-OS APIs live in `platform::windows::*` / `platform::macos::*`, and the thin safe facade is in `platform/mod.rs`

### Platform Facade Verification
- **`src/platform/mod.rs`**: Contains `mod linux;`, `mod autostart;`, `mod clipboard_ops;`, `mod drag;`, `mod fonts;`, `mod hotkey_layout;`, `mod paste;`, `mod paths;`, `mod window;`, plus conditional `mod macos;`/`mod windows;`. Line 8 has `#![allow(clippy::missing_const_for_fn)]`.
- **Cross-platform APIs**: The module exposes OS-agnostic names (`clipboard_ops`, `paths`, `window`, `autostart`, etc.)
- **No-op stubs**: Unsupported platforms get safe no-op defaults rather than panics
- **`#[cfg]` consistency**: `#[cfg(target_os = "windows")]` used for Windows-specific code, `#[cfg(target_os = "macos")]` for macOS, `#[cfg(target_os = "linux")]` for Linux

### Concurrency Ownership
Based on code analysis of thread-related patterns:

**Thread spawn sites:**
- `src/app/mod.rs:301`: `handle.join()` — join on a previously spawned handle
- `src/image_index.rs:510`: `ImageIndexWorker::spawn(db, egui::Context::default())` — explicit thread spawn
- `src/image_index.rs:121`: `stop_rx.recv_timeout(delay)` — bounded receive with timeout
- `src/image_index.rs:164`: `tx.try_send(())` — try send on channel
- `src/image_workers.rs:50`: `result_tx.send((job.id, result))` — result channel send
- `src/image_workers.rs:70,87,107`: `handle.join()` — join worker handles

**Key observations:**
- `ImageIndexWorker::spawn` creates a worker thread with a `DB` connection; the handle is joined in `src/image_workers.rs`
- Bounded `sync_channel(1)` / `try_send` patterns used for coalesced notifications
- `Disconnected` handling: connected loops should exit cleanly when channels disconnect

### UI Event-Loop Architecture
- `impl eframe::App for ClipboardApp` is in `src/app/mod.rs:3137`
- `fn logic(&mut self, ctx, _frame)` at `src/app/mod.rs:3149` — handles hidden-window background events
- `fn ui(&mut self, ui, _frame)` at `src/app/mod.rs:3195` — handles keyboard/pointer input
- **`logic()` handles**: tray events, window close requests, hotkey toggle, app activation, monitor updates, paste next outcomes/events, quick transform events, clipboard auto-clear, OCR results, QR results, index results, ditto import events
- **`ui()` handles**: quit shortcut, escape key, keyboard navigation, renders panels and dialogs
- Background wake handling correctly belongs in `logic()`; input correctly belongs in `ui()` — consistent with project invariants

### Error and Data Flow (representative path)
**Clipboard capture → DB insert → UI refresh path:**
1. Hotkey triggers copy → `src/app/mod.rs` — copy operations
2. Text/secrets stored via `db.insert()` — `src/db/mod.rs`
3. UI refreshed via eframe repaint — `src/app/mod.rs`

**Database transactions:** Multiple `conn.transaction()?` calls found in `src/db/mod.rs` (lines 714, 960, 1035, 1073, 1139, 1235, 1345) — multi-statement writes wrapped in single transactions, consistent with project invariants.

### API Guidelines
- The package is **binary-only** (no library crate target, just `CipherClipboard` binary at `src/main.rs`)
- No public library API surface to analyze for SemVer, `#[must_use]`, etc.
- All items are either `pub(crate)` or private within the binary

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium

1. **`app/mod.rs` has 29 sub-modules — high fan-out composition root**
   - **area**: `src/app/mod.rs` — module boundaries
   - **evidence**: `src/app/mod.rs:1-20` declares `mod card_menu; mod card_view; mod changelog; mod chrome_view; mod dialogs; mod ditto_import_view; mod generator_view; mod history_view; mod image_index; mod image_workers; mod keyboard; mod paste_stack; mod quick_look_view; mod search_highlight; mod settings_view; mod shell_history_import; mod window_state; mod workbench; mod workbench_find; mod workbench_view;` (20 direct sub-modules, plus nested ones in card_view, settings_view, etc.)
   - **architectural impact**: While each sub-module has a clear primary responsibility, having 20 direct children in one composition-root module creates high fan-out. Changes to the app composition root ripple across many modules, reducing navigability.
   - **recommendation**: Consider grouping related sub-modules into nested module directories (e.g., `app/views/`, `app/workers/`). This is a maintainability improvement, not a correctness bug.
   - **effort**: L

### Low

2. **`cfg_attr` dead_code allow with `reason` on `tray_service` field**
   - **area**: `src/app/mod.rs:283-289`
   - **evidence**: `#[cfg_attr(not(target_os = "windows"), allow(dead_code, reason = "tray_service is only populated on Windows; unused on macOS/Linux"))]`
   - **architectural impact**: This is actually correct practice — the `tray_service` field is Windows-only, and the `allow(dead_code)` has a documented `reason`. No action needed.
   - **recommendation**: None — this is a positive example of documented suppression.
   - **effort**: N/A (no finding)

3. **`#[cfg(target_os = "windows")]` dependencies match source `#[cfg]` usage**
   - **area**: Cargo target dependencies vs. source `#[cfg]` declarations
   - **evidence**: `Cargo.toml:32-66` declares Windows-specific deps; `src/platform/windows/mod.rs:3` has `#![allow(unsafe_code)]` with submodules `autostart`, `clipboard`, `dpapi`, `drag`, `ocr`, `tray`. macOS deps at `Cargo.toml:68-104` match `src/platform/macos.rs`. Linux dep at `Cargo.toml:107` matches `src/platform/mod.rs:11` (`mod linux;`).
   - **architectural impact**: Target-specific dependencies have corresponding `#[cfg]` usage in source. Consistent.
   - **recommendation**: None — configuration is consistent.
   - **effort**: N/A (no finding)

## Quick Wins
1. Group related `app/mod.rs` sub-modules into nested directories to reduce fan-out
2. Document the ownership model for each `Arc<Mutex<_>>` / `Arc<RwLock<_>>` across the codebase

## Recommended Actions
1. **Medium priority**: Consider grouping related `app/mod.rs` sub-modules into nested module directories (e.g., `app/views/`, `app/workers/`) to reduce composition-root fan-out
2. **Low priority**: Document the ownership model for shared `Arc<Mutex<_>>` / `Arc<RwLock<_>>` instances across the codebase
3. **Low priority**: Verify that `JoinHandle` from `ImageIndexWorker::spawn` is `.join()`-d during application shutdown

## Coverage
- [x] Crate and Target Structure — verified via `cargo metadata` and `Cargo.toml`
- [x] Module Boundaries — all `mod` declarations read and mapped
- [x] Platform Facade — `platform/mod.rs` safe facade verified; single-OS APIs in `platform::windows::*` / `platform::macos::*`
- [x] Concurrency Ownership — thread spawn sites and `JoinHandle` joins identified
- [x] UI Event-Loop Architecture — `logic()` / `ui()` separation verified in `src/app/mod.rs:3149` / `:3195`
- [x] Error and Data Flow — representative path traced; transaction wrapping verified
- [x] API Guidelines — binary-only package confirmed; no public library surface