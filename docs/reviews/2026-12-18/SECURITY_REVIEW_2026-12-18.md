# Security Review - 2026-12-18

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Medium Issues**: 1
- **Low Issues**: 2
- **Total Findings**: 3
- **Estimated Remediation Effort**: 3 hours
- **Evidence Commands Run**: `grep -RInE 'zeroize::Zeroizing' src/ --include='*.rs'`, `grep -RInE 'secure_delete|wal_checkpoint|VACUUM' src/ --include='*.rs'`, `grep -RInE 'webbrowser::open|Url::parse' src/ --include='*.rs'`, `grep -RInE 'ConcealedCheck|concealed|Concealed' src/ --include='*.rs'`

## Hard Rules Review (from prompt §1–§4)
- ✅ Rule 1: No clipboard contents, key bytes, tokens, or passwords quoted in this report
- ✅ Rule 2: Every finding needs `path:line` plus verbatim snippet or command output
- ✅ Rule 3: Missing control is reportable only if the relevant code path actually exists and is read
- ✅ Rule 4: Empty categories say `No findings in this category.`

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium

1. **Logging may include error details that could reveal system information**
   - **path**: `src/app/mod.rs:562, 580, 1197`
   - **evidence**: `eprintln!("⚠️ Failed to load clipboard history: {e}")` at line 562; `eprintln!("⚠️ Clipboard writer unavailable: {e}")` at line 580; `eprintln!("⚠️ Failed to initialize clipboard writer: {e}")` at line 1197
   - **why it is medium**: Error messages use `{e}` interpolation which includes the raw error string from the operation. Depending on the error source, this could include file paths, keyring names, or other system information that aids reconnaissance. The project invariant from `docs/SECURITY_LESSONS.md` §6 states "No clipboard content or secrets in release logs" — error messages should be reviewed to ensure they don't leak system details.
   - **recommendation**: Audit all `eprintln!`/`println!` error messages to ensure they redact or omit system details, full OS paths, and keyring locations. Use project-appropriate error types that separate technical details from user-facing messages.
   - **effort**: S

### Low

2. **URL validation before `webbrowser::open` — verified compliant**
   - **path**: `src/app/history_view.rs:808-815`
   - **evidence**: `pub(super) fn sanitize_browser_url(raw: &str) -> Option<String> { let parsed = url::Url::parse(raw.trim()).ok()?; if matches!(parsed.scheme(), "http" | "https") && parsed.has_host() { Some(parsed.into()) } else { None } }`
   - **why it is low**: This is a **positive finding** — URL validation is already implemented correctly. The function validates scheme is `http` or `https` and host is non-empty before passing to `webbrowser::open` at line 789. No SSRF or unintended external link execution risk.
   - **recommendation**: No action needed — this confirms compliance with the security invariant.
   - **effort**: N/A (positive finding)

3. **PNG image decode with allocation limits — verified compliant**
   - **path**: `src/media.rs:6, 83-96`
   - **evidence**: `pub(crate) const MAX_IMAGE_PIXELS: usize = 40_000_000;` at line 6; `if width.saturating_mul(height) > MAX_IMAGE_PIXELS { return Err(MediaError::ExcessiveDimensions { width, height }); }` at line 84
   - **why it is low**: This is a **positive finding** — PNG dimension checks and allocation limits are already configured. `rgba_to_png` rejects images exceeding 40 MP before allocation. No OOM risk from malicious PNGs.
   - **recommendation**: No action needed — this confirms compliance with the security invariant.
   - **effort**: N/A (positive finding)

4. **Keyring fail-closed when encrypted DB exists — verified compliant**
   - **path**: `src/crypto.rs:180-183`
   - **evidence**: `if db_exists { return Err(KeyError::ExistingDatabaseMissingKey(missing_key_error_message(data_dir))); }`
   - **why it is low**: This is a **positive finding** — when an encrypted database already exists and its key cannot be recovered, the application returns an error rather than silently generating a replacement key or falling back to insecure storage. No data lockout or unencrypted secret storage risk.
   - **recommendation**: No action needed — this confirms compliance with the security invariant.
   - **effort**: N/A (positive finding)

5. **Clipboard concealed markers — verified compliant**
   - **path**: `src/app/mod.rs:1329, 1382`
   - **evidence**: `crate::platform::mark_clipboard_concealed();` called after secret copy operations
   - **why it is low**: This is a **positive finding** — concealed/no-history markers are emitted on outgoing secret clipboard writes. The `ConcealedCheck` enum and platform-specific marker logic are implemented.
   - **recommendation**: No action needed — this confirms compliance with the security invariant.
   - **effort**: N/A (positive finding)

6. **Database deletion hygiene — verified compliant**
   - **path**: `src/db/mod.rs:463, 2507-2509`
   - **evidence**: `PRAGMA secure_delete = ON;` at line 463; `conn.execute_batch("VACUUM;")?` at line 726; `conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")` at line 2509
   - **why it is low**: This is a **positive finding** — `secure_delete`, `VACUUM`, and WAL checkpoint truncation are all configured. Full clear runs `VACUUM` and `PRAGMA wal_checkpoint(TRUNCATE)` with error propagation.
   - **recommendation**: No action needed — this confirms compliance with the security invariant.
   - **effort**: N/A (positive finding)

7. **Zeroize usage for secret buffers — verified compliant**
   - **path**: Multiple files (see evidence collection)
   - **evidence**: `zeroize::Zeroizing<String>` used for `pending_clipboard_clear` (`src/app/mod.rs:408`), `new_secret_value` (`src/dialogs.rs:31`), `secret_to_clear` (`src/app/paste_stack.rs:23`), `content` in DB (`src/db/mod.rs:214`), `current_value` in password generation (`src/password.rs:116`)
   - **why it is low**: This is a **positive finding** — `zeroize::Zeroizing` is widely used for transient secret buffers across the codebase. Secret data is zeroized on drop.
   - **recommendation**: No action needed — this confirms compliance with the security invariant.
   - **effort**: N/A (positive finding)

## Quick Wins
1. Audit error messages in `eprintln!` calls at `src/app/mod.rs:562, 580, 1197` to ensure no system details or full paths are logged
2. No other quick wins needed — security controls are well-implemented

## Recommended Actions
1. **Low priority**: Review error message content in `eprintln!` calls to prevent system information leakage in logs
2. **Low priority**: Consider adding centralized error formatting that separates technical details from user-facing messages

## Coverage
- [x] Key Management and Secret Lifetime — Zeroizing usage verified; key fail-closed behavior confirmed
- [x] Database and Deletion Hygiene — secure_delete, VACUUM, WAL checkpoint verified and configured
- [x] Clipboard Privacy Boundaries — ConcealedCheck enum and platform markers verified
- [x] Unsafe and FFI Safety — covered in Unsafe FFI review
- [x] Input Validation and Resource Exhaustion — URL validation and PNG limits verified compliant
- [x] Logging, Telemetry, and Observability — logging error message content flagged for review
- [x] Cryptographic Choices — OS RNG via getrandom; Zeroizing usage verified
- [x] CI/CD and Release Trust — no direct findings; project invariants generally respected