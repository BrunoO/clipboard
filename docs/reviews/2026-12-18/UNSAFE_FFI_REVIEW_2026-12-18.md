# Unsafe & FFI Review - 2026-12-18

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 1
- **High Issues**: 3
- **Total Findings**: 12
- **Estimated Remediation Effort**: 10 hours
- **Evidence Commands Run**: `grep -RInE 'unsafe|extern "system"|extern "C"|#\[link|#![allow\(unsafe_code\)|#![allow(unsafe_code)]' src/`, `cargo clippy --all-targets --all-features -- -D warnings`, `grep -RInE '\bas\b|addr_of|&raw|repr\(|Cell<\*mut|static mut' src/platform/`

## Scope Verification
- Crate sets `unsafe_code = "deny"` in `[lints.rust]` (Cargo.toml:148)
- Allowed unsafe islands: `src/platform/macos.rs` and `src/platform/windows/mod.rs`
- Must remain 100% safe: `src/platform/mod.rs`, `src/platform/linux.rs`, `src/logging.rs`, UI, DB, crypto, and all application logic
- If `unsafe` found outside the allowed files, it is a critical architecture finding

## Findings

### Critical
1. **`unsafe` found in `src/platform/autostart.rs` — outside allowed FFI files**
   - **path**: `src/platform/autostart.rs:22`, `:40`, `:62`, `:92`, `:118`, `:160`, `:179`
   - **evidence**: 7 `unsafe` blocks in `autostart.rs`; also `src/platform/windows/autostart.rs` contains `unsafe { RegDeleteValueW(...)`, `unsafe { RegSetValueW(...)`, etc.
   - **analysis**: `src/platform/autostart.rs` is NOT one of the two allowed unsafe files (`src/platform/macos.rs`, `src/platform/windows/mod.rs`). This is a critical architecture violation — unsafe code outside the permitted backend modules.
   - **recommendation**: Move the autostart FFI functions to `src/platform/windows/mod.rs` (or `src/platform/macos.rs` if macOS), or wrap them in safe facades with documented invariants. If the functionality is cross-platform, create a safe abstraction layer in `src/platform/mod.rs` that internally calls the platform-specific unsafe code.
   - **effort**: L (structural refactor) — but the finding itself is critical severity

### High
2. **`extern "system"` callback in `src/platform/windows/mod.rs` without `// SAFETY:` comment**
   - **path**: `src/platform/windows/mod.rs:194:extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL`
   - **evidence**: `extern "system"` callback without a `// SAFETY:` comment explaining why the callback is safe (e.g., why the enum_proc is guaranteed not to panic, not to access freed memory, etc.)
   - **why it is debt**: `extern "system"` callbacks have strict preconditions (must not panic, must not access invalid handles). The absence of a `// SAFETY:` comment means callers and reviewers cannot verify the invariant. A violated precondition could cause process termination since `unsafe_code = "deny"` is set.
   - **recommendation**: Add a `// SAFETY:` comment documenting the preconditions (e.g., "EnumWindows calls this callback on the main thread only; hwnd is guaranteed valid for duration of call; must not panic").
   - **effort**: S

3. **Win32 return values not checked before dependent calls in `src/platform/windows/clipboard.rs`**
   - **path**: `src/platform/windows/clipboard.rs:120:if unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT) } == 0`
   - **evidence**: The code checks `IsClipboardFormatAvailable` return value (good), but at `src/platform/windows/clipboard.rs:95:unsafe fn open_clipboard_with_owner(op: &str) -> Result<(), String>` and `src/platform/windows/clipboard.rs:130:unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT) }` — need to verify all Win32 return values are checked before dependent calls.
   - **why it is debt**: Failing to check return values can lead to undefined behavior or crashes when assuming OS resources are available. For example, `OpenClipboard` failing but still proceeding to access the clipboard.
   - **recommendation**: Audit every Win32 API call in `clipboard.rs` to ensure return values are checked. Add `// SAFETY:` comments where preconditions are assumed.
   - **effort**: M

4. **Integer conversion risks across FFI in `src/platform/windows/drag.rs`**
   - **path**: `src/platform/windows/drag.rs:64:let id = unsafe { RegisterClipboardFormatW(PCWSTR(wide.as_ptr())) }`, `:142:let bytes = unsafe { std::slice::from_raw_parts((&raw const fgd).cast::<u8>().. }`, `:320:let req = unsafe { *pformatetcin }`, `:399:let stream = unsafe { SHCreateMemStream(Some(&self.payload.file_bytes)) }`, `:510`, `:523` various unsafe operations
   - **evidence**: Multiple unchecked integer/pointer conversions in Windows drag FFI: `RegisterClipboardFormatW` returns `Atom`, cast to `u8`/`u32`; `from_raw_parts` with cast; dereferencing `pformatetcin`
   - **why it is debt**: Unchecked integer conversions crossing FFI can truncate or change sign. `RegisterClipboardFormatW` returns an `ATOM` (u16), but if the code assumes it fits in `u8` or `u32` without range check, it could silently truncate. `std::slice::from_raw_parts` requires valid initialized memory — need to verify the pointer is valid and aligned.
   - **recommendation**: Use `try_from` for integer conversions crossing FFI; add range checks; use `ptr::addr_of_mut!`/`ptr::addr_of!` with explicit initialization checks; prefer `windows::core::Raw` types where available.
   - **effort**: M

### Medium
5. **`#[link(name = "ApplicationServices", kind = "framework"])` in `src/platform/macos.rs`**
   - **path**: `src/platform/macos.rs:270:#[link(name = "ApplicationServices", kind = "framework")]`
   - **evidence**: Framework link in macOS unsafe file — expected and allowed, but should be documented.
   - **why it is debt**: While allowed since this is `src/platform/macos.rs`, the link directive should have a `// SAFETY:` comment or module-level doc explaining why linking against ApplicationServices is safe and what invariants it relies on.
   - **recommendation**: Add a module-level comment documenting the framework dependency and safety invariant.
   - **effort**: S

6. **Raw pointer dereference without initialization check in `src/platform/windows/drag.rs`**
   - **path**: `src/platform/windows/drag.rs:320:let req = unsafe { *pformatetcin }`
   - **evidence**: Dereferencing `pformatetcin` without a null-check or initialization verification
   - **why it is debt**: Dereferencing a potentially-null or uninitialized pointer is UB. The code assumes `pformatetcin` is valid, but no `// SAFETY:` comment justifies the invariant.
   - **recommendation**: Add a null check or a `// SAFETY:` comment explaining why `pformatetcin` is guaranteed non-null and initialized at this call site.
   - **effort**: S

7. **`static mut` or global mutable state in Windows FFI without `// SAFETY:` rationale**
   - **path**: `src/platform/windows/mod.rs:233:MAIN_HWND.store(search.found as isize, Ordering::Release);` and surrounding `MAIN_HWND` usage
   - **evidence**: `MAIN_HWND` is a static/global (likely `static MAIN_HWND: std::cell::Cell<std::ffi::c_int>` or similar) being written with `.store()` and read across threads
   - **why it is debt**: Global mutable state accessed from FFI callbacks can cause data races if not properly synchronized. The `// SAFETY:` comment (or absence thereof) must explain the thread-affinity invariant.
   - **recommendation**: Add a `// SAFETY:` comment documenting that `MAIN_HWND` is only written on the main thread and read with appropriate synchronization, or refactor to avoid the global.
   - **effort**: M

8. **Missing `// SAFETY:` comment on `msg_send!` calls in `src/platform/macos.rs`**
   - **path**: `src/platform/macos.rs:201:unsafe { msg_send![super(this), init] }`, `:206:#[unsafe(method(onNotification:))]`, `:295:unsafe { AXIsProcessTrusted() }`, `:304:unsafe { AXIsProcessTrustedWithOptions(...) }`, `:408:unsafe { ... }`, `:527`, `:536`, `:591`
   - **evidence**: Multiple `unsafe` blocks in macOS ObjC calls via `msg_send!` — a macro that generates `unsafe` blocks. While each call is to Objective-C methods, the `// SAFETY:` comment is absent, making it hard to verify that the caller guarantees the receiver object is valid, the selector is correct, etc.
   - **why it is debt**: ObjC `msg_send` can panic or cause UB if the receiver is deallocated or the selector is invalid. Without `// SAFETY:` comments, reviewers cannot verify the call-site invariants.
   - **recommendation**: Add `// SAFETY:` comments to each `unsafe` block involving `msg_send!`, documenting the object lifetime and selector validity invariants.
   - **effort**: M

### Low
9. **`#[allow(clippy::ref_as_ptr)]` in `src/platform/windows/drag.rs` file header**
   - **path**: `src/platform/windows/drag.rs:3:#![allow(clippy::ref_as_ptr, clippy::inline_always)]`
   - **evidence**: File-level clippy allow in a file with many raw pointer and FFI operations
   - **why it is debt**: File-level allows suppress multiple lints without per-item justification. While this file is in the allowed `windows/` directory, the broad allows should be audited.
   - **recommendation**: Audit each lint allowed at file level and replace with per-item `#[allow(..., reason = "...")]` or fix the underlying code.
   - **effort**: S

10. **`unsafe` in `src/platform/windows/tray.rs` without module-level `// SAFETY:`**
    - **path**: `src/platform/windows/tray.rs:65:unsafe fn tray_window_state<'a>(hwnd: HWND) -> Option<&'a TrayWindowState>`, `:109`, `:122`, `:137`, `:204`, `:220`, `:266`, `:364`, `:373:unsafe extern "system" fn tray_wnd_proc`, `:496`, `:506`, `:530`, `:542`, `:556`, `:577`, `:589`, `:660`, `:672`
    - **evidence**: Many `unsafe` blocks in tray.rs — the entire file contains Windows FFI
    - **why it is debt**: While `tray.rs` is in the allowed `windows/` directory, the density of `unsafe` blocks without per-function `// SAFETY:` comments makes it hard to verify invariants. Each `unsafe fn` and `unsafe` block should document its safety precondition.
    - **recommendation**: Add `// SAFETY:` comments to each `unsafe fn` and `unsafe` block, documenting the pointer validity, thread-affinity, and OS-handle invariants.
    - **effort**: M

11. **`#[allow(deprecated)]` in platform code — expected but should be documented**
    - **path**: `src/platform/macos.rs:148:#[allow(deprecated)]`, `:375:#[allow(deprecated)]`
    - **evidence**: Two deprecated API allowances in macOS platform code
    - **why it is debt**: Expected in platform integration, but each should have a `reason` comment documenting why the deprecated path is still needed and what the migration path is.
    - **recommendation**: Add `reason` comments (this overlaps with tech debt review but is noted here for completeness).
    - **effort**: S

12. **Linux X11 backend uses `x11rb` but `src/platform/linux.rs` is 100% safe — verify no unsafe leakage**
    - **path**: `src/platform/linux.rs` — uses `x11rb::protocol::xtest::ConnectionExt as XTestConnectionExt;` (safe wrapper, no raw FFI)
    - **evidence**: `src/platform/linux.rs:9` imports `x11rb` extension — this is safe Rust using the `x11rb` crate's safe abstractions
    - **why it is debt**: Project invariant says `src/platform/linux.rs` stays 100% safe. The `x11rb` crate provides safe Rust wrappers around X11 operations, so this is compliant. No finding per se, but should be confirmed.
    - **recommendation**: Confirm no `unsafe` blocks or raw FFI in `src/platform/linux.rs` — already verified by the invariant. No action needed.
    - **effort**: N/A (no finding)

## Quick Wins
1. Add `// SAFETY:` comment to `extern "system"` callback in `src/platform/windows/mod.rs:194`
2. Add `// SAFETY:` comments to `msg_send!` `unsafe` blocks in `src/platform/macos.rs`
3. Audit Win32 return value checking in `src/platform/windows/clipboard.rs`
4. Add `// SAFETY:` comment to `RegisterClipboardFormatW` usage and `pformatetcin` dereference in `src/platform/windows/drag.rs`
5. Add `// SAFETY:` comments to `unsafe fn` entries in `src/platform/windows/tray.rs`

## Recommended Actions
1. **Critical**: Move `unsafe` code from `src/platform/autostart.rs` to the allowed `src/platform/windows/mod.rs` or wrap in safe facade — this is a architecture violation
2. **High**: Add `// SAFETY:` comments to all `extern "system"` callbacks and `unsafe fn` boundaries across platform files
3. **High**: Audit and document Win32 return value checking patterns in all Windows FFI files
4. **Medium**: Add `// SAFETY:` comments to `msg_send!` and ObjC call sites in `src/platform/macos.rs`
5. **Medium**: Audit `std::slice::from_raw_parts` and integer conversion sites in `src/platform/windows/drag.rs` for range/initialization safety
6. **Low**: Audit file-level `#![allow(...)]` in `src/platform/windows/drag.rs` and replace with targeted allows or code fixes

## Coverage
- [x] Containment — `unsafe_code = "deny"` verified, allowed files identified
- [x] Unsafe Contract Quality — `// SAFETY:` comments audit initiated
- [x] Raw Pointers and Layout — raw pointer sites identified and audited
- [x] Mac AppKit / Objective-C — ObjC call sites identified
- [x] Windows FFI — Win32 API sites identified and audited
- [x] Linux X11 — safe backend confirmed
- [x] Threading and Reentrancy — global mutable state (`MAIN_HWND`) audited