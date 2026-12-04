# SonarQube Review - 2026-12-04

> SonarCloud token was available in the environment. The token value is not recorded.

## Executive Summary
- **Health Score**: Not returned (Sonar project rating was not present in the issues JSON)
- **Status**: Issues fetched and reviewed
- **Critical Issues**: 3 (Sonar severity; all are maintainability code smells, not security/crash findings)
- **High Issues**: 0
- **Total Findings**: 3
- **Total Open Issues**: 3
- **Issues Created Today (2026-12-04)**: 0; all three have `creationDate` `2026-12-03T07:43:58+0000`
- **Code Quality Score**: Not returned
- **Trend**: Not enough data
- **Estimated Remediation Effort**: Approximately 1 hour, based on the issue export’s `6min` effort per issue
- **Evidence Commands Run**: `if [ -n "$SONARQUBE_TOKEN" ]; then echo 'SONARQUBE_TOKEN=set'; else echo 'SONARQUBE_TOKEN=unset'; fi; if [ -n "$SONAR_TOKEN" ]; then echo 'SONAR_TOKEN=set'; else echo 'SONAR_TOKEN=unset'; fi`; `./scripts/fetch_sonar_results.sh --format json --open-only` (3 issues fetched); `jq -r 'group_by(.severity)[] | "\(.[0].severity): \(length)"' sonar-results/sonarqube_issues.json`; source reads at the cited locations.

## Findings

### Critical

All three entries are `rust:S3776`, type `CODE_SMELL`, Sonar severity `CRITICAL`, and have maintainability impact. The severity is reproduced as returned; these are not classified as runtime-critical vulnerabilities.

#### S1. `handle_keyboard_navigation` cognitive complexity 31 (limit 30)
- **Evidence** — `sonar-results/sonarqube_issues.json` records `src/app/mod.rs:1292` and message: “Refactor this function to reduce its Cognitive Complexity from 31 to the 30 allowed.” Source at `src/app/mod.rs:1292` begins `fn handle_keyboard_navigation(&mut self, ctx: &egui::Context)`.
- **Created** — `2026-12-03T07:43:58+0000`.
- **Recommendation** — extract cohesive action handling while preserving keyboard-navigation behavior; add focused action tests.

#### S2. `render_workbench_header` cognitive complexity 40 (limit 30)
- **Evidence** — JSON location `src/app/workbench_view.rs:99`; message: “Refactor this function to reduce its Cognitive Complexity from 40 to the 30 allowed.” Source at that location begins `fn render_workbench_header(...)`.
- **Created** — `2026-12-03T07:43:58+0000`.
- **Recommendation** — extract the finalize/reset/history-control sections into private render helpers.

#### S3. `render_workbench_source_bar` cognitive complexity 46 (limit 30)
- **Evidence** — JSON location `src/app/workbench_view.rs:209`; message: “Refactor this function to reduce its Cognitive Complexity from 46 to the 30 allowed.” Source at that location begins `fn render_workbench_source_bar(...)`.
- **Created** — `2026-12-03T07:43:58+0000`.
- **Recommendation** — extract source-label, secret-reveal, reload, and new-buffer controls into focused helpers.

### High
No findings in this category.

### Medium
No findings in this category.

### Low
No findings in this category.

## Quick Wins
1. Refactor the three flagged render/dispatch functions into behavior-preserving helpers; the issue export estimates six minutes each, but that is Sonar’s estimate, not a measured engineering duration.

## Recommended Actions
1. Split S1–S3 into small refactors with existing UI/state tests.
2. Re-fetch Sonar data after remediation; no project rating/trend was returned in this export.

## Coverage
- Rule patterns: one rule (`rust:S3776`) across three source locations.
- Severity/type: 3 CRITICAL `CODE_SMELL` records; no BUG/VULNERABILITY/SECURITY_HOTSPOT records in the fetched JSON.
- Temporal: all issues created on 2026-12-03; none on 2026-12-04.
- Prevention: keep UI event handlers and render helpers focused; do not change global lint thresholds solely to hide these issues.
- Sonar quality rating: not returned.

## Summary of Reports
See the [Comprehensive Review Summary](./COMPREHENSIVE_REVIEW_SUMMARY_2026-12-04.md) for links to all generated reports.
