# Feature Exploration Review - 2026-12-02

> **Historical snapshot:** This review reflects the repository at HEAD `16fd0e4` on 2026-12-02. The Transform Workbench has since been implemented; the “not yet implemented” findings and build recommendation below are not current status. See [`FEATURE_TRANSFORM_WORKBENCH.md`](../../FEATURE_TRANSFORM_WORKBENCH.md) for the current implementation summary.

## Executive Summary
- **Health Score**: 8/10 ([Inferred] weighting of 0 critical, 2 high, 3 medium, and 1 low evidence-backed findings; `docs/FEATURE_TRANSFORM_WORKBENCH.md` is a well-scoped, privacy-preserving Draft spec that fits CipherClipboard's architecture and requires zero new Cargo dependencies, zero `unsafe` code, and zero SQLCipher schema migrations, but 6 concrete integration gaps must be addressed before implementation)
- **Critical Issues**: 0
- **High Issues**: 2
- **Total Findings**: 6 (0 Critical, 2 High, 3 Medium, 1 Low)
- **Estimated Remediation Effort**: 18–28 hours `[Inferred]` across 4 staged PRs (pure state/applicability refactor, copy/OCR plumbing, Workbench UI, and docs/verification); not a measured artifact
- **Evidence Commands Run**:
  - `rg -n 'Workbench|workbench' src/` → exit 1 (no matches; confirms Transform Workbench is not yet implemented at HEAD `16fd0e4`).
  - `rg -n 'Key::T|copy_transformed_to_clipboard|copy_secret_to_clipboard|ocr_rx|ExtractTextFromImage|add_secret|insert_text|insert_secret' src/app/ src/db/` → confirmed `Key::T` is unbound in `src/app/keyboard.rs` (only formatted at `src/app/keyboard.rs:234`), `copy_transformed_to_clipboard` at `src/app/mod.rs:808`, `copy_secret_to_clipboard` at `src/app/mod.rs:775`, `ocr_rx` at `src/app/mod.rs:213,1346`, and `Database::insert_secret` at `src/db/mod.rs:832`.
  - Baseline evidence reviewed from shared `baseline_evidence.txt` (HEAD `16fd0e4`, `cargo fmt`, `cargo check`, `cargo clippy`, and `217 passed` tests all green).

---

## Problem Statement & Target User

- **Target User:** Developers, SREs, and power users who copy messy logs, code snippets, JSON payloads, tabular data, or OCR-extracted screenshots and need to iteratively clean, redact, chain transforms, inspect intermediate output, and optionally tweak text before pasting into an AI coding agent, ticket, terminal, or editor (`docs/FEATURE_TRANSFORM_WORKBENCH.md:9-23`, `README.md:8,28-45`).
- **Observed Problem (in repo):** Today, transformations are strictly one-shot actions from the card `⋯` / context menu (`src/app/card_menu.rs:109-153`), which immediately copy transformed text to the clipboard (`src/app/history_view.rs:527-529`). Users cannot chain multiple built-in transforms or Rhai scripts, inspect or manually edit intermediate results, undo/redo steps, or force-apply a transform when `applies_to` heuristics miss (`docs/FEATURE_TRANSFORM_WORKBENCH.md:11-18`).
- **Smallest Valuable Version (MVP Scope):** Phase W1 + W2 core: `ActiveView::Workbench` loaded from any non-`Files`/non-`Image` history item (plus `Cmd/Ctrl+T` quick-launch), searchable built-in transform catalog with `Show all` toggle, cursor-based Undo/Redo step stack, non-destructive `Copy` (stay open) and `Copy & Close` (dismiss/auto-paste), inline error display, and strict secret parity.
- **Local Success Criteria (Zero Telemetry):** Measured locally via unit/integration tests on step transitions, secret-policy enforcement, zero hidden-window repaint regressions, and manual latency/UX verification on large buffers (`<= 1 MiB`) without adding any network telemetry.

### Evidence from Repository
- **Active Unimplemented Proposal:** `docs/FEATURE_TRANSFORM_WORKBENCH.md:5` (`**Draft / proposal spec.**`); `rg -n 'Workbench|workbench' src/` returns zero matches.
- **Already Implemented Sibling Features (Context):** Paste Stack (`src/app/paste_stack.rs`), File Clipboard (`src/files.rs`), Shell History Curation (`src/shell_history.rs`, `src/app/shell_history_import.rs`), and Outbound Drag-and-Drop (`src/platform/windows/drag.rs`, `src/platform/macos.rs`) are already implemented at HEAD `16fd0e4`, making Transform Workbench the highest-leverage next unimplemented product spec in `docs/`.
- **Product Fit & Privacy:** Reinforces CipherClipboard's local-first, zero-network, AI-prompt-sanitization positioning (`README.md:32-36`). Requires no network access, no new OS permissions, no keyring changes, no SQLCipher schema migrations, and no `unsafe` FFI.

---

## Options Comparison

| Dimension | Option A: Dedicated `ActiveView::Workbench` (Spec Recommended) | Option B: Modal Quick-Transform Palette Only | Option C: In-Place Card Mutation + Chained Submenus |
|---|---|---|---|
| **User Value** | Supports multi-step chaining, Undo/Redo, manual edits, OCR ingestion, and `Cmd/Ctrl+T` quick-launch (`docs/FEATURE_TRANSFORM_WORKBENCH.md:61-71`). | Fast one-shot search, but cannot chain steps, inspect full output, or undo/redo. | Avoids a new view, but violates non-destructive history principle and cramps multi-line previews. |
| **Modules Touched** | `src/app/mod.rs`, `src/app/workbench_view.rs` (new), `src/app/chrome_view.rs`, `src/app/card_menu.rs`, `src/app/history_view.rs`, `src/app/keyboard.rs`, `src/transform/mod.rs`, `src/script.rs`. | `src/app/dialogs.rs`, `src/app/mod.rs`, `src/app/keyboard.rs`. | `src/app/card_view.rs`, `src/app/card_menu.rs`, `src/db/mod.rs`. |
| **New Cargo Deps** | None (reuses `egui::TextEdit`, `transform`, `rhai`, `zeroize`). | None. | None. |
| **Platform FFI / `unsafe`** | None (100% safe Rust; cross-platform parity on macOS, Windows, Linux). | None. | None. |
| **DB Schema Migration** | None (`Save as new entry` reuses `Database::insert_text` / `insert_secret`). | None. | Would require destructive `UPDATE` or revision column migration. |
| **Secret & Privacy Risk** | Low if step buffers use `Zeroizing<String>` and copy uses secret path with `dismiss` flag. | Low (single transient buffer). | High (risk of mutating or un-masking original secret record). |
| **Maintenance Cost** | Medium (isolated `workbench_view.rs` + pure state unit tests). | Low. | High (bloats already-large `card_view.rs` at 1,761 lines). |

---

## Findings

### Critical
No findings in this category.

### High

**F1 — `copy_secret_to_clipboard` and `copy_transformed_to_clipboard` unconditionally trigger `hide_on_copy` dismissal and overwrite secret toasts**
- **Area:** Copy finalization & secret parity (`src/app/mod.rs`)
- **Severity:** High
- **Evidence:**
  - `src/app/mod.rs:804-821`:
    ```rust
                self.finish_copy(ctx, &msg, self.settings.hide_on_copy);
            }
        }

        fn copy_transformed_to_clipboard(
            &mut self,
            content: &str,
            toast: &str,
            is_secret: bool,
            ctx: &egui::Context,
        ) {
            if is_secret {
                self.copy_secret_to_clipboard(content, ctx);
            } else {
                self.copy_text_to_clipboard(content, ctx);
            }
            self.show_toast(toast);
        }
    ```
  - Compare `copy_generated_password` at `src/app/mod.rs:823`, which already accepts `dismiss: bool`:
    ```rust
    fn copy_generated_password(&mut self, ctx: &egui::Context, dismiss: bool) {
    ```
- **Risk & Mitigation:** `docs/FEATURE_TRANSFORM_WORKBENCH.md:250-252` requires `Copy` to keep the Workbench open (no hide/auto-paste) while `Copy & Close` follows `finish_copy` dismissal, and requires secret-derived buffers to preserve skip-capture, concealed marking, zeroization, and auto-clear. Calling the current `copy_transformed_to_clipboard` from Workbench would dismiss the window mid-iteration whenever `hide_on_copy` is enabled, AND line 820 unconditionally calls `self.show_toast(toast)`, which overwrites any clipboard-unavailable warning or secret auto-clear countdown toast.
- **Recommendation:** Add a `dismiss: bool` parameter (or internal helper) to `copy_text_to_clipboard` and `copy_secret_to_clipboard`, return `bool` indicating write success so callers never overwrite failure toasts, and preserve the secret auto-clear countdown toast when `is_secret` is true.

**F2 — `handle_ocr_results` hardcodes direct clipboard copy with `is_secret = false` instead of supporting Workbench ingestion and secret classification**
- **Area:** Async OCR worker routing & secret safety (`src/app/mod.rs`)
- **Severity:** High
- **Evidence:**
  - `src/app/mod.rs:213-214`:
    ```rust
    pub(crate) ocr_rx: Receiver<Result<(i64, String), (i64, String)>>,
    pub(crate) ocr_tx: Sender<Result<(i64, String), (i64, String)>>,
    ```
  - `src/app/mod.rs:1345-1361`:
    ```rust
    fn handle_ocr_results(&mut self, ctx: &egui::Context) {
        while let Ok(res) = self.services.ocr_rx.try_recv() {
            match res {
                Ok((_id, text)) => {
                    let trimmed = text.trim();
                    if trimmed.is_empty() {
                        self.show_toast(&format!("{} No text detected in image.", icons::INFO));
                    } else {
                        let char_count = trimmed.chars().count();
                        let line_count = trimmed.lines().count();
                        let toast = format!(
                            "{} Extracted {char_count} chars ({line_count} lines) to clipboard!",
                            icons::CHECK
                        );
                        self.copy_transformed_to_clipboard(trimmed, &toast, false, ctx);
                    }
                }
    ```
- **Risk & Mitigation:** Phase W3 of `docs/FEATURE_TRANSFORM_WORKBENCH.md:23,436-439` ingests image OCR results as a Workbench text step. Because `ocr_rx` carries only `(i64, String)` and always writes directly to the system clipboard with `is_secret = false`, OCR triggered from Workbench would overwrite the OS clipboard instead of updating the Workbench buffer, and OCR text extracted from a screenshot of credentials would never be checked by `crate::secret::is_likely_secret`.
- **Recommendation:** Evolve the OCR channel message to carry an explicit destination (`OcrDestination::Clipboard` vs `OcrDestination::Workbench { session_id: u64 }`) so stale results from a closed Workbench session are discarded, and run `crate::secret::is_likely_secret(trimmed)` when ingesting OCR text into Workbench so secret-bearing screenshots automatically elevate `is_secret = true`.

### Medium

**F3 — `TextTransform::applies_to` and `ScriptRegistry::applies_to` are coupled to `&ClipboardItem` rather than a working text buffer**
- **Area:** Transform applicability evaluation (`src/transform/mod.rs`, `src/script.rs`)
- **Severity:** Medium
- **Evidence:**
  - `src/transform/mod.rs:467-482`:
    ```rust
    pub(crate) fn applies_to(self, item: &ClipboardItem) -> bool {
        if matches!(item.kind, ItemKind::Image | ItemKind::Files) {
            return false;
        }
        let text = &item.content;
        match self {
            Self::PrepareLogForAi => text.contains('\n') || text.contains('\x1b'),
            Self::PrepareTableForAi => is_likely_tabular(text),
            Self::ExcelTranspose => is_excel_transposable(text, item.is_excel),
            ...
            Self::ListToExcelColumn | Self::ListToExcelRow => {
                !matches!(item.kind, ItemKind::Code | ItemKind::Url) && is_convertible_list(text)
            }
            Self::MarkdownTableToExcel => parse_markdown_table(text).is_some(),
            Self::StripFormatting => has_strippable_formatting(item),
    ```
  - `src/script.rs:323-328`:
    ```rust
    pub(crate) fn applies_to(&self, script: &CustomScript, item: &ClipboardItem) -> bool {
        match script.target {
            ScriptTarget::Text => {
                if item.kind == ItemKind::Image || item.content.trim().is_empty() {
                    return false;
                }
    ```
- **Risk & Mitigation:** In a multi-step Workbench, the active text buffer mutates after every transform (e.g., `Base64Decode` turning Base64 into JSON, or `StripFormatting` removing HTML). Re-evaluating applicability against the original `ClipboardItem` would yield stale results, while synthesizing a full `ClipboardItem` on every UI frame would waste allocations. Note also that `ScriptRegistry::applies_to` (`src/script.rs:326`) checks `item.kind == ItemKind::Image` but does not guard `ItemKind::Files` (currently guarded only at `src/app/card_menu.rs:115`).
- **Recommendation:** Extract a lightweight borrowed helper (`applies_to_text(self, text: &str, kind: ItemKind, is_excel: bool) -> bool` on `TextTransform` and `applies_to_text(&self, script, text: &str) -> bool` on `ScriptRegistry`), also excluding `ItemKind::Files` inside `ScriptRegistry::applies_to`, and recompute applicability only when the Workbench step index changes (cached on `WorkbenchState`).

**F4 — Secret-derived Workbench step stacks need `zeroize::Zeroizing` buffers and explicit clearing on exit/hide**
- **Area:** Secret memory lifecycle (`docs/FEATURE_TRANSFORM_WORKBENCH.md`, `AGENTS.md`)
- **Severity:** Medium
- **Evidence:**
  - `AGENTS.md`: *"Never log clipboard contents or secrets in release builds; wrap in-memory secrets in `zeroize::Zeroizing`."*
  - `src/app/mod.rs:777`: existing secret handling wraps copies in `zeroize::Zeroizing::new(secret.to_string())`.
  - `docs/FEATURE_TRANSFORM_WORKBENCH.md:295-305` specifies `is_secret = true` for secret-derived sessions with a multi-step undo/redo history, but does not specify `Zeroizing<String>` storage for step snapshots or pending manual edit buffers.
- **Risk & Mitigation:** Storing secret step snapshots in plain `Vec<String>` leaves multiple plaintext copies of transformed credentials in heap memory after `Reset`, `Back`, or window dismissal.
- **Recommendation:** Wrap Workbench step text and pending edit buffers in `zeroize::Zeroizing<String>` (or a `WorkbenchText` wrapper that zeroizes on drop when `is_secret` is true), cap step history (e.g., 50 steps) to bound memory, and zeroize/drop secret Workbench sessions when closing or resetting.

**F5 — `docs/FEATURE_TRANSFORM_WORKBENCH.md` baseline references have drifted from HEAD `16fd0e4` module layout and `ItemKind::Files`**
- **Area:** Spec/codebase alignment (`docs/FEATURE_TRANSFORM_WORKBENCH.md`, `src/db/mod.rs`, `src/app/`)
- **Severity:** Medium
- **Evidence:**
  - `docs/FEATURE_TRANSFORM_WORKBENCH.md:29-34` lists `src/db.rs`, `src/transform.rs`, and `src/app/history_view.rs` (for card menus), whereas HEAD `16fd0e4` (`baseline_evidence.txt:4-13`) has refactored them into `src/db/mod.rs`, `src/transform/{mod,ai,cleanup,excel,text}.rs`, `src/app/card_menu.rs`, `src/app/card_view.rs`, `src/app/chrome_view.rs`, `src/app/dialogs.rs`, and `src/app/keyboard.rs`.
  - `src/db/mod.rs:33-46`: `ClipboardItem` now includes `file_refs: Vec<crate::files::FileRef>` and `is_excel: bool`, and `ItemKind::Files` (`src/db/mod.rs:13`) is excluded from text transforms at `src/app/card_menu.rs:115`.
- **Risk & Mitigation:** Implementers following the stale file table may miss `ItemKind::Files` exclusion in `Open in Workbench` / `Cmd/Ctrl+T` quick-launch or place Workbench shortcuts outside `src/app/keyboard.rs`.
- **Recommendation:** Update the baseline table in `docs/FEATURE_TRANSFORM_WORKBENCH.md` to reference the current submodule paths and explicitly exclude `ItemKind::Files` from Workbench text ingestion.

### Low

**F6 — Manual-edit idle debounce timer must respect `eframe` 0.36+ hidden-window repaint invariants**
- **Area:** Event loop & repaint efficiency (`docs/FEATURE_TRANSFORM_WORKBENCH.md`, `docs/CONCURRENCY_AND_PERF_LESSONS.md`)
- **Severity:** Low
- **Evidence:**
  - `docs/FEATURE_TRANSFORM_WORKBENCH.md:268`: *"debounce idle commit (750–1000 ms) when content changed."*
  - `AGENTS.md`: *"In `eframe` 0.36+, keep hidden-window/background wake handlers ... in `App::logic()`, keep keyboard/pointer input in `App::ui()`, and avoid unconditional hidden-window repaint timers."*
  - `src/script.rs:48-51`: Rhai scripts execute synchronously under hard caps (`MAX_RHAI_OPERATIONS = 50_000`, `MAX_RHAI_STRING_BYTES = 1_048_576`), so hover auto-execution of scripts is rightly disabled in the spec (`docs/FEATURE_TRANSFORM_WORKBENCH.md:321`).
- **Risk & Mitigation:** Leaving an active debounce repaint timer running after the window hides would waste background wakeups/battery.
- **Recommendation:** Commit any pending manual edit immediately on view switch (`Esc`/`Back`) or window hide, and only request a one-shot `ctx.request_repaint_after(...)` while `self.window_state.is_visible && self.active_view == ActiveView::Workbench && has_pending_edit`.

---

## Risks and Mitigations

| Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|
| Secret leakage via non-zeroized step history or accidental `Copy` toast overwrite | Medium | High | Wrap secret step buffers in `Zeroizing<String>` (F4); refactor `copy_secret_to_clipboard` with `dismiss: bool` and success return (F1). |
| OCR of sensitive screenshot bypasses secret masking | Medium | High | Route OCR via `OcrDestination::Workbench` and run `secret::is_likely_secret` on OCR text (F2). |
| UI jank from per-frame `applies_to` or Rhai script execution | Low | Medium | Cache applicable transform list per step cursor (F3); keep scripts explicit-click only (never hover auto-run). |
| Hidden-window repaint timer leak from manual edit debounce | Low | Low | Flush pending edit on hide/navigation; gate repaint timer on `is_visible` (F6). |
| Scope creep into full IDE / saved macros / destructive replace | Medium | Medium | Enforce MVP non-goals in `docs/FEATURE_TRANSFORM_WORKBENCH.md:49-58`; defer `Replace original`, diff view, and macros to Phase W4. |

---

## Recommendation & PR Breakdown

**Recommendation: BUILD (Staged MVP — Phases W1–W3).**
Transform Workbench delivers high developer value directly aligned with CipherClipboard's core promise (encrypted local workspace + AI prompt sanitization) at zero supply-chain cost, zero `unsafe` FFI expansion, and full 3-OS parity (macOS, Windows, Linux).

### Decomposed PR Plan
1. **PR 1 — Pure Logic, Applicability Refactor & Tests (~4–6h `[Inferred]`):**
   - Add `applies_to_text` helpers in `src/transform/mod.rs` and `src/script.rs` (excluding `ItemKind::Files`).
   - Create `src/app/workbench.rs` (pure `WorkbenchState`: cursor-based Undo/Redo stack, `Zeroizing<String>` secret storage, detached snapshot handling, step cap, unit tests).
2. **PR 2 — Copy & OCR Plumbing (~3–5h `[Inferred]`):**
   - Add `dismiss: bool` and success status to `copy_text_to_clipboard` / `copy_secret_to_clipboard` in `src/app/mod.rs`.
   - Extend `ocr_tx`/`ocr_rx` with `OcrDestination` and secret classification on OCR ingestion.
3. **PR 3 — Workbench UI & Keyboard Integration (~8–12h `[Inferred]`):**
   - Add `ActiveView::Workbench`, top-bar navigation in `src/app/chrome_view.rs`, `Open in Workbench` in `src/app/card_menu.rs`, and `Cmd/Ctrl+T` quick-launch in `src/app/keyboard.rs`.
   - Implement `src/app/workbench_view.rs` (catalog search, `Show all` toggle, `TextEdit` with bounded debounce commit, step timeline, `Copy` / `Copy & Close` / `Save as new entry` / `Reset`).
4. **PR 4 — Docs, Release Checklist & Manual Verification (~3–5h `[Inferred]`):**
   - Update `docs/FEATURE_TRANSFORM_WORKBENCH.md` status and baseline table, `README.md`, and `docs/windows/WINDOWS_TESTING.md`.
   - Run full `cargo fmt -- --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, and manual dark/light + secret + hidden-window verification.

---

## Quick Wins
1. **Guard `ItemKind::Files` in `ScriptRegistry::applies_to` (`src/script.rs:326`)**: 1-line fix (`matches!(item.kind, ItemKind::Image | ItemKind::Files)`) prevents future callers from accidentally evaluating text scripts on serialized `file://` URL JSON payloads.
2. **Add `dismiss: bool` to `copy_secret_to_clipboard` / `copy_text_to_clipboard` (`src/app/mod.rs:775-821`)**: Matches `copy_generated_password` (`src/app/mod.rs:823`) and fixes the unconditional toast overwrite in `copy_transformed_to_clipboard`.
3. **Update `docs/FEATURE_TRANSFORM_WORKBENCH.md` baseline table**: Sync file paths to `src/db/mod.rs`, `src/transform/mod.rs`, `src/app/card_menu.rs`, and `src/app/keyboard.rs` so PR 1 starts from accurate references.

## Recommended Actions
1. **P0 (Before coding W1):** Implement F1 (`dismiss: bool` copy path) and F4 (`Zeroizing<String>` step buffer design) so secret invariants are baked into the first PR.
2. **P1 (PR 1–2):** Extract `applies_to_text` (F3) and route `ocr_rx` with `OcrDestination` + secret detection (F2).
3. **P2 (PR 3):** Ship `ActiveView::Workbench` with visibility-gated debounce commits (F6) and `ItemKind::Files` exclusion (F5).
4. **P3 (Later / Separate Product Decision):** Evaluate Linux parity for deferred features (`README.md:15,23` — Shell History Curation and File Clipboard on Linux) only after live Linux desktop validation is established.

## Open Questions
1. Should `Save as new entry` in Workbench automatically copy the saved item's annotation (`label`/`notes`) from the source item, or start blank to avoid misleading labels after heavy transformations?
2. For `ItemKind::Image` opened in Workbench on Linux (where `platform::supports_image_ocr()` is `false`), should `Open in Workbench` be hidden for image cards on Linux so users do not land on an empty OCR-unsupported view?
3. Should `Cmd/Ctrl+T` work in Minimal Mode as well as Full Mode, temporarily expanding to Full Mode if needed for the two-pane Workbench layout?

---

## Coverage
- **1. Problem Framing**: Reviewed against `docs/FEATURE_TRANSFORM_WORKBENCH.md`, `README.md`, and `src/app/card_menu.rs` (grounded in repo; no telemetry proposed).
- **2. Product Fit**: Reviewed against `AGENTS.md`, `docs/SECURITY_LESSONS.md`, `src/app/mod.rs` (Findings F1, F2, F4).
- **3. Rust Implementation Options**: Reviewed across `src/app/*`, `src/transform/*`, `src/script.rs`, `src/db/mod.rs`, `Cargo.toml` (Options table + Findings F1–F6).
- **4. Cost and Risk**: Reviewed cross-platform parity, zero new deps/FFI, concurrency/repaints, and test plan (Findings F3, F4, F6).
- **5. Rollout Plan**: Reviewed phased rollout (W1–W3 MVP, W4 deferred), zero DB migration, and doc sync (Finding F5).
- **6. Recommendation**: Build recommendation with 4-PR decomposition provided above.
