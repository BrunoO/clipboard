# Technical Debt Review - 2026-12-10

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 4
- **Estimated Remediation Effort**: 3 hours
- **Evidence Commands Run**: `cargo metadata --no-deps --format-version 1`; `cargo tree --locked -d`; `grep -RInE 'TODO|FIXME|HACK|XXX|#\[allow|#!\[allow' src Cargo.toml .github`; `wc -l ...`; `cargo fmt -- --check`; `cargo clippy --all-targets --all-features --locked -- -D warnings`

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium
1. **Title** — Broad `#![allow(unsafe_code)]` at Windows platform module root
   - **Severity**: Medium
   - **Evidence**: `src/platform/windows/mod.rs:1`
     ```rust
     #![allow(unsafe_code)]
     ```
     The Windows platform is split into submodules (`mod autostart; mod clipboard; mod dpapi; mod drag; mod ocr; mod tray;` at `src/platform/windows/mod.rs:3-8`) and the inner allow on the module root is inherited by those descendants. This is the mechanism that keeps the crate-level deny satisfied while permitting unsafe in the Windows backend, but it is broader than a per-file/per-block allowance and makes it easy for new unsafe code to land in any Windows submodule without a local decision point.
   - **Why it is debt**: The project invariant (AGENTS.md / SECURITY_LESSONS.md) allows unsafe only in `src/platform/macos.rs` and `src/platform/windows/mod.rs`. Descendant Windows submodules (`clipboard.rs`, `dpapi.rs`, `drag.rs`, `tray.rs`, `autostart.rs`) currently contain unsafe and compile because the allow is inherited; the scope is wider than the named files and the rationale is implicit.
   - **Recommendation**: Keep the allow, but document the invariant in a short comment at `mod.rs:1` (e.g. “inherited by Windows backend submodules; no unsafe outside src/platform/windows/*”) or move allows to the specific submodule roots that need it. Smallest safe change is a clarifying comment.
   - **Effort**: S (comment/structure clarification, no behavior change).

2. **Title** — Error-path logging uses `eprintln!` instead of project logger in DB mutex poison recovery
   - **Severity**: Medium
   - **Evidence**: `src/db/mod.rs:520-535`
     ```rust
     /// Acquires the database mutex, recovering from poison if a previous thread panicked.
     fn lock_conn(&self) -> std::sync::MutexGuard<'_, Connection> {
         self.0.conn.lock().unwrap_or_else(|poisoned| {
             eprintln!("⚠️ Database mutex recovered from poison");
             poisoned.into_inner()
         })
     }

     /// Acquires the skip-capture mutex, recovering from poison if a previous thread panicked.
     fn lock_skip_capture(&self) -> std::sync::MutexGuard<'_, Option<SkipCaptureTarget>> {
         self.0.skip_capture.lock().unwrap_or_else(|poisoned| {
             eprintln!("⚠️ Skip-capture mutex recovered from poison");
             poisoned.into_inner()
         })
     }
     ```
   - **Why it is debt**: The rest of the codebase routes diagnostics through `crate::logging::log_message` (e.g. `src/db/mod.rs:2187-2199` logs VACUUM/WAL failures). Direct `eprintln!` bypasses log rotation/permissions and is inconsistent with the logging invariant.
   - **Recommendation**: Replace with `crate::logging::log_message("WARN", "Database mutex recovered from poison")` / equivalent, keeping the same recovery behavior.
   - **Effort**: S.

### Low
1. **Title** — Shell-language detection misses env-prefixed operator pipelines/chains
   - **Severity**: Low
   - **Evidence**: `src/code.rs:417-429`
     ```rust
     fn is_plausible_shell_command_token(word: &str) -> bool {
         let Some(first) = word.bytes().next() else {
             return false;
         };
         // Shell commands/paths start with lowercase ASCII or path/var sigils (not capitalized prose or dates like "07/09").
         let starts_ok = first.is_ascii_lowercase() || matches!(first, b'.' | b'/' | b'~' | b'$');
         starts_ok
             && word.bytes().all(|b| {
                 b.is_ascii_lowercase()
                     || b.is_ascii_digit()
                     || matches!(b, b'_' | b'-' | b'.' | b'/' | b'~' | b'$' | b'=')
             })
     }
     ```
     `src/code.rs:462-493`
     ```rust
     for line in s.lines() {
         let trimmed = line.trim();
         if trimmed.is_empty() || trimmed.starts_with('#') {
             continue;
         }
         let first_word = trimmed
             .strip_prefix("sudo ")
             .unwrap_or(trimmed)
             .split_whitespace()
             .next()
             .unwrap_or("");
         if !is_plausible_shell_command_token(first_word) {
             continue;
         }
         if trimmed.contains(" | ")
             || trimmed.contains(" && ")
             || trimmed.contains(" || ")
             || trimmed.contains(" 2>&1 ")
             || has_valid_shell_redirect(trimmed)
         {
             return true;
         }
     }
     ```
   - **Why it is debt**: The operator fallback now skips lines whose first token is an env assignment (e.g. `RUST_LOG=debug ...`) because the token starts with uppercase and is rejected. `is_explicit_shell_command` also does not match unknown-command env-prefixed forms.
   - **Recommendation**: Before token validation, skip leading `NAME=value` assignment tokens (or accept an uppercase env-assignment token shape) so the actual command token is evaluated.
   - **Effort**: S.

2. **Title** — `let _ = ...` used for intentionally ignored results (needs no behavior change, but reason is implicit in some places)
   - **Severity**: Low
   - **Evidence**: `src/monitor.rs:270-272`
     ```rust
                             last_seq = seq;
                             let _ = notify_tx.try_send(());
                         }
     ```
     `src/hotkey.rs:178-181`
     ```rust
                             if id == hotkey_id {
                                 log_hotkey_match("main", hotkey_label.as_deref(), code, id);
                                 let _ = hotkey_tx.try_send(());
                             }
     ```
   - **Why it is debt**: Coalesced wakeup channels intentionally drop sends when full/disconnected in shutdown paths; this matches the concurrency lesson, but the intent is not stated locally. Other places (e.g. `src/app/image_index.rs:126`, `164`, `167`) show the same pattern.
   - **Recommendation**: [Inferred] Add a brief comment on representative coalesced `try_send`/shutdown `join` sites (e.g. “coalesced wakeup; full/disconnected means a repaint/shutdown is already pending”).
   - **Effort**: S.

## Quick Wins
- Replace the two `eprintln!` poison-recovery logs in `src/db/mod.rs` with `crate::logging::log_message`.
- Add a one-line rationale comment above `#![allow(unsafe_code)]` in `src/platform/windows/mod.rs`.
- Add a short comment on representative coalesced `try_send` wakeups.

## Recommended Actions
1. Normalize poison-recovery logging to the project logger (small, no behavior change).
2. Document the inherited Windows unsafe allow scope.
3. Leave intentional `let _ = try_send/join` patterns as-is but annotate representative ones during future edits.

## Coverage
- Debt markers/suppressions: reviewed (`TODO/FIXME/HACK/XXX/allow` grep run). No TODO/FIXME/HACK/XXX findings in `src/`.
- Module/ownership cohesion: reviewed (module map from `src/` tree; no cyclic-import evidence found).
- API/type debt: sampled; no confirmed finding.
- Error/panic debt: sampled (see findings). No `unwrap/expect/panic` outside tests reported as debt beyond test fixtures.
- Cargo/feature debt: reviewed (`Cargo.toml`, `cargo tree -d` run). Duplicates are known/recorded in `deny.toml`.
- Platform/testing debt: reviewed; CI covers all three OSes.
- Documentation debt: covered in Documentation Review.
