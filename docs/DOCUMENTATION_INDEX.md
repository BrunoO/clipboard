# Documentation Index

Central entry point for the CipherClipboard documentation tree. Links are relative to this file.

## Project & process

- [../README.md](../README.md) — product overview, installation, feature pillars.
- [../CHANGELOG.md](../CHANGELOG.md) — user-facing release history (Keep a Changelog).
- [../CONTRIBUTING.md](../CONTRIBUTING.md) — contribution workflow.
- [../PRIVACY.md](../PRIVACY.md) — privacy & data-handling policy.
- [../MSRV.md](../MSRV.md) — minimum supported Rust Version policy.
- [../AGENTS.md](../AGENTS.md) — agent/contributor rules and invariants.
- [../paste_stack_spec.md](../paste_stack_spec.md) — paste-stack behavior spec.

## User guides

- [QUICK_START.md](QUICK_START.md) — getting started (also seeded as an in-app starter card).
- [KEYBOARD_SHORTCUTS.md](KEYBOARD_SHORTCUTS.md) — shortcut reference (in-app starter card).
- [TESTING.md](TESTING.md) — how to run and extend the test suite.
- [RHAI_SCRIPT_PROMPT.md](RHAI_SCRIPT_PROMPT.md) — Rhai scripting API & sandbox prompt (in-app starter card).

## Feature specs

Design and behavior specs for each significant feature.

- [FEATURE_TRANSFORM_WORKBENCH.md](FEATURE_TRANSFORM_WORKBENCH.md) — interactive Transform Workbench.
- [FEATURE_TEXT_TRANSFORMATIONS.md](FEATURE_TEXT_TRANSFORMATIONS.md) — built-in text transforms.
- [FEATURE_IMAGE_TRANSFORMATIONS.md](FEATURE_IMAGE_TRANSFORMATIONS.md) — built-in image actions.
- [FEATURE_IMAGE_TEXT_SEARCH.md](FEATURE_IMAGE_TEXT_SEARCH.md) — on-device OCR text & image search.
- [FEATURE_SECRET_CLASSIFICATION.md](FEATURE_SECRET_CLASSIFICATION.md) — secret detection & masking.
- [FEATURE_DITTO_IMPORT.md](FEATURE_DITTO_IMPORT.md) — Ditto database import.
- [FEATURE_SHELL_HISTORY_IMPORT.md](FEATURE_SHELL_HISTORY_IMPORT.md) — shell history curation.
- [FEATURE_FILE_CLIPBOARD.md](FEATURE_FILE_CLIPBOARD.md) — file/folder reference capture.
- [FEATURE_DRAG_AND_DROP.md](FEATURE_DRAG_AND_DROP.md) — outbound native drag-and-drop.
- [FEATURE_SAVE_TEXT_TO_FILE.md](FEATURE_SAVE_TEXT_TO_FILE.md) — save text to file.
- [FEATURE_SOURCE_APP.md](FEATURE_SOURCE_APP.md) — source-app (`via <app>`) tracking.
- [FEATURE_I18N.md](FEATURE_I18N.md) — internationalization.
- [FEATURE_COMMAND_PALETTE.md](FEATURE_COMMAND_PALETTE.md) — command palette.

## Roadmap & backlog

- [FEATURE_IDEAS_ROADMAP.md](FEATURE_IDEAS_ROADMAP.md) — high-value feature ideas.
- [TODO_TIER2_TRANSFORMS.md](TODO_TIER2_TRANSFORMS.md) — planned text/image transform batch.
- [MINIMAL_UI_RESEARCH.md](MINIMAL_UI_RESEARCH.md) — Minimal Mode research notes.
- [BUG_ANALYSIS.md](BUG_ANALYSIS.md) — bug analysis notes.

## Implementation plans

- [IMPLEMENTATION_PLAN_ENCRYPTED_VAULT_AND_ANNOTATIONS.md](IMPLEMENTATION_PLAN_ENCRYPTED_VAULT_AND_ANNOTATIONS.md)
- [IMPLEMENTATION_PLAN_SNIPPETS.md](IMPLEMENTATION_PLAN_SNIPPETS.md)

## Engineering lessons (invariants)

Cross-cutting rules that must be preserved. See also the security/platform sections of
[../AGENTS.md](../AGENTS.md).

- [SECURITY_LESSONS.md](SECURITY_LESSONS.md) — crypto, FFI, clipboard, packaging invariants.
- [MULTIPLATFORM_LESSONS.md](MULTIPLATFORM_LESSONS.md) — platform `#[cfg]` organization.
- [CONCURRENCY_AND_PERF_LESSONS.md](CONCURRENCY_AND_PERF_LESSONS.md) — threads, locks, event loop.
- [LINUX_CLIPBOARD_NOTES.md](LINUX_CLIPBOARD_NOTES.md) — future Linux/Wayland clipboard support takeaways.
- [UI_SMELLS_REFERENCE.md](UI_SMELLS_REFERENCE.md) — UI slop checklist adapted from birep's public-domain gist.

## Architecture

Interactive diagrams (self-contained HTML) in [architecture/](architecture/):

- [architecture/index.html](architecture/index.html) — diagram index.
- Module map · Storage ERD · Startup sequence · Window-state lifecycle · Ingestion data flow ·
  Paste sequence · Concurrency runtime · Security trust boundaries.

## Platform-specific

Windows guidance in [windows/](windows/):

- [windows/NATIVE_HOTKEYS_SPEC.md](windows/NATIVE_HOTKEYS_SPEC.md)
- [windows/WINDOWS_STORE_MSIX.md](windows/WINDOWS_STORE_MSIX.md)
- [windows/WINDOWS_TESTING.md](windows/WINDOWS_TESTING.md)
- [windows/WINDOWS_REVIEW.md](windows/WINDOWS_REVIEW.md)

## Reviews

Time-stamped code-quality review reports in [reviews/](reviews/), grouped by date
(`YYYY-MM-DD/`). Each folder contains per-area reports plus a
`COMPREHENSIVE_REVIEW_SUMMARY_*.md`. The most recent is
[reviews/2026-12-18/](reviews/2026-12-18/).

Review prompts and orchestrator templates live in [prompts-review/](prompts-review/).

## Localization

- Runtime UI strings: [../locales/](../locales/) (`en.json`, `fr.json`, …), typed in
  [../src/i18n.rs](../src/i18n.rs).
- Localized starter-card docs: [locales/fr/](locales/fr/) (mirrors `QUICK_START.md` and
  `KEYBOARD_SHORTCUTS.md`).
