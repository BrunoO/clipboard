# Unsafe & FFI Review - 2026-12-10

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 2
- **Estimated Remediation Effort**: 2 hours
- **Evidence Commands Run**: `grep -RInE 'unsafe|extern "system"|extern "C"|#\[link|#!?\[allow\(unsafe_code\)' src`; `grep -RIn "# SAFETY" src/platform`; `cargo clippy --all-targets --all-features --locked -- -D warnings`; `cargo fmt -- --check`

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium
1. **Title** — Unsafe island boundary is wider in practice than the two named files
   - **Severity**: Medium
   - **Evidence**: `Cargo.toml:185-187`
     ```toml
     [lints.rust]
     unsafe_code = "deny"
     missing_debug_implementations = "warn"
     ```
     `src/platform/macos.rs:1`
     ```rust
     #![allow(unsafe_code)]
     ```
     `src/platform/windows/mod.rs:1-8`
     ```rust
     #![allow(unsafe_code)]

     mod autostart;
     mod clipboard;
     mod dpapi;
     mod drag;
     mod ocr;
     mod tray;
     ```
     Windows submodules contain unsafe blocks (e.g. `src/platform/windows/clipboard.rs:40`):
     ```rust
     // SAFETY: `wide` is NUL-terminated and alive for the call; `RegisterClipboardFormatW` returns 0 on failure, which the caller handles.
     let registered = unsafe { RegisterClipboardFormatW(wide.as_ptr()) };
     ```
   - **Violated or unverified precondition**: No UB evidence. The containment invariant is partially ambiguous because unsafe executes in descendant Windows submodules under inherited allow.
   - **Impact**: Architecture/maintenance risk; future unsafe could be added in Windows submodules while appearing outside the two named files.
   - **Recommendation**: Document inherited allowance or add explicit submodule-level allows with the same invariant comment.
   - **Verification**: Code review + `cargo clippy --all-targets --all-features -- -D warnings`.

### Low
1. **Title** — Some unsafe blocks rely on short SAFETY comments; manual OS review still required
   - **Severity**: Low
   - **Evidence**: `src/platform/macos.rs:294-305`
     ```rust
     // SAFETY: `AXIsProcessTrusted` takes no pointers and only queries a global permission flag; no object lifetime is involved.
     unsafe { AXIsProcessTrusted() }
     ...
     // SAFETY: `dict` is a valid, toll-free-bridged `CFDictionary` kept alive for the call.
     let ok = unsafe { AXIsProcessTrustedWithOptions(Retained::as_ptr(&dict).cast::<std::ffi::c_void>()) };
     ```
     `src/platform/windows/dpapi.rs:33-37` (from grep evidence)
     ```rust
     // SAFETY: `pDataIn` and `pEntropy` are input-only per the DPAPI contract; the `.cast_mut()` calls only satisfy `CRYPT_INTEGER_BLOB`'s `*mut u8` field type and are never written through. Both input slices live for the whole call with checked lengths, output is initialized null, and the out-blob buffer is owned by us until `LocalFree`.
     let ok = unsafe {
     ```
   - **Violated or unverified precondition**: Not a confirmed precondition violation. Comments are present, but this review did not execute OS-native FFI smoke tests on Windows/macOS.
   - **Impact**: Residual confidence gap for platform-specific UB/regression risk.
   - **Recommendation**: Keep existing OS smoke/CI coverage and consider Miri for pure helpers only; do not run Miri against real OS FFI calls.
   - **Verification**: Windows/macOS CI + manual smoke tests.

## Quick Wins
- Clarify the inherited Windows unsafe allow scope.
- Keep SAFETY comments adjacent to every unsafe block (already largely satisfied).

## Recommended Actions
1. Align documented unsafe boundary with actual `src/platform/windows/*.rs` layout.
2. Preserve target-OS clippy/test gates for FFI-touching changes.

## Coverage
- Containment: reviewed. `unsafe_code = "deny"` set (`Cargo.toml:185-187`); unsafe usage observed in platform backends only.
- Unsafe contract quality: sampled. SAFETY comments found across macOS and Windows modules (grep counts: macOS 22/19, windows/mod 42/41, clipboard 23/23, dpapi/drag/tray/autostart present).
- Raw pointers/layout: sampled (DPAPI/clipboard/mod use checked pointers and SAFETY comments). No unchecked-cast finding reported.
- macOS AppKit/Objective-C: sampled; main-thread/autoreleasepool/canBecomeMainWindow patterns present (`src/platform/macos.rs:142-170` shows `autoreleasepool` + `canBecomeMainWindow` filter).
- Windows FFI: sampled (`OpenClipboard`/DPAPI/registry/tray code includes SAFETY and return checks in inspected areas).
- Linux X11 (safe backend): `No findings in this category.` (not deeply audited in this pass; module is safe by lint/invariant).
- Threading/reentrancy: sampled; no confirmed issue.
- Tooling: `cargo clippy --all-targets --all-features --locked -- -D warnings` passed. `cargo +nightly miri test` not run (not requested/available evidence in this session).
