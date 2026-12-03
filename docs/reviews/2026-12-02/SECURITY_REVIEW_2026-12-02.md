# Security Review - 2026-12-02

## Executive Summary
- **Health Score**: 9/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 4 (0 Critical, 0 High, 2 Medium, 2 Low)
- **Estimated Remediation Effort**: 2 hours
- **Evidence Commands Run**:
  - `grep -RInE 'allow\(unsafe_code\)|unsafe impl' src`
  - `grep -RInE 'webbrowser::open|Url::parse|image::open|decode\(|Limits' src`
  - `grep -RInE 'Zeroizing|Zeroize|LocalFileFallback|process::exit|subtle|mark_clipboard_concealed|is_clipboard_concealed|is_target_foreground' src`
  - `grep -RInE 'println!|eprintln!|dbg!|info!|warn!|error!|debug!|trace!' src | grep -v 'tests\.rs'`
  - `cargo deny --version; cargo audit --version` *(unavailable/skipped — neither subcommand is installed in this environment)*
  - Direct inspection of `AGENTS.md`, `docs/SECURITY_LESSONS.md`, `Cargo.toml`, `deny.toml`, `.github/workflows/{ci,release,sonarcloud}.yml`, `src/crypto.rs`, `src/platform/fs_security.rs`, `src/platform/windows/{mod,clipboard,dpapi,ocr}.rs`, `src/platform/macos.rs`, `src/platform/linux.rs`, `src/db/mod.rs`, `src/monitor.rs`, `src/media.rs`, `src/password.rs`, `src/logging.rs`, `src/main.rs`, `src/instance.rs`, `src/files.rs`, `src/script.rs`, `src/app/{mod,card_menu,history_view}.rs`

**Baseline Note (HEAD `16fd0e4`):** All normative invariants from `docs/SECURITY_LESSONS.md` are enforced in code and CI. Crate-wide `unsafe_code = "deny"` is preserved with `#![allow(unsafe_code)]` confined strictly to `src/platform/macos.rs` and `src/platform/windows/mod.rs` (and its submodules under `src/platform/windows/`), with zero `unsafe impl` blocks anywhere in `src/`. No Critical or High vulnerabilities were found. Two Medium hardening gaps (backup temp-file creation umask/PID predictability and unpinned Chocolatey installer in the Windows release workflow) and two Low defense-in-depth items were identified.

---

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium

#### 1. Encrypted backup temp file is created with default umask and predictable PID name before `chmod 0600`
1. **Threat / asset** — Encrypted `SQLCipher` backup file exported to a user-selected directory (defaulting to `dirs::download_dir()`, which is typically group/world-traversable on multi-user Unix systems unlike the `0700` app data directory) against local non-owner users.
2. **Severity** — Medium
3. **Evidence** — `src/db/mod.rs:1483-1511` and `src/app/mod.rs:476`:
```rust
// src/db/mod.rs:1483-1511
let tmp_path = parent.join(format!(".{file_name}.tmp-{}", std::process::id()));
let _ = std::fs::remove_file(&tmp_path);

let result = (|| -> Result<(), String> {
    let mut dst_conn = Connection::open(&tmp_path)
        .map_err(|e| format!("Failed to create backup file: {e}"))?;
    ...
    drop(backup);
    drop(dst_conn);

    if crate::platform::fs_security::set_restricted_permissions(&tmp_path) {
        return Err("Failed to set restrictive permissions on backup file".to_string());
    }
```
4. **Attack path or failure mode** — `Connection::open(&tmp_path)` creates the temporary backup file using the process's default umask (commonly `0644` on Unix) and leaves it readable for the entire duration of `backup.run_to_completion(...)` until `set_restricted_permissions(&tmp_path)` runs after `drop(dst_conn)`. Additionally, deleting and recreating a predictable PID-suffixed path in a shared directory (e.g., `/tmp` if chosen by the user) introduces a TOCTOU window.
5. **Impact** — Confidentiality (local user can open a file descriptor to the encrypted SQLCipher database blob before permissions are restricted; mitigated by SQLCipher encryption, so plaintext is not directly exposed, but ciphertext exposure enables offline cracking if a weak/compromised key were ever involved).
6. **Recommendation / test** — Pre-create the temporary backup file with `OpenOptions::new().write(true).create_new(true).mode(0o600)` (using a random suffix from `crate::crypto::fill_random_bytes` via a helper in `src/platform/fs_security.rs`) *before* calling `Connection::open(&tmp_path)`. Add a Unix unit test verifying the backup file is created with `0o600` permissions.

#### 2. Unpinned Chocolatey package install on Windows release runner
1. **Threat / asset** — Release pipeline integrity and Windows installer supply chain (`CipherClipboard-*-windows-x64-setup.exe`) on a runner holding `contents: write`, `id-token: write`, and `attestations: write`.
2. **Severity** — Medium
3. **Evidence** — `.github/workflows/release.yml:25-28, 72-75`:
```yaml
    permissions:
      contents: write
      id-token: write
      attestations: write
...
      - name: Install Inno Setup
        run: |
          choco install innosetup -y --no-progress
          echo "C:\Program Files (x86)\Inno Setup 6" >> $env:GITHUB_PATH
```
4. **Attack path or failure mode** — `choco install innosetup` resolves the latest floating version from Chocolatey without `--version` pinning or package checksum verification. A compromised upstream package or malicious update during a tagged release runs with full runner privileges and can tamper with `target\release\CipherClipboard.exe`, `dist\`, or the resulting SLSA-attested installer.
5. **Impact** — Integrity of signed/attested Windows release artifacts.
6. **Recommendation / test** — Pin an explicit Inno Setup version (`choco install innosetup --version=<pinned> -y --no-progress`) and verify the installed `iscc.exe` SHA-256 hash (or download the official Inno Setup installer from a pinned URL and verify its SHA-256 + Authenticode signature, matching the `vc_redist.x64.exe` verification pattern in `release.yml:109-112`).

### Low

#### 3. Transient in-memory clipboard secrets are not wrapped in `Zeroizing` in three paths
1. **Threat / asset** — Plaintext clipboard secrets residing in process heap memory against memory inspection, crash dumps, or swap exposure.
2. **Severity** — Low
3. **Evidence** —
   - `src/monitor.rs:99-100, 210`:
     ```rust
     struct MonitorState {
         last_copied_text: Option<String>,
     ```
     ```rust
     state.last_copied_text = Some(text.clone());
     ```
   - `src/app/mod.rs:706-711`:
     ```rust
     if let Some(cb) = &mut self.clipboard_writer {
         if let Ok(current) = cb.get_text() {
             if current == *expected_secret {
                 let _ = cb.clear();
             }
         }
     }
     ```
   - `src/app/mod.rs:785`:
     ```rust
     if let Err(e) = cb.set_text(secret.to_string()) {
     ```
4. **Attack path or failure mode** — When a secret is copied without OS concealed markers (auto-detected by CipherClipboard), `MonitorState::last_copied_text` retains an unzeroized copy in heap memory until the next copy or monitor shutdown. When auto-clearing a secret, `cb.get_text()` allocates a plain `String` (`current`) that is dropped without zeroization. Similarly, `copy_secret_to_clipboard` allocates an unzeroized `secret.to_string()` instead of passing `secret` (contrast with `copy_generated_password` at `src/app/mod.rs:837`, which passes `secret.as_str()`).
5. **Impact** — Confidentiality (reduced in-memory secret hygiene compared to the `Zeroizing` discipline enforced elsewhere in the crate).
6. **Recommendation / test** — Change `MonitorState::last_copied_text` to `Option<zeroize::Zeroizing<String>>` (or store a hash/fingerprint for deduplication so plaintext is not retained at all), wrap `cb.get_text()` in `zeroize::Zeroizing::new(...)` inside `clear_pending_secret_from_clipboard`, and pass `secret` directly to `cb.set_text(secret)` in `copy_secret_to_clipboard`.

#### 4. Custom Rhai scripts' `applies_to(text)` receives masked secret plaintext when opening the context menu
1. **Threat / asset** — Masked `ItemKind::Secret` payloads against premature exposure to user-installed `.rhai` scripts before explicit reveal or invocation.
2. **Severity** — Low
3. **Evidence** — `src/script.rs:323-337` and `src/app/card_menu.rs:169-176`:
```rust
// src/script.rs:323-337
pub(crate) fn applies_to(&self, script: &CustomScript, item: &ClipboardItem) -> bool {
    match script.target {
        ScriptTarget::Text => {
            if item.kind == ItemKind::Image || item.content.trim().is_empty() {
                return false;
            }
            if !script.has_applies_to {
                return true;
            }
            let sample = truncate_utf8(&item.content, MAX_APPLIES_TO_INPUT_BYTES);
            let mut scope = Scope::new();
            self.engine
                .call_fn::<bool>(&mut scope, &script.ast, "applies_to", (sample.to_string(),))
                .unwrap_or(false)
        }
```
4. **Attack path or failure mode** — Opening a card's context menu on a masked secret (`ItemKind::Secret`, `!is_revealed`) evaluates `reg.applies_to(s, item)` for every custom text script, passing up to 32 KiB of unmasked secret text into `applies_to(text)`. Although `card_menu.rs:228-237` hides the hover preview while masked and Rhai is sandboxed (no FS/network/env/stdout, bounded ops/memory), `applies_to` still executes on the raw secret and reflects its boolean return value into menu visibility.
5. **Impact** — Confidentiality (minor defense-in-depth violation of the secret-masking boundary; mitigated by owner-only `transforms/` permissions and Rhai sandboxing).
6. **Recommendation / test** — Short-circuit `applies_to` (or pass `is_revealed`) so custom scripts do not evaluate `applies_to(text)` against masked `ItemKind::Secret` entries unless the user has explicitly revealed the secret (or restrict `applies_to` to non-secret items). Add a unit test in `src/script.rs` asserting masked secrets are not passed to `applies_to`.

---

## Quick Wins
1. **Pre-create `export_backup` temp files with `0o600` + random suffix** (`src/db/mod.rs:1483-1511`) — ~30 min, closes the multi-user Unix permission TOCTOU window.
2. **Pin `innosetup` version + hash in `.github/workflows/release.yml:74`** — ~20 min, eliminates floating third-party binary trust on the Windows release runner.
3. **Pass `secret` directly to `cb.set_text(secret)` and wrap `cb.get_text()` / `last_copied_text` in `Zeroizing`** (`src/app/mod.rs:707, 785`, `src/monitor.rs:100`) — ~20 min, completes in-memory secret zeroization coverage.
4. **Skip `applies_to(text)` for masked secrets** (`src/script.rs:326`) — ~15 min, aligns custom script evaluation with the secret-masking boundary.

## Recommended Actions
1. **Before next release (Medium):**
   - Harden `Database::export_backup` temp-file creation in `src/db/mod.rs` using `create_new(true)` + `0o600` at creation time and a random suffix.
   - Pin `innosetup` version and verify its hash in `.github/workflows/release.yml`.
2. **Next hardening pass (Low):**
   - Zeroize `MonitorState::last_copied_text` (or replace with a hash), `clear_pending_secret_from_clipboard`'s `current` buffer, and remove the redundant `secret.to_string()` allocation in `copy_secret_to_clipboard`.
   - Gate `ScriptRegistry::applies_to` so masked secrets are not evaluated by custom Rhai scripts until revealed.
   - *(Optional consistency note)* Explicitly set `PRAGMA cipher_memory_security = ON;` in `Database::open` (`src/db/mod.rs:341-345`) to match `Database::export_backup` (`src/db/mod.rs:1493`).

---

## Coverage

| Checklist Category | Status / Findings |
|---|---|
| 1. Key Management and Secret Lifetime | Reviewed (`src/crypto.rs`, `src/platform/fs_security.rs`, `src/platform/windows/dpapi.rs`, `src/main.rs`, `src/app/mod.rs`, `src/monitor.rs`). Core invariants pass (OS keyring preferred, fail-closed on existing DB, visible `LocalFileFallback`/`Degraded`, Unix `0700`/`0600`, Windows DPAPI + `icacls`, DB key dropped before GUI loop). **1 Low finding (#3).** |
| 2. Database and Deletion Hygiene | Reviewed (`src/db/mod.rs`). Parameterized SQL, `PRAGMA secure_delete = ON`, `VACUUM` + `wal_checkpoint(TRUNCATE)` in `clear()`, `LIKE` `ESCAPE '\'`, secret content excluded from search, transactional writes all verified. **1 Medium finding (#1).** |
| 3. Clipboard Privacy Boundaries | Reviewed (`src/platform/{macos,linux}.rs`, `src/platform/windows/{mod,clipboard}.rs`, `src/app/{mod,card_menu}.rs`, `src/script.rs`). Incoming/outgoing concealed markers, auto-clear + `Drop` cleanup, foreground check before synthetic paste, Windows UIPI aligned buffer + fail-closed, macOS accessibility deep link all verified. **1 Low finding (#4).** |
| 4. Unsafe and FFI Safety | Reviewed (`Cargo.toml`, `src/platform/macos.rs`, `src/platform/windows/*`). `unsafe_code = "deny"` crate-wide; `#![allow(unsafe_code)]` strictly confined to `src/platform/macos.rs` and `src/platform/windows/mod.rs`; zero `unsafe impl`; `// SAFETY:` comments, `MainThreadMarker`, `autoreleasepool`, `canBecomeMainWindow`, deferred `NSNotificationCenter`, and macOS `shutdown_and_exit` → `process::exit(0)` all verified. **No findings in this category.** |
| 5. Input Validation and Resource Exhaustion | Reviewed (`src/app/history_view.rs`, `src/media.rs`, `src/monitor.rs`, `src/files.rs`, `src/script.rs`). `sanitize_browser_url` (`http`/`https` + host), PNG header bounds + `image::Limits::max_alloc`, `MAX_TEXT_LENGTH` (500 KB), file-list count/byte/NUL caps, and Rhai execution/memory/image-dimension caps all verified. **No findings in this category.** |
| 6. Logging, Telemetry, and Observability | Reviewed (`src/logging.rs`, `src/monitor.rs`, `src/crypto.rs`, `src/main.rs`). No clipboard payloads or secrets logged in release builds; debug previews withheld; `app.log` created `0600` in `0700` dir and rotated at 1 MiB. **No findings in this category.** |
| 7. Cryptographic Choices | Reviewed (`src/crypto.rs`, `src/password.rs`, `src/db/mod.rs`). OS CSPRNG via `getrandom::fill` with rejection sampling (no modulo bias), bundled SQLCipher. **No findings in this category.** |
| 8. CI/CD and Release Trust | Reviewed (`.github/workflows/{ci,release,sonarcloud}.yml`, `deny.toml`). Full SHA pinning, least-privilege permissions, cross-platform `clippy -D warnings`, loud Sonar failure on `push`, `vc_redist.x64.exe` Authenticode check, static vendored OpenSSL verification, SHA-256 + SLSA attestations, `deny.toml` bans/sources all verified. Local `cargo-deny`/`cargo-audit` were **unavailable/skipped** in this VM. **1 Medium finding (#2).** |
