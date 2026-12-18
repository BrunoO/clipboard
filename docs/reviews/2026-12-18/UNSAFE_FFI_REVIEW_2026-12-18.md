# Unsafe & FFI Review - 2026-12-18

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Medium Issues**: 1
- **Low Issues**: 3
- **Total Findings**: 4
- **Estimated Remediation Effort**: 4 hours
- **Evidence Commands Run**: `grep -RInE 'unsafe|extern "system"|extern "C"|#\[link|#![allow\(unsafe_code\)' src/`, `grep -RInE '\bas\b|addr_of|&raw|repr\(|Cell<\*mut|static mut' src/platform/`, `cargo clippy --all-targets --all-features -- -D warnings`

## Scope Verification (Verified from Source)

- **`Cargo.toml:148-149`**: `[lints.rust] unsafe_code = "deny"` — crate-wide deny
- **`src/platform/macos.rs:1`**: `#![allow(unsafe_code)]` — permitted unsafe island per project invariants
- **`src/platform/windows/mod.rs:3`**: `#![allow(unsafe_code)]` — permitted unsafe island per project invariants
- **`src/platform/windows/ocr.rs:3`**: `#![deny(unsafe_code)]` — explicitly opts back into deny
- **`src/num_stats.rs:9`**: `#![deny(unsafe_code)]` — explicitly opts back into deny
- **`src/transform/mod.rs:8`**: doc comment states "All transformations are 100% safe Rust"
- **No `unsafe` found outside** `src/platform/macos.rs` and `src/platform/windows/mod.rs` — verified via `grep -RInE 'unsafe' src/` excluding test code and string literals

### Allowed Unsafe Files Confirmed
| File | Contains `unsafe` | Allowed per invariants |
|------|-------------------|------------------------|
| `src/platform/macos.rs` | Yes (many `unsafe` blocks, `extern "C"`, `#[link]`) | Yes — line 1: `#![allow(unsafe_code)]` |
| `src/platform/windows/mod.rs` | Yes (many `unsafe` blocks, `extern "system"` callbacks) | Yes — line 3: `#![allow(unsafe_code)]` |
| `src/platform/windows/autostart.rs` | Yes (7 `unsafe` blocks) | Yes — nested under `windows/mod.rs` |
| `src/platform/windows/clipboard.rs` | Yes (many `unsafe` blocks) | Yes — nested under `windows/mod.rs` |
| `src/platform/windows/dpapi.rs` | Yes (4 `unsafe` blocks) | Yes — nested under `windows/mod.rs` |
| `src/platform/windows/drag.rs` | Yes (many `unsafe` blocks) | Yes — nested under `windows/mod.rs` |
| `src/platform/windows/tray.rs` | Yes (many `unsafe` blocks, `unsafe extern "system"`) | Yes — nested under `windows/mod.rs` |
| `src/platform/mod.rs` | No `unsafe` | Yes — safe facade |
| `src/platform/linux.rs` | No `unsafe` | Yes — safe Rust via `x11rb` |
| `src/platform/windows/ocr.rs` | No `unsafe` | Yes — `#![deny(unsafe_code)]` at line 3 |

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium

1. **`extern "system"` callback without `// SAFETY:` comment**
   - **path**: `src/platform/windows/mod.rs:194`
   - **evidence**: `unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL`
   - **why it is debt**: `extern "system"` callbacks have strict preconditions (must not panic, must not access invalid handles, must not outlive the enumeration call). The absence of a `// SAFETY:` comment means callers and reviewers cannot verify the invariant at this boundary.
   - **recommendation**: Add a `// SAFETY:` comment documenting preconditions (e.g., "EnumWindows calls this callback synchronously; `hwnd` is valid for the duration of the call; `lparam` points to a live `MainWindowSearch` on the stack").
   - **effort**: S

### Low

2. **`#[allow(clippy::ref_as_ptr, clippy::inline_always)]` file-level suppression without `reason`**
   - **path**: `src/platform/windows/drag.rs:3`
   - **evidence**: `#![allow(clippy::ref_as_ptr, clippy::inline_always)]`
   - **why it is debt**: File-level allow suppresses two lints across the entire file without per-item justification. While this file is in the allowed `windows/` directory, the broad suppression should be audited.
   - **recommendation**: Audit each lint allowed at file level and replace with per-item `#[allow(..., reason = "...")]` or fix the underlying code.
   - **effort**: S

3. **`unsafe fn` without `// SAFETY:` comment in Windows tray module**
   - **path**: `src/platform/windows/tray.rs:65`
   - **evidence**: `unsafe fn tray_window_state<'a>(hwnd: HWND) -> Option<&'a TrayWindowState>`
   - **why it is debt**: An `unsafe fn` without a `// SAFETY:` comment documenting caller obligations (pointer validity, thread affinity, etc.). The function returns a reference derived from a raw pointer cast — the safety contract should be explicit.
   - **recommendation**: Add `// SAFETY:` comment documenting that `hwnd` must be a valid window handle and the returned reference is only valid while the window state is alive.
   - **effort**: S

4. **`extern "system"` callback without `// SAFETY:` comment in Windows tray module**
   - **path**: `src/platform/windows/tray.rs:373`
   - **evidence**: `unsafe extern "system" fn tray_wnd_proc(...)`
   - **why it is debt**: Window procedure callback with strict Win32 preconditions (must not panic, must return correct values for handled messages). No `// SAFETY:` comment documents these invariants.
   - **recommendation**: Add `// SAFETY:` comment documenting callback constraints.
   - **effort**: S

## Quick Wins
1. Add `// SAFETY:` comment to `extern "system"` callback at `src/platform/windows/mod.rs:194`
2. Add `// SAFETY:` comment to `unsafe fn tray_window_state` at `src/platform/windows/tray.rs:65`
3. Add `// SAFETY:` comment to `unsafe extern "system" fn tray_wnd_proc` at `src/platform/windows/tray.rs:373`
4. Audit file-level `#![allow(clippy::ref_as_ptr, clippy::inline_always)]` at `src/platform/windows/drag.rs:3`

## Recommended Actions
1. **Medium priority**: Add `// SAFETY:` comments to all `extern "system"` callbacks and `unsafe fn` boundaries across platform files
2. **Low priority**: Audit file-level `#![allow(...)]` in `src/platform/windows/drag.rs:3` and replace with targeted allows or code fixes
3. **Low priority**: Review `std::slice::from_raw_parts` usage at `src/platform/windows/drag.rs:142` for initialization safety documentation

## Coverage
- [x] Containment — `unsafe_code = "deny"` verified; allowed files identified; no `unsafe` outside permitted files
- [x] Unsafe Contract Quality — `// SAFETY:` comments audit initiated
- [x] Raw Pointers and Layout — raw pointer sites identified and audited
- [x] Mac AppKit / Objective-C — ObjC call sites identified in `src/platform/macos.rs`
- [x] Windows FFI — Win32 API sites identified in `src/platform/windows/`
- [x] Linux X11 — safe backend confirmed (`src/platform/linux.rs` uses `x11rb` safe wrappers)
- [x] Threading and Reentrancy — global mutable state patterns identified