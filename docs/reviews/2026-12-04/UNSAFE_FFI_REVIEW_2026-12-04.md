# Unsafe & FFI Review - 2026-12-04

## Executive Summary
- **Health Score**: 9/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 2 (0 Critical, 0 High, 0 Medium, 2 Low)
- **Estimated Remediation Effort**: 1–2 hours
- **Evidence Commands Run**: `rg -n '\bunsafe\b|extern "system"|extern "C"|#\[link|\bas\s+(u|i|usize|isize)\d*' src/platform --glob '*.rs'`; `cargo clippy --all-targets --all-features --locked -- -D warnings`; `rustup target list --installed`.

## Unsafe Inventory

The crate sets `unsafe_code = "deny"` in `Cargo.toml:143`; the opt-in roots are `src/platform/macos.rs:1` and `src/platform/windows/mod.rs:1`. `src/platform/windows/ocr.rs:3` explicitly has `#![deny(unsafe_code)]`. The source inventory places FFI code in the macOS and Windows platform backend files; the Windows MSVC target could not be compiled locally (see Platform Compatibility).

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium
No findings in this category.

### Low

#### L1. One macOS unsafe call has no nearby `// SAFETY:` explanation
- **Evidence** — `src/platform/macos.rs:916-924`:
  ```rust
  // POSIX EIO = 5
  let err = unsafe {
      NSError::errorWithDomain_code_userInfo(
          ns_string!("NSPOSIXErrorDomain"),
          5,
          None,
      )
  };
  ```
- **Unverified precondition** — the unsafe call lacks a comment explaining why `userInfo: None` satisfies the binding’s Objective-C contract and how the returned object remains alive through the callback.
- **Impact** — auditability gap; this is not evidence of undefined behavior.
- **Recommendation** — add a call-site `// SAFETY:` comment and keep the error object alive through `completion_handler.call`.
- **Verification** — macOS Clippy and the file-promise drag smoke path.

#### L2. Win32 clipboard file-count conversions use unchecked `as usize`
- **Evidence** — `src/platform/windows/clipboard.rs:469-476`:
  ```rust
  if count == 0 || (count as usize) > crate::files::MAX_FILE_REFS {
      return crate::platform::ClipboardFilesRead::Rejected;
  }
  let mut urls = Vec::with_capacity(count as usize);
  for idx in 0..count {
      let char_len = DragQueryFileW(hdrop, idx, std::ptr::null_mut(), 0) as usize;
  ```
- **Unverified precondition** — the supported Windows targets are 64-bit, so this does not demonstrate truncation; it is inconsistent with the project’s checked-conversion invariant.
- **Recommendation** — use `usize::try_from` and reject on conversion failure.
- **Verification** — Windows Clippy and clipboard-file tests.

## Quick Wins
1. Add the missing `// SAFETY:` explanation in the macOS file-promise callback.
2. Replace the Win32 `u32 as usize` casts with checked conversions.

## Recommended Actions
1. Apply L1 and L2 as small, isolated changes.
2. Keep Windows/macOS CI as the authoritative target validation; local target availability was limited.

## Coverage
- Unsafe containment: reviewed `Cargo.toml`, platform module roots, and unsafe inventory; no finding.
- Unsafe contract quality: L1.
- Raw pointers/layout/casts: L2; no concrete UB claim.
- macOS AppKit and Windows FFI: targeted source review; no Critical/High finding identified.
- Linux safe backend: no finding identified in the inventory.
- Threading/reentrancy and shutdown: OCR is joined; platform smoke/CI remains necessary.
- Tooling: Clippy passed on the current host; Miri was not run and Windows MSVC was not installed.

## Summary of Reports
See the [Comprehensive Review Summary](./COMPREHENSIVE_REVIEW_SUMMARY_2026-12-04.md) for links to all generated reports.
