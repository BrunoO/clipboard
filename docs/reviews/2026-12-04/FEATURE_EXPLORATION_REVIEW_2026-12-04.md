# Feature Exploration Review - 2026-12-04

## Executive Summary
- **Health Score**: 8/10
- **Critical Issues**: 0
- **High Issues**: 0
- **Total Findings**: 0
- **Estimated Remediation Effort**: N/A (feature exploration, not defect remediation)
- **Evidence Commands Run**: `rg -n 'Image|OCR|crop|blur|pixelate|write_clipboard_image|ImageTransform' docs/FEATURE_IMAGE_TRANSFORMATIONS.md docs/FEATURE_TRANSFORM_WORKBENCH.md src`.

## Problem Statement and Target User

Developers, technical writers, and support staff often copy screenshots containing personal or confidential details. The repository already identifies interactive crop/redaction as a built-in candidate because it is difficult to express ergonomically in a script (`docs/FEATURE_IMAGE_TRANSFORMATIONS.md:27-34`). This is a repository-grounded product opportunity, not user research; adoption or demand is not measured.

## Evidence from Repository

- `docs/FEATURE_IMAGE_TRANSFORMATIONS.md:7` says the Rhai image API is implemented while proposed built-in image actions remain ideas.
- `docs/FEATURE_IMAGE_TRANSFORMATIONS.md:34` explicitly names “Interactive Redaction & Crop” as requiring native UI controls.
- `docs/FEATURE_TRANSFORM_WORKBENCH.md:48-56,113-118` excludes image editing from the Workbench MVP and supports OCR-to-text only.
- Current image pipelines already use the `image` crate (`Cargo.toml:129`) and existing clipboard image read/write paths; no new dependency is evidently required for a basic crop/blur MVP.

## Options Comparison

| Option | Value | Cost/risk | Assessment |
|---|---|---|---|
| Keep image editing as Rhai scripts | Flexible for advanced users | Poor discoverability; no interactive selection | Keep for niche workflows |
| Built-in crop + blur/pixelate copy flow | Directly addresses screenshot privacy and common editing | New egui interaction/state; coordinate/bounds tests; cross-platform clipboard verification | **Recommended MVP** |
| Defer image editing | No new code or release risk | Leaves the documented privacy workflow unavailable | Reasonable only if product priorities/user demand are unknown |

## MVP Scope

Add a non-destructive image editing view with rectangle crop and blur/pixelate selection, preview, reset, and explicit **Copy edited image**. Do not mutate the stored history image or silently insert another history item. Reuse existing image decoding/encoding and clipboard output; do not add a crate unless a concrete gap is demonstrated.

## Risks and Mitigations

- **Privacy:** never log pixels or persist edits automatically; make copy/save actions explicit.
- **Secret handling:** treat edited screenshots as potentially sensitive; preserve existing secret-aware text flows and concealed-marker disclosures where supported.
- **Resource bounds:** enforce existing 40 MP limits and checked crop coordinates before allocating output.
- **Cross-platform:** keep image math platform-neutral; verify clipboard behavior on Windows/macOS/Linux and disclose Linux marker limitations.
- **Testing:** unit-test crop/selection bounds, dimensions, and pixel transforms; manual test clipboard output on each supported desktop OS.
- **Effort:** `[Inferred]` medium feature; refine after a prototype and platform verification. No metric/adoption estimate is available.

## Recommendation and PR Breakdown

**Recommendation: Build a narrowly scoped, copy-only MVP** after the security quick wins in the comprehensive summary. The idea is explicitly documented and can reuse existing image dependencies; no analytics or network access is needed.

1. Pure image crop/blur/pixelate functions + bounds tests.
2. Platform-neutral selection/view state and egui preview.
3. Clipboard copy wiring via existing image writer; no automatic DB mutation.
4. Cross-platform manual verification, privacy copy, Quick Start/README updates.

## Open Questions
- Should initial selection support only rectangle crop and blur, or also pixelation?
- Is copy-only sufficient, or is “save as new history item” a user requirement?
- Which supported OS/desktop combinations should be in the first manual test pass?

## Findings

### Critical
No findings in this category.

### High
No findings in this category.

### Medium
No findings in this category.

### Low
No findings in this category.

## Quick Wins
No findings in this category.

## Recommended Actions
Use the PR breakdown above; validate the smallest privacy-safe workflow before expanding the image feature catalog.

## Coverage
- Problem/product fit: grounded in existing feature docs; demand remains unmeasured.
- Rust implementation options: existing `image` dependency and clipboard paths; no new dependency proposed.
- Privacy, FFI, concurrency, and performance: mitigations listed above.
- Rollout/testing/docs: PR breakdown and test plan listed above.

## Summary of Reports
See the [Comprehensive Review Summary](./COMPREHENSIVE_REVIEW_SUMMARY_2026-12-04.md) for links to all generated reports.
