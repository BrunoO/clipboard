# Security Review - 2026-12-10

## Executive Summary
- **Health Score**: 9/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 1
- **Estimated Remediation Effort**: 1 hour
- **Evidence Commands Run**: `grep -RInE 'webbrowser::open|Url::parse|image::open|decode\(|Limits' src`; `grep -RInE 'secure_delete|wal_checkpoint|VACUUM|ESCAPE|kind != .secret.|parameter|format!\(' src`; `grep -RInE 'println!|dbg!|info!|warn!|error!|debug!|trace!' src` (not fully shown); `cargo clippy --all-targets --all-features --locked -- -D warnings`

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium
No findings in this category.

### Low
1. **Title** — Unhandled browser-open error in Settings may hide a failed external action
   - **Severity**: Low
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
     Safer handled pattern exists: `src/app/history_view.rs:700-717` validates URL and reports failure.
   - **Threat / asset**: User trust / safe external navigation feedback (not secret exposure).
   - **Attack path or failure mode**: No exploit; on systems with broken browser handlers the click silently does nothing.
   - **Impact**: Minor UX/security-communication gap (user may assume action succeeded).
   - **Recommendation / test**: Handle the error and show a warning toast. Manual test: set invalid default browser handler and click GitHub link.

## Quick Wins
- Handle the ignored GitHub-link `webbrowser::open` error.

## Recommended Actions
1. Keep URL validation centralized for user-supplied links (already present in `sanitize_browser_url`).
2. Handle hardcoded-link open failures with non-sensitive UI feedback.

## Coverage
- Key management/secret lifetime: sampled. Key storage modes/fallback exist (`src/crypto.rs:20-45`, `425-435`); no secret values quoted.
- Database/deletion hygiene: reviewed. `PRAGMA secure_delete = ON` and WAL enabled (`src/db/mod.rs:423-431`); clear uses `VACUUM` + `PRAGMA wal_checkpoint(TRUNCATE)` and surfaces compaction errors (`src/db/mod.rs:2173-2210`).
- Clipboard privacy boundaries: sampled; concealed-marker detection paths exist in platform code (`src/platform/windows/clipboard.rs:666-739`).
- Unsafe/FFI safety: sampled; unsafe confined to platform backends and SAFETY comments present (see Unsafe & FFI report).
- Input validation/resource exhaustion: confirmed URL parse/allow-list for browser-open path (`src/app/history_view.rs:721-731`) and PNG decode limits (`src/media.rs:236-257`).
- Logging/telemetry: sampled. Test logging is suppressed (`src/logging.rs:37-45`); log path permissions set via crypto/fs helpers (`src/logging.rs:13-28`). No secret logging finding.
- Cryptographic choices: not deeply audited; no confirmed weakness. `[Inferred]` OS RNG/keyring/SQLCipher choices are consistent with project docs.
- CI/CD and release trust: sampled. Actions pinned by SHA (`.github/workflows/ci.yml:38,46,65,90,138,141`; `release.yml`/`sonarcloud.yml` also use SHAs). `permissions: contents: read` in CI (`.github/workflows/ci.yml:24-26`). No `continue-on-error` found.
