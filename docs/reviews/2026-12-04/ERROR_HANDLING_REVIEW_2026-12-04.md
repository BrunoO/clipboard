# Error Handling Review - 2026-12-04

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 3 (0 Critical, 0 High, 0 Medium, 3 Low)
- **Estimated Remediation Effort**: 1–2 hours
- **Evidence Commands Run**: `rg -n 'let _ =|unwrap\(|expect\(|panic!|map_err|with_context|\.context\(' src`; `rg -n 'transaction\(|wal_checkpoint|secure_delete|VACUUM' src`; `cargo test --all-targets --locked`.

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium
No findings in this category.

### Low

#### L1. A schema migration ignores errors beyond the expected missing-column case
- **Evidence** — `src/db/mod.rs:367-374`:
  ```rust
  // Any unexpected migration failure immediately aborts `Database::open`.
  let _ = conn.execute(
      "ALTER TABLE clipboard_history RENAME COLUMN in_vault TO is_pinned",
      [],
  );
  ```
  The next migration loop at `src/db/mod.rs:386-389` propagates errors other than duplicate-column errors.
- **Problem** — the comment promises propagation, but the rename discards every SQLite error. A non-compatibility failure can leave legacy pin data unmigrated without reporting the rename failure.
- **Recommendation** — distinguish “old column absent” from other errors (for example by inspecting `PRAGMA table_info`) and propagate unexpected failures as `DbOpenError::Migration`.

#### L2. Clearing saved shortcuts silently ignores persistence failures
- **Evidence** — `src/app/settings_view.rs:1040-1045`:
  ```rust
  pub(super) fn clear_toggle_hotkey(&mut self) {
      self.settings.toggle_hotkey.clear();
      self.dialogs.hotkey_conflict_error = None;
      let _ = self.persist_settings();
  ```
  The same pattern occurs in `clear_paste_next_hotkey` at `src/app/settings_view.rs:1111-1116`.
- **Problem** — a user-requested change can appear to succeed in the current session but not survive restart.
- **Recommendation** — report persistence failure through the existing toast/logging path and avoid implying the setting was saved.

#### L3. Storage-limit reduction reports pruning success even if compaction fails
- **Evidence** — `src/app/settings_view.rs:1313-1320`:
  ```rust
  Ok(deleted) if deleted > 0 => {
      let _ = self.db.vacuum();
      self.show_toast(&format!(
          "{} Pruned {deleted} older item(s) to fit {}",
  ```
- **Problem** — `Database::vacuum()` returns `Result<(), rusqlite::Error>` (`src/db/mod.rs:524-527`); its failure is discarded while the success toast is shown.
- **Recommendation** — log the error and make the toast distinguish row pruning from disk compaction.

## Quick Wins
1. Handle/log the `VACUUM` result and make the toast accurate.
2. Surface failures from both shortcut-clear persistence paths.
3. Propagate unexpected schema-rename errors.

## Recommended Actions
1. Fix L2 and L3 as localized UI-boundary changes.
2. Add a migration test covering both an absent legacy column and an unexpected rename failure.

## Coverage
- Error type design and propagation: inspected; L1 is the concrete migration gap.
- Panic/abort discipline: `fill_random_bytes` documents its `# Panics` behavior (`src/crypto.rs:365-370`); no additional finding.
- OS/FFI boundaries: no additional error-handling finding identified.
- SQLite transaction/clear hygiene: `secure_delete`, parameterized queries, and clear compaction paths were inspected; L3 is specific to size-limit compaction.
- Synchronization and poisoning: no additional finding identified.
- User-facing errors: L2 and L3.

## Summary of Reports
See the [Comprehensive Review Summary](./COMPREHENSIVE_REVIEW_SUMMARY_2026-12-04.md) for links to all generated reports.
