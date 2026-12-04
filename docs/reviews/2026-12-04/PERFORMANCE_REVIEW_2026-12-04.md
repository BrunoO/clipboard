# Performance Review - 2026-12-04

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 1 (0 Critical, 0 High, 1 Medium, 0 Low)
- **Estimated Remediation Effort**: 1–2 hours
- **Evidence Commands Run**: `cargo build --release --locked --timings`; `cargo build --all-targets --all-features --locked --timings`; `rg -n 'clone\(\)|format_json|code_language\(\)|request_repaint|transaction\(' src`.

## Measurement Summary

No runtime performance measurements are available. The two build commands produced warm incremental builds (release: 39.24s; dev: 6.76s; one crate compiled in each run); these are build timings, not application performance measurements. `cargo clean`, benchmarks, and a runtime profile were not run to preserve the existing build cache and because no benchmark/profile was configured.

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium

#### M1. JSON code cards parse and pretty-print content before the user clicks “Prettify”
- **Hot path** — visible history-card rendering.
- **Evidence** — `src/app/card_view.rs:904-909`:
  ```rust
  if item.code_language() == Some(crate::code::CodeLanguage::Json) {
      if let Some(pretty) = crate::code::format_json(&item.content) {
          if ui
              .small_button(format!("{} Prettify", icons::BRACKETS_CURLY))
              .on_hover_text("Copy formatted JSON with indentation")
              .clicked()
  ```
  `src/db/mod.rs:75-83` shows `code_language()` runs `detect_code_language(&self.content)`. The current card path also has a `CodeCardMeta` cache (`src/app/card_view.rs:48-56`), but this extra-button path does not use it.
- **Observed/expected cost** — `[Inferred]` for each rendered JSON code card on each repaint, language detection and `format_json` run even when the button is not clicked; `format_json` parses and pretty-serializes the value.
- **Impact** — avoidable main-thread parsing/allocation when browsing JSON history; no jank or timing measurement is claimed.
- **Recommendation** — reuse cached language metadata, render the action based on the cached language, and call `format_json` only inside the clicked branch. Verify by profiling a representative history.

### Low
No findings in this category.

## Quick Wins
1. Move JSON formatting behind the clicked action and reuse `CodeCardMeta`.

## Recommended Actions
1. Implement M1 with a regression test for button/action behavior.
2. Measure release UI frames before/after; do not infer a quantitative improvement from this static review.

## Coverage
- Measurement baseline: build timings only; no runtime baseline.
- Clipboard/image path: dimension and allocation guards were inspected; no finding.
- Database/keyring: no measured hot-path defect identified.
- Concurrency/wakeups: the OCR worker is bounded and joined (`src/app/mod.rs:295-335`); no finding.
- UI frame work: M1.
- Allocation/cloning: M1; no performance claim without measurement.
- Release profile: no runtime profile conclusion from build timings.

## Summary of Reports
See the [Comprehensive Review Summary](./COMPREHENSIVE_REVIEW_SUMMARY_2026-12-04.md) for links to all generated reports.
