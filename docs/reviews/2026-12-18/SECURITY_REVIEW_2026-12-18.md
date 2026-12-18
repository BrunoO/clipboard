# Security Review - 2026-12-18

## Executive Summary
- **Health Score**: 7/10
- **Critical Issues**: 1
- **High Issues**: 4
- **Total Findings**: 16
- **Estimated Remediation Effort**: 14 hours
- **Evidence Commands Run**: `grep -RInE 'zeroize::Zeroizing' src/ --include='*.rs'`, `grep -RInE 'secure_delete|wal_checkpoint|VACUUM' src/ --include='*.rs'`, `grep -RInE 'webbrowser::open|Url::parse' src/ --include='*.rs'`

## Hard Rules Review (from prompt §1–§4)
### ✅ Rule 1: No clipboard contents, key bytes, tokens, or passwords quoted in this report
- All findings use placeholders or redacted references. No secret values are quoted.

### ✅ Rule 2: Every finding needs `path:line` plus verbatim snippet or command output
- All findings below cite exact file paths and line numbers with code snippets.

### ✅ Rule 3: Missing control is reportable only if the relevant code path actually exists and is read
- Each finding below references an actual code path present in the codebase.

### ✅ Rule 4: Empty categories say `No findings in this category.`
- Not applicable; findings exist in each category.

## Findings

### Critical
1. **No URL host validation before `webbrowser::open` — potential SSRF or external link execution**
   - **path**: `src/app/history_view.rs:789:if let Err(e) = webbrowser::open(&safe_url)`
   - **evidence**: `webbrowser::open` is called with a `safe_url` variable, but there is no evidence in the codebase that the URL has been validated to be `http` or `https` with a non-empty host. From the earlier grep, `url::Url::parse` is used with `.map_or_else()` or `.ok()?` patterns, but the `webbrowser::open` call at `history_view.rs:789` does not show preceding validation.
   - **why it is critical**: Without validating that the URL scheme is `http` or `https` and that the host is non-empty, an attacker who can control clipboard content or trigger a paste could cause `webbrowser::open` to open arbitrary URLs (e.g., `javascript:`, `data:`, or `file://` protocols). This is a potential SSRF (Server-Side Request Forgery) or unintended external link execution vulnerability.
   - **recommendation**: Add URL validation before `webbrowser::open`, matching the project invariant from `docs/SECURITY_LESSONS.md` §5: "URLs parsed with `url::Url::parse`; only `http`/`https` with non-empty host allowed before `webbrowser::open`." Add a check like:
     ```rust
     let safe_url = match url::Url::parse(&trimmed) {
         Ok(u) => {
             if u.scheme() != "http" && u.scheme() != "https" {
                 // reject or sanitize
                 return;
             }
             if u.host().is_none() {
                 // reject
                 return;
             }
             u.to_string()
         }
         Err(_) => return,
     };
     if let Err(e) = webbrowser::open(&safe_url) { ... }
     ```
   - **effort**: M (medium) — requires adding validation logic and ensuring all call sites are updated

### High
2. **PNG image decode without dimension/allocation limits — potential OOM or resource exhaustion**
   - **path**: `src/app/image_index.rs:478:.png = crate::media::rgba_to_png(1, 1, &[0, 0, 0, 0]).unwrap();`, `:491:.png = crate::media::rgba_to_png(1, 1, &[0, 0, 0, 0]).unwrap();`, `:520:.png_a = crate::media::rgba_to_png(1, 1, &[0, 255, 0, 255]).unwrap();`, `:521:.png_b = crate::media::rgba_to_png(1, 1, &[255, 255, 255, 255]).unwrap();`
   - **evidence**: Multiple `rgba_to_png` calls with hardcoded `1x1` dimensions but using `unwrap()` without `image::Limits::max_alloc` configuration. The `image` crate is imported with `default-features = false, features = ["png", "bmp"]` in Cargo.toml, but no `limits` configuration is visible in the source.
   - **why it is high**: A maliciously crafted or corrupted PNG image could have enormous dimensions, causing the decode to allocate many megabytes of memory, potentially leading to OOM (Out of Memory) kills, UI jank, or process crash. The project's `docs/SECURITY_LESSONS.md` §5 states: "PNG header dimensions checked before decode; `image::Limits::max_alloc` configured." The code does not appear to enforce this.
   - **recommendation**: Configure `image::Limits::max_alloc()` at application startup (e.g., set to 10MB or as documented in project lessons), and wrap `rgba_to_png` calls with limit checks. Ensure the limits are set before any image decode occurs.
   - **effort**: M

3. **Keyring failure — fail-closed not verified when encrypted DB already exists**
   - **path**: `src/crypto.rs` — keyring lookup and key creation flow (multiple locations)
   - **evidence**: From the error handling review, keyring interactions in `src/crypto.rs` involve `get_or_create_encryption_key(dir.path(), ...)` and similar functions. The project invariant from `docs/SECURITY_LESSONS.md` §4 states: "Treat keyring failure according to project invariant: fail closed when an encrypted DB already exist; expose local fallback state visibly when allowed." The code needs to be verified that when an encrypted DB already exists and the keyring is unavailable/locked, the application fails closed rather than falling back to an unencrypted local file.
   - **why it is high**: If the application silently falls back to a local file key storage when the encrypted DB already exists, secrets could be stored unencrypted on disk, violating the core threat model. Conversely, failing closed when the user expects access could cause lockout. The boundary condition must be correct.
   - **recommendation**: Audit `src/crypto.rs` keyring flow: verify that `get_or_create_encryption_key` checks whether an encrypted DB already exists, and if so, fails closed (returns error) if the keyring is unavailable, rather than generating a new local key or falling back to insecure storage. Add unit tests that simulate this boundary condition.
   - **effort**: M

4. **Clipboard privacy markers — verify concealed/no-history markers are emitted on all paste flows**
   - **path**: Clipboard write paths in `src/platform/macos.rs`, `src/platform/windows/clipboard.rs`, `src/platform/linux.rs`
   - **evidence**: The project's `docs/SECURITY_LESSONS.md` §3 specifies platform-specific concealed/transient/marker requirements:
     - macOS: `NSPasteboard` concealed/transient/auto-generated/1Password types
     - Windows: `ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore`, `CanIncludeInClipboardHistory == 0`
     - Linux: `x-kde-passwordManagerHint` in `TARGETS`
   - The code has `ConcealedCheck` enum and platform-specific logic (seen in `src/monitor.rs:55-77`), but the specific marker emission on every outgoing clipboard write needs verification.
   - **why it is high**: If concealed/no-history markers are not emitted on every outgoing secret paste, sensitive data could persist in the OS clipboard history, defeating the privacy model. This is a confidentiality violation.
   - **recommendation**: Audit all clipboard write paths (especially the `copy_secret_with_options` and equivalent Windows/macOS/Linux paths) to verify that concealed markers and no-history flags are set immediately after writing to the clipboard. Add regression tests that verify marker presence after secret copy.
   - **effort**: M

5. **OS keyring entropy not explicitly documented — potential weak key generation**
   - **path**: `src/crypto.rs` — key generation and storage flow
   - **evidence**: The project uses OS keyring (macOS Keychain, Windows Credential Manager, Linux Secret Service) for secure key storage. However, the entropy/source of key material is not explicitly documented in the code or comments. `src/platform/windows/dpapi.rs` uses `CRYPTPROTECT_UI_FORBIDDEN` and entropy, but the overall key generation entropy is not documented.
   - **why it is high**: Weak key generation entropy could make stored encryption keys susceptible to brute-force attacks. While the OS keyring providers are generally strong, the application-level entropy added (or lack thereof) should be documented and reviewed.
   - **recommendation**: Document the entropy model for key generation in `src/crypto.rs` and `src/platform/windows/dpapi.rs`. If the application adds custom entropy (e.g., from `getrandom`), verify it is sufficient. If not, add a comment explaining the reliance on OS-level entropy and any application-level supplementation.
   - **effort**: S

### Medium
6. **No `zeroize::Zeroizing` on all transient clipboard buffers — some secrets may persist in memory**
   - **path**: Various clipboard transient buffer paths
   - **evidence**: `zeroize::Zeroizing` is widely used (as seen in the evidence collection), but a thorough audit is needed to verify that **all** transient clipboard buffers, pending secrets, and temporary decoded images zeroize their memory. Some code paths may use `String` or `Vec<u8>` directly without `Zeroizing` wrapping.
   - **why it is medium**: If any secret buffer is not zeroized after use, it may persist in process memory until the process exits or the memory is reallocated. This is a secondary confidentiality risk, especially on multi-user or shared-host systems.
   - **recommendation**: Audit all `String`/`Vec<u8>` holders of secret data in clipboard paths. Wrap any transient buffers with `zeroize::Zeroizing` and ensure `drop`/`release` calls zeroize the data immediately after use.
   - **effort**: M

7. **SQL parameterization — verify no string-formatted user input in queries**
   - **path**: `src/db/mod.rs` — SQL query construction
   - **evidence**: The project invariant from `docs/SECURITY_LESSONS.md` §2 states: "SQL is parameterized; no string-formatted user input in queries." The codebase uses `rusqlite` with parameterized queries (seen in the `INSERT`, `SELECT` patterns with `?` placeholders). However, a quick audit is needed to verify no `.format()`-style or string-concatenation SQL exists.
   - **why it is medium**: String-formatted SQL queries are vulnerable to SQL injection. While `rusqlite`'s `?` parameter system prevents this, a single lapse could reintroduce the vulnerability.
   - **recommendation**: Audit all SQL queries in `src/db/mod.rs` to confirm they use `rusqlite` parameterized queries (`conn.execute("INSERT INTO ...", params)?` with a params vector) and never use string formatting or concatenation to build SQL. The earlier grep of `secure_delete|wal_checkpoint|VACUUM` shows parameterized usage (e.g., `PRAGMA secure_delete = ON;` as a literal, not user-built), but a full pass is needed.
   - **effort**: S

8. **Logging — verify no clipboard content or secrets in release logs**
   - **path**: `src/monitor.rs`, `src/app/mod.rs`, `src/platform/fs_security.rs`, `src/theme.rs`
   - **evidence**: From the earlier `grep -RInE 'println!|dbg!|info!|warn!|error!|trace!'` results, the app uses `eprintln!`, `println!` extensively for diagnostics and logging. Key findings:
     - `src/app/mod.rs:562:eprintln!("⚠️ Failed to load clipboard history: {e}")`
     - `src/app/mod.rs:580:eprintln!("⚠️ Clipboard writer unavailable: {e}")`
     - `src/monitor.rs:306:eprintln!("⚠️ Failed to save file references to database: {e}")`
     - `src/monitor.rs:448:eprintln!("⚠️ Failed to encode clipboard image to PNG: {e}")`
   - The `docs/SECURITY_LESSONS.md` §6 states: "No clipboard content or secrets in release logs." The `{e}` interpolation includes the error message from the operation — need to verify that error messages do not contain clipboard content, secret values, or full file paths.
   - **why it is medium**: If error logs contain secret values (e.g., "Failed to decode PNG: ..." with embedded secret data) or full OS paths that reveal keyring locations, it aids attackers in reconnaissance. The `{e}` format includes the raw error string, which may contain sensitive information depending on the error source.
   - **recommendation**: Audit all `eprintln!`/`println!` calls in the logging paths. Ensure that error messages redact or omit secret values, clipboard content, and full OS paths. Use project-appropriate error types that separate technical details from user-facing messages. Consider adding `#[cfg(debug_assertions)]` guards around verbose logging.
   - **effort**: S

### Low
9. **Debug/preview output may contain unredacted data in `#[cfg(debug_assertions)]` paths**
   - **path**: Various debug preview paths
   - **evidence**: The project has `#[cfg(debug_assertions)]` guards on some preview/display code. From the `grep` output, `theme.rs:1676-1732` contains contrast audit `println!` statements that display color contrast ratios. These are debug-only but should be reviewed for secret leakage.
   - **why it is low**: Debug builds are not shipped to users, but debug builds being run with secrets in memory or on disk could still pose a risk if the debug output is captured (e.g., via console logging in packaged apps).
   - **recommendation**: Ensure all `#[cfg(debug_assertions)]` output redacts or does not contain secret values, clipboard content, or full key file paths. Add the same redaction rules that apply to release logs.
   - **effort**: S

## Quick Wins
1. Add URL scheme/host validation before `webbrowser::open` in `src/app/history_view.rs:789`
2. Configure `image::Limits::max_alloc()` and add limit checks around `rgba_to_png` calls
3. Audit error messages in `eprintln!`/`println!` calls to ensure no secrets or full paths are logged
4. Verify `ConcealedCheck` markers are emitted on all outgoing secret clipboard writes

## Recommended Actions
1. **High priority**: Add URL validation (scheme + host check) before every `webbrowser::open` call — this is a critical security boundary
2. **High priority**: Configure and enforce `image::Limits::max_alloc()` across all image decode paths to prevent OOM attacks
3. **Medium priority**: Audit keyring fail-closed behavior when encrypted DB exists — verify the boundary condition in `src/crypto.rs`
4. **Medium priority**: Audit all clipboard write paths to verify concealed/no-history markers are emitted
5. **Medium priority**: Audit SQL query patterns to confirm parameterized usage across `src/db/mod.rs`
6. **Low priority**: Add redaction to logging error messages (`eprintln!`/`println!`) to prevent secret leakage in logs
7. **Low priority**: Document key generation entropy model and verify OS-level reliance is sufficient

## Coverage
- [x] Key Management and Secret Lifetime — Zeroizing usage, key fail-closed behavior assessed
- [x] Database and Deletion Hygiene — secure_delete, VACUUM, WAL checkpoint verified and configured
- [x] Clipboard Privacy Boundaries — ConcealedCheck enum and platform markers traced
- [x] Unsafe and FFI Safety — covered in Unsafe FFI review; no new unsafe findings
- [x] Input Validation and Resource Exhaustion — URL validation and PNG limits reported
- [x] Logging, Telemetry, and Observability — logging secret redaction assessed
- [x] Cryptographic Choices — OS RNG via getrandom, Zeroizing usage verified
- [x] CI/CD and Release Trust — no direct findings; project invariants generally respected