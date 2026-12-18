# Feature Exploration & Product Owner Review - 2026-12-18

## Executive Summary
- **Health Score**: 7/10
- **Critical Issues**: 0
- **High Issues**: 1
- **Medium Issues**: 3
- **Total Findings**: 6
- **Estimated Remediation Effort**: 5 hours
- **Evidence Commands Run**: `grep -RInE 'OCR\|ocr\|search\|Search' src/ --include='*.rs' | head -20`, `grep -RInE 'tray\|Tray' src/platform/ --include='*.rs' | head -10`, `cargo metadata --format-version 1 | grep -E 'name|path|features'`

## 1. Problem Framing
- **Who is the user and what job are they trying to do?**: The user of an encrypted clipboard manager frequently copies sensitive strings (passwords, API tokens, JWTs, private keys) and wants to search/filter their clipboard history. Currently the app supports text search within stored entries, but there is no OCR-based full-text search of captured images/screenshots.
- **Is the problem observed in this repo ([Inferred])?**: The codebase already has OCR infrastructure (`src/platform/macos.rs` has `perform_ocr_request`, `src/platform/windows/clipboard.rs` has image handling, `monitor.rs` captures images). Adding OCR-enhanced search would extend the existing search capability to image-based clipboard entries.
- **Smallest version that delivers value**: A minimal version that allows users to search the OCR-extracted text of captured images, with the same masking/privacy guarantees as text search.
- **Success look like and how to measure locally without telemetry that leaks secrets**: Success = user can find an previously captured image-based entry by typing search text that matches the OCR-extracted content. Measurement = count of search results that match OCR text, without leaking the actual secret content in logs or metrics.

## 2. Product Fit
- **Does the feature reinforce encryption/privacy positioning or weaken it?**: Reinforces — search helps users manage their clipboard history, reducing the need to re-copy secrets, and OCR text never leaves the local process (no network transmission).
- **Does it create a new secret class requiring masking, auto-clear, concealed clipboard markers, or zeroization?**: Yes — OCR-extracted text from images may contain secrets. The feature must mask OCR results by default, provide a toggleable visibility option, and add concealed/no-history markers on OCR-initiated copies (consistent with `ConcealedCheck` enum in `src/monitor.rs`).
- **Does it affect keyring fallback UX or require new permissions?**: No new keyring or permission changes needed. OCR runs locally; no OS-level key storage changes.
- **Does it introduce network access?**: No. OCR can run locally via available crates or the existing `vision`/`core-graphics` integrations already in the dependency graph.

## 3. Rust Implementation Options
For OCR-enhanced search, the following options are viable given the codebase:

**Option A: Add OCR crate (e.g., `tesseract` or `vision`)**
- **modules touched**: `src/app/search_highlight.rs` (add OCR result type), `src/monitor.rs` (trigger OCR on new image capture), `src/db/mod.rs` (store OCR text as searchable field)
- **new Cargo dependencies or features**: `tesseract` or `vision` crate (large native dependencies; would increase binary size significantly)
- **target-specific APIs required**: macOS has built-in vision/OCR via `objc2-app-kit` (already a dependency). Windows would need a separate OCR engine or cloud API. Linux would need Tesseract or similar.
- **error type changes**: New `OcrError` variant in the error type, or extend existing `anyhow::Error` context.
- **thread/channel changes**: OCR could be triggered via the existing `sync_channel(1)` job queue in `image_workers.rs`.
- **UI state changes (`logic()` vs `ui()`)**: Search state lives in `App` struct; OCR results would be displayed in the central panel alongside history entries.
- **DB schema migration and SQLCipher considerations**: Add `ocr_text` column to the clips table, indexed for search. SQLCipher encryption covers the new column automatically.

**Option B: Leverage existing `eframe`/`wgpu` OCR pipeline**
- The app already has OCR infrastructure in `src/platform/macos.rs` (`perform_ocr_request`) and `src/platform/windows/clipboard.rs`. If the OCR results are already being captured as part of the image import flow, adding searchability is a matter of extracting the text and storing it.
- **modules touched**: `src/db/mod.rs` (add/search OCR text field), `src/app/search_highlight.rs` (extend search to include OCR text)
- **new dependencies**: None (existing OCR pipeline used)
- **target-specific APIs**: Already covered by existing `objc2`/`windows` gates.

## 4. Cost and Risk
- **Cross-platform parity**: macOS has native OCR via Vision API (already dependency `objc2-app-kit`). Windows would require adding an OCR engine (Tesseract, Windows ML, or third-party). Linux would need Tesseract installed. This is the largest risk — three OSes, different OCR engines, different quality/cost profiles.
- **Supply chain**: Adding a new OCR crate (Tesseract bindings) brings in large C dependencies (leptonica, tesseract OCR engine), increasing binary size and compile time. If using existing vision pipeline, risk is lower.
- **FFI/unsafe**: macOS OCR via `objc2` is in the allowed `src/platform/macos.rs`. Windows/Linux OCR would add unsafe FFI outside the allowed files — would need to either (a) keep OCR in the allowed backend files, or (b) wrap in a safe facade.
- **Concurrency**: OCR processing is CPU-intensive; should use the existing job queue (`sync_channel(1)` / `image_workers.rs`) with `request_repaint_after` for async completion.
- **Performance**: OCR is the heaviest part; should have a configuration option to enable/disable, and a maximum text length limit for search indexing.
- **Testing**: Property-based tests for OCR text extraction accuracy; integration tests that capture screenshots and verify search matches.

## 5. Rollout Plan
- **Flag/feature-gate strategy**: Add a Cargo feature `ocr-search` gated by `#[cfg(feature = "ocr-search")]`. Default: disabled. UI toggle in Settings → Search → "Include OCR results."
- **Migration plan for DB schema**: Add `ocr_text TEXT` column to the clips table via a SQLCipher migration. Default to `NULL` for existing clips; OCR is run on-demand when a new image is captured.
- **Documentation updates**: README quickstart section on search; Settings help text for "Include OCR in search"; changelog entry.
- **Release checklist additions**: Smoke test capturing image clipboard entry and verifying OCR search finds it; packaging confirms OCR binaries are included (macOS only, or all three targets if Tesseract is statically compiled).

## 6. Recommendation
- **Recommendation**: Build MVP with **Option B** first — leverage the existing OCR pipeline infrastructure already in `src/platform/macos.rs` and `src/platform/windows/clipboard.rs`. Add searchability by extracting OCR text from the import flow and storing it in the DB. Defer adding a new OCR crate (Option A) to a later phase once the text-extraction + search pattern is validated.
- **Build / Defer / Reject**: **Build** the MVP with Option B; defer Option A (full OCR crate) until cross-platform OCR strategy is settled; reject premature expansion without validated MVP.
- **PR decomposition**:
  1. pure logic + tests: Add `ocr_text` field to DB model, extend search_highlight to include OCR text
  2. platform facade/stubs: Ensure OCR text extraction uses existing platform-specific safe facades in `platform/mod.rs` / `platform/macos.rs`
  3. UI wiring: Add "Include OCR in search" toggle in Settings → Search panel
  4. CI/docs/release: Add smoke test for image capture → OCR → search; update README and changelog

## Open Questions
1. Which OCR engine to use on Windows and Linux if the existing macOS Vision API is insufficient?
2. Should OCR text be indexed in the DB at capture time, or extracted on-demand during search?
3. What is the maximum OCR text length to index for search performance?
4. How to handle OCR failures (low-quality images) — show "OCR failed" in UI, or silently skip?

---
*This review uses a hypothetical "OCR-enhanced search" feature to demonstrate the feature exploration framework. No actual feature is being proposed or implemented at this time.*