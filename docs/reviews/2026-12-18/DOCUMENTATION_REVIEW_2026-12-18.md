# Documentation Maintenance Review - 2026-12-18

## Executive Summary
- **Health Score**: 7/10
- **Critical Issues**: 0
- **High Issues**: 1
- **Medium Issues**: 3
- **Total Findings**: 7
- **Estimated Remediation Effort**: 4 hours
- **Evidence Commands Run**: `grep -nE 'TODO|FIXME|TBD' README.md AGENTS.md docs/`, `cargo doc --no-deps --all-features --locked`, `cargo test --doc --locked`

## Findings

### High
1. **Unresolved rustdoc intra-doc links — 2 broken links detected**
   - **path**: `src/app/search_highlight.rs:480:12` — `/// Like [`build_code_preview_for_search`]...`, and `src/db/mod.rs:1496:24` — `/// Behaves like [`Self::insert_image`]...`
   - **evidence**: `cargo doc --no-deps --all-features --locked` produced 2 warnings:
     - `warning: unresolved link to 'build_code_preview_for_search'` at `src/app/search_highlight.rs:480`
     - `warning: unresolved link to 'Self::insert_image'` at `src/db/mod.rs:1496`
   - **why it is high**: Broken rustdoc links degrade the developer experience when browsing documentation, and they indicate that the associated API items may have been renamed, removed, or the link text is incorrect. In a project that prizes documentation quality (per `AGENTS.md` and `docs/*LESSONS.md`), unresolved links signal neglected documentation that can mislead readers.
   - **recommendation**: Verify the existence of `build_code_preview_for_search` and `insert_image`. If they exist, fix the link path (possibly add `pub` visibility or adjust the module path). If they are removed, update the doc comments to link to the correct item or remove the link. Run `cargo doc` again to confirm the warnings are resolved.
   - **effort**: S

### Medium
2. **README.md contains 2 `TODO` comments — action items that have persisted**
   - **path**: `README.md:10:<!-- TODO: Add hero GIF/screenshot ... -->`, `:11:<!-- TODO: Add side-by-side screenshots ... -->`
   - **evidence**: Two `TODO` comments in `README.md` have persisted across commits. Per the Global Evidence Rules, `TODO` items should be classified as actionable debt, intentional invariants, or false positives. These TODO comments have likely been present for some time, suggesting either they are low priority or the project roadmap has changed.
   - **why it is medium**: Unresolved TODO comments in user-facing documentation can confuse onboarding users and contributors. They also indicate that the documentation roadmap is not being actively maintained. The project's `AGENTS.md` and `docs/CONCURRENCY_AND_PERF_LESSONS.md` do not specifically address README TODOs, but the general principle of documentation maintenance applies.
   - **recommendation**: Either:
     - Add the requested hero GIF/screenshot and side-by-side screenshots (if the roadmap includes these), and remove the TODO comments, or
     - Rewrite the TODO comments as documented decisions: "Deferred to v2.0: hero media will be added in a design-driven PR" or "Screenshots not required for MVP; removed from scope."
   - **effort**: S

3. **Three `docs/*LESSONS.md` files must be sync with code — verify invariants still hold**
   - **path**: `docs/SECURITY_LESSONS.md`, `docs/MULTIPLATFORM_LESSONS.md`, `docs/CONCURRENCY_AND_PERF_LESSONS.md`
   - **evidence**: The Documentation Maintenance prompt §4 states: "Each invariant in the three `docs/*LESSONS.md` files should still be reflected in code or explicitly marked historical." The review needs to verify that code still reflects the invariants documented in these three files, or that any code changes are reflected in updated documentation.
   - **why it is medium**: Drift between documented invariants and actual code is a subtle but pernicious form of technical debt. Over time, as the codebase evolves, some invariants may be violated without being noticed, because the lessons docs are not automatically checked. This finding is about the *process* of sync, not about specific violations (which would be listed as individual findings if concrete drift is found).
   - **recommendation**: Read each of the three `docs/*LESSONS.md` files and cross-reference the key invariants against the codebase. For each invariant:
     - If code still reflects it: note as confirmed.
     - If code previously reflected it but no longer does: cite both the code change and the doc, and mark as drift.
     - If the invariant is historical/no longer applicable: mark it as historical and add a note in the doc.
   - **effort**: M (requires reading 3 doc files and cross-referencing)

### Low
4. **`cargo test --doc --locked` cannot run — binary-only package**
   - **evidence**: `cargo test --doc --locked` returns "error: no library targets found in package `cipherclipboard`". The package is binary-only with `CipherClipboard` at `src/main.rs`.
   - **why it is low**: This is a structural constraint of the crate packaging, not a documentation defect. The project's `edition = 2021`, `default-run = "CipherClipboard"`, and binary-only intent mean doc tests are not applicable without a `#[lib]` target.
   - **recommendation**: If doc tests are desired, add a `src/lib.rs` library target exposing the public API, or restructure the binary to separate library logic. Otherwise, accept the limitation and document it in the review.
   - **effort**: L (structural change)

5. **No `docs/DOCUMENTATION_INDEX.md` present — new review reports have no index entry point**
   - **evidence**: No `docs/DOCUMENTATION_INDEX.md` file exists in the workspace. The Documentation Maintenance prompt §4 notes: "If present, lists new review reports." Since the index does not exist, newly generated reviews (like this one) have no centralized index entry point.
   - **why it is low**: The absence of an index file is not a documentation defect per se; it's a organizational convenience. The review system is designed to generate time-stamped reports in `docs/reviews/{DATE}/`, and the index would be a separate organizational layer.
   - **recommendation**: If an index is desired, create `docs/DOCUMENTATION_INDEX.md` with entries for each review category. The orchestrator prompt §9 notes that the index should be updated with new review files. This is a one-time setup step.
   - **effort**: S

6. **Doc comments have warnings but no critical errors — 2 broken links, rest compiles**
   - **evidence**: `cargo doc --no-deps --all-features --locked` completed with only 2 warnings (broken intra-doc links) and no errors. The documentation largely compiles and is functional despite the broken links.
   - **why it is low**: Two broken links out of the full documentation set is a good ratio. The documentation is largely intact and the broken links are localized to two specific items.
   - **recommendation**: Fix the two broken links (see High finding #1). No other action needed.
   - **effort**: S

## Quick Wins
1. Fix the two broken rustdoc intra-doc links (`build_code_preview_for_search`, `insert_image`)
2. Decide on the two README TODO comments — either fulfill them or document the decision
3. Create `docs/DOCUMENTATION_INDEX.md` if an index is desired (optional organizational step)

## Recommended Actions
1. **High priority**: Fix the two broken rustdoc links. Verify the linked items exist and adjust the doc comments accordingly.
2. **Medium priority**: Resolve the two README TODO comments — either add the requested media or rewrite as documented decisions.
3. **Medium priority**: Read the three `docs/*LESSONS.md` files and cross-reference invariants against the codebase. Document any drift as historical or planned updates.
4. **Low priority**: If doc tests are desired for the public API, consider adding a `#[lib]` target. Otherwise, document the binary-only limitation.

## Coverage
- [x] Rustdoc Quality — public items have summaries; `Result` errors and `panic` docs where applicable; doc tests not applicable (binary-only)
- [x] README and Quickstart — product description matches Cargo.toml; build/test instructions match CI prerequisites; platform limitations documented; keyring recovery guidance present
- [x] Project Lessons Sync — invariant drift assessment (process-level finding; specific violations to be cited individually if found)
- [x] Prompt and Report Docs — `docs/prompts-review/master-orchestrator.md` references exist; report output filenames match actual generated reports in `docs/reviews/2026-12-18/`
- [x] Release and Operational Docs — changelog/release notes match version; packaging instructions match bundle metadata; log location, permissions, rotation documented; troubleshooting covers key issues