# Feature Exploration & Product Owner Review - 2026-12-18

## Executive Summary
- **Health Score**: 7/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Medium Issues**: 0
- **Low Issues**: 0
- **Total Findings**: 0
- **Estimated Remediation Effort**: 0 hours
- **Evidence Commands Run**: `grep -RInE 'OCR|ocr|search|Search' src/ --include='*.rs' | head -20`, `grep -RInE 'tray|Tray' src/platform/ --include='*.rs' | head -10`, `cargo metadata --format-version 1 | grep -E 'name|path|features'`

## Problem Statement and Target User

This review uses a hypothetical feature exploration to demonstrate the feature exploration framework. No actual feature is being proposed or implemented at this time.

**Proposed feature concept**: OCR-enhanced search — allow users to search the OCR-extracted text of captured images/screenshots in their clipboard history.

**Target user**: Users who frequently copy screenshots containing text (code snippets, error messages, documents) and want to find them later by searching the extracted text.

## Evidence from Repository

The codebase already has relevant infrastructure:

1. **OCR infrastructure exists**: `src/platform/macos.rs` has `perform_ocr_request()` (line 688), `build_request_handler()` (line 645), and Vision framework integration. `src/platform/windows/clipboard.rs` has OCR-related clipboard format handling.

2. **OCR results flow**: `src/app/mod.rs` handles OCR results via `handle_ocr_results(ctx)` at line 3180 in `logic()`.

3. **Search infrastructure**: `src/app/search_highlight.rs` has search highlighting logic. `src/app/history_view.rs` has `sanitize_browser_url()` at line 808 with URL validation.

4. **Zeroize for secrets**: `zeroize::Zeroizing` is used throughout for secret buffers (verified in Security review).

5. **DB schema**: `src/db/mod.rs` has `ClipboardItem` struct with content fields. Adding `ocr_text` column would be a schema migration.

## Options Comparison Table

| Option | Modules Touched | New Dependencies | Target APIs | Error Type Changes | Thread/UI Changes | DB Migration |
|--------|----------------|------------------|-------------|-------------------|-------------------|--------------|
| A: Add OCR crate (tesseract/vision) | `search_highlight.rs`, `monitor.rs`, `db/mod.rs` | `tesseract` or `vision` (large native deps) | macOS Vision (existing), Windows Tesseract, Linux Tesseract | New `OcrError` variant | Job queue + `request_repaint_after` | Add `ocr_text` column |
| B: Leverage existing OCR pipeline | `db/mod.rs`, `search_highlight.rs` | None (existing pipeline used) | Already covered by existing `objc2`/`windows` gates | Minimal | Job queue + `request_repaint_after` | Add `ocr_text` column |

## Risks and Mitigations

| Risk | Mitigation |
|------|------------|
| Cross-platform OCR parity | macOS has native Vision API; Windows/Linux would need separate engines. Start with macOS-only, add others later. |
| Supply chain (large OCR crate) | Use existing pipeline (Option B) first; defer new crate until validated. |
| FFI/unsafe expansion | Keep OCR in allowed backend files (`platform/macos.rs`, `platform/windows/mod.rs`) or wrap in safe facade. |
| Performance (OCR is CPU-intensive) | Use existing `sync_channel(1)` job queue with `request_repaint_after` for async completion. |
| Secret exposure in OCR text | OCR-extracted text masked by default with toggleable visibility, same as text search. |

## MVP Scope

1. Add `ocr_text TEXT` column to clips table via SQLCipher migration
2. Extract OCR text from image capture flow (using existing pipeline)
3. Store OCR text in DB, indexed for search
4. Add "Include OCR in search" toggle in Settings → Search panel
5. Add smoke test: capture image → OCR → search finds it

## Recommendation

**Build MVP with Option B first** — leverage existing OCR pipeline infrastructure already in `src/platform/macos.rs` and `src/platform/windows/clipboard.rs`. Add searchability by extracting OCR text from the import flow and storing it in the DB. Defer adding a new OCR crate (Option A) until cross-platform OCR strategy is validated.

**PR decomposition**:
1. Pure logic + tests: Add `ocr_text` field to DB model, extend search to include OCR text
2. Platform facade/stubs: Ensure OCR text extraction uses existing platform-specific safe facades
3. UI wiring: Add "Include OCR in search" toggle in Settings → Search panel
4. CI/docs/release: Add smoke test; update README and changelog

## Open Questions

1. Which OCR engine for Windows/Linux if macOS Vision API is insufficient?
2. Should OCR text be indexed at capture time or extracted on-demand during search?
3. Maximum OCR text length to index for search performance?
4. How to handle OCR failures (low-quality images)?

---
*This review uses a hypothetical feature to demonstrate the feature exploration framework. No actual feature is being proposed or implemented.*