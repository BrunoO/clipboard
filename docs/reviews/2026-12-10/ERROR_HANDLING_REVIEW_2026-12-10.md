# Error Handling Review - 2026-12-10

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 2
- **Estimated Remediation Effort**: 1.5 hours
- **Evidence Commands Run**: `grep -RInE 'unwrap\(|expect\(|panic!|unreachable!|let _ =|map_err|with_context|\.context\(' src`; `cargo test --all-targets --locked`; `cargo clippy --all-targets --all-features --locked -- -D warnings`

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium
1. **Title** — Settings "Open GitHub" action ignores browser-launch errors
   - **Severity**: Medium
   - **Evidence**: `src/app/settings_view.rs:2613-2621`
     ```rust
                 |ui| {
                     if ui
                         .button(format!("{} GitHub", icons::ARROW_SQUARE_OUT))
                         .clicked()
                     {
                         let _ = webbrowser::open("https://github.com/BrunoO/clipboard");
                     }
                 },
     ```
     Compare with handled path: `src/app/history_view.rs:700-717`
     ```rust
     fn open_url_in_browser(&mut self, raw_url: &str) {
         let Some(safe_url) = sanitize_browser_url(raw_url) else {
             self.show_warning_toast(&format!(
                 "{} Blocked invalid or unsupported URL scheme.",
                 icons::WARNING
             ));
             return;
         };
         if let Err(e) = webbrowser::open(&safe_url) {
             eprintln!("Failed to open link in browser: {e}");
             self.show_warning_toast(&format!("{} Failed to open browser.", icons::WARNING));
         } else {
             self.show_toast(&format!(
                 "{} Opened in default browser!",
                 icons::ARROW_SQUARE_OUT
             ));
         }
     }
     ```
   - **Problem**: Failure to open the browser is silently dropped in Settings, so the user gets no feedback on a broken desktop handler/environment.
   - **Expected behavior**: Show the same warning/toast pattern used elsewhere (or at least log and surface a non-sensitive error).
   - **Recommendation**: Handle the `Err` from `webbrowser::open` and show a warning toast; keep the hardcoded HTTPS URL.

### Low
1. **Title** — Poison recovery logs bypass structured logger
   - **Severity**: Low
   - **Evidence**: `src/db/mod.rs:520-535`
     ```rust
     /// Acquires the database mutex, recovering from poison if a previous thread panicked.
     fn lock_conn(&self) -> std::sync::MutexGuard<'_, Connection> {
         self.0.conn.lock().unwrap_or_else(|poisoned| {
             eprintln!("⚠️ Database mutex recovered from poison");
             poisoned.into_inner()
         })
     }
     ```
   - **Problem**: Recovery is correct, but diagnostics go to stderr instead of `app.log` via `crate::logging::log_message`.
   - **Expected behavior**: Consistent, redacted, permission-controlled logging.
   - **Recommendation**: Use `log_message("WARN", ...)` before returning `poisoned.into_inner()`.

## Quick Wins
- Handle the ignored `webbrowser::open` result in Settings.
- Route DB poison-recovery messages through `crate::logging::log_message`.

## Recommended Actions
1. Fix the Settings browser-open error path (user-visible feedback).
2. Standardize poison-recovery logging.

## Coverage
- Error type design: sampled; DB open/clear use typed errors (`DbOpenError`, `ClearError` in `src/db/mod.rs:148-210`).
- Propagation/context: sampled. No finding.
- Panic/abort discipline: sampled; production `unwrap/expect` hits in grep were mostly in tests (`#[test]` modules) rather than production paths.
- OS/FFI boundaries: sampled; Windows clipboard open retries and returns `Result` (`src/platform/windows/clipboard.rs:95-117` evidence from file).
- SQLite/transaction errors: reviewed for clear path; `VACUUM`/WAL checkpoint failures surfaced as `ClearError::Compaction` (`src/db/mod.rs:2173-2210`).
- Synchronization/poisoning: explicit recovery in DB mutexes (`src/db/mod.rs:520-535`).
- User-facing errors: mostly good; Settings GitHub link is the exception noted above.
