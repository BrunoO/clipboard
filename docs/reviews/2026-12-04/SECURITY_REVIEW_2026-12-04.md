# Security Review - 2026-12-04

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 2 (0 Critical, 0 High, 0 Medium, 2 Low)
- **Estimated Remediation Effort**: 1–2 hours
- **Evidence Commands Run**: `rg -n 'Zeroizing|secure_delete|wal_checkpoint|ESCAPE|kind = .secret.|webbrowser::open|Url::parse|image::Limits|decode\(|unsafe|allow\(unsafe_code\)' src`; `cargo test --all-targets --locked`; Sonar token check and `./scripts/fetch_sonar_results.sh --format json --open-only`.

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium
No findings in this category.

### Low

#### L1. Custom script applicability can inspect a masked secret
- **Threat / asset** — plaintext of a masked secret in the history card.
- **Evidence** — `src/script.rs:323-336`:
  ```rust
  if item.kind == ItemKind::Image || item.content.trim().is_empty() {
      return false;
  }
  ...
  let sample = truncate_utf8(&item.content, MAX_APPLIES_TO_INPUT_BYTES);
  self.engine
      .call_fn::<bool>(&mut scope, &script.ast, "applies_to", (sample.to_string(),))
  ```
  `src/app/card_menu.rs:185-192` calls `reg.applies_to(s, item)` while collecting scripts; that call is not gated by `is_revealed`.
- **Attack/failure path** — opening a secret’s transform menu evaluates an installed `applies_to(text)` script against the secret content and uses the returned boolean to decide menu visibility. The sandbox limits capabilities, but the masked-state boundary is still crossed.
- **Recommendation / test** — skip text applicability evaluation for masked `ItemKind::Secret` entries; add a regression test that confirms no script receives the value before reveal.

#### L2. Monitor retains a plaintext copy of every last clipboard text
- **Threat / asset** — secret text temporarily held in process memory after clipboard capture.
- **Evidence** — `src/monitor.rs:134-139` and `:299-304`:
  ```rust
  struct MonitorState {
      last_copied_text: Option<String>,
  }
  ```
  ```rust
  state.last_copied_text = Some(text.clone());
  ```
- **Attack/failure path** — captured text, including content later classified as secret, remains in this deduplication field until replacement or monitor shutdown without zeroization.
- **Recommendation / test** — prefer a keyed/fixed-size fingerprint for deduplication, or wrap the retained buffer in `Zeroizing<String>` and cover replacement/shutdown.

## Quick Wins
1. Prevent `applies_to(text)` from evaluating masked secrets.
2. Replace or zeroize `MonitorState::last_copied_text`.

## Recommended Actions
1. Fix L1 first because it directly crosses the masked-secret boundary.
2. Reduce plaintext retention in the monitor and test the zeroization/fingerprint lifecycle.

## Coverage
- Key management: `get_or_create_encryption_key_with_mode` returns `ExistingDatabaseMissingKey` when the database exists without a recoverable key (`src/crypto.rs:170-175`); no finding identified.
- Database deletion/search: `secure_delete` is enabled (`src/db/mod.rs:339-346`); secret searches match labels/notes rather than secret content (`src/db/mod.rs:1154-1167`); no finding identified.
- Clipboard privacy: L1 and L2.
- Unsafe/FFI: dedicated coverage in [Unsafe & FFI](./UNSAFE_FFI_REVIEW_2026-12-04.md).
- Input validation: browser URLs are restricted to `http`/`https` with a host (`src/app/history_view.rs:647-655`); PNG dimensions and allocation limits are checked before decode (`src/media.rs:117-145`); no finding identified.
- Logging/release trust: no clipboard contents are quoted in this report; no Critical/High finding identified.
- Supply-chain gates: see [Cargo Supply Chain](./CARGO_SUPPLY_CHAIN_REVIEW_2026-12-04.md).

## Summary of Reports
See the [Comprehensive Review Summary](./COMPREHENSIVE_REVIEW_SUMMARY_2026-12-04.md) for links to all generated reports.
