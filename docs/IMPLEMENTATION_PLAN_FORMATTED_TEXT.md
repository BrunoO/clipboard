# Implementation Plan: Formatted Text Preservation (RTF/HTML)

> **Objective:** Implement [`docs/FEATURE_FORMATTED_TEXT.md`](FEATURE_FORMATTED_TEXT.md): capture RTF/HTML representations alongside plain text, store them as capped opaque BLOBs in the SQLCipher vault, and re-publish them verbatim on copy. Product decisions locked in the spec §2: preserve by default (settings flip available), formats never stored for `Secret`/concealed items, subtle `• Formatted` card badge.
>
> **Constraints carried from the spec:** opaque passthrough only (never parse/render in-app); plain text stays canonical for search/classification/transforms; 2 MiB per-format cap checked before allocation; no new dependencies; no `unsafe` outside `src/platform/macos.rs` and `src/platform/windows/`; Linux Phase-1 behavior unchanged.

---

## Phase 0: Shared Types, Caps, and Validation (no behavior change)

**Files:** `src/platform/clipboard_ops.rs`, `src/monitor.rs`

1. **Snapshot type (`src/platform/clipboard_ops.rs`):**
   - Add `ClipboardFormats { rtf: Option<Vec<u8>>, html: Option<Vec<u8>> }` (derive `Debug, Clone, Default`; never log contents, sizes only).
   - Change `ClipboardTextRead::Text(String)` — or add a sibling — to carry formats: preferred shape is `ClipboardTextRead::Text { text: String, formats: ClipboardFormats }` so text and formats always come from one snapshot. Update the only two app call sites (`src/monitor.rs:325` poll, `src/app/mod.rs:1188` self-capture probe — the probe discards formats).
2. **Caps:** add `pub(crate) const MAX_FORMATTED_BYTES: usize = 2_097_152;` next to `MAX_TEXT_LENGTH` in `src/monitor.rs` (or in `clipboard_ops.rs` if cleaner; one definition, reused by Ditto import in Phase 4).
3. **Pure validation helpers (`clipboard_ops.rs`, unit-testable on every platform):**
   - `validate_rtf(bytes: &[u8]) -> bool` — non-empty, ≤ cap, starts with `{\rtf`.
   - `validate_html(bytes: &[u8]) -> bool` — non-empty, ≤ cap. Verbatim passthrough: do **not** parse or rewrite the `StartHTML` offset header.
   - `sanitize_formats(ClipboardFormats) -> ClipboardFormats` applying both validators (invalid/oversized → `None` for that format only).
4. **Gate:** `cargo fmt --check`, `cargo clippy --all-targets --all-features --locked -- -D warnings`, `cargo test --all-targets --locked` all green; clipboard behavior byte-identical to before (formats always empty at this stage).

---

## Phase 1: Storage — Schema, Insert, Fetch, Badge Data

**Files:** `src/db/mod.rs`, `src/db/tests.rs`

1. **Migration:** add to the existing `ALTER TABLE … ADD COLUMN` list (~L511):
   ```sql
   ALTER TABLE clipboard_history ADD COLUMN content_rtf BLOB;
   ALTER TABLE clipboard_history ADD COLUMN content_html BLOB;
   ```
   (Duplicate-column filtering already handles re-runs; follow `test_schema_migration_adds_*` test pattern.)
2. **Types:** add `FormattedText` struct in `db/mod.rs` (or reuse `platform::ClipboardFormats` — reuse preferred, one type across layers).
3. **Insert:** extend `insert_with_excel_source(content, is_excel, source, formats: Option<&ClipboardFormats>)`. Inside the transaction, after `classify_text_kind`: if kind is `secret`, force formats to `None` (spec §2.2 — authoritative drop, testable). Update the other callers (secret entry, Workbench save, shell-history import, generator) to pass `None`. Include both columns in the `INSERT` statement.
4. **Fetch:** add `Database::formatted_text_for_item(id: i64) -> Option<ClipboardFormats>` (returns `Some` only when at least one blob is non-null). Reuse the poison-recovering `lock_conn`.
5. **Badge flag:** add `has_formatted_text: bool` to `ClipboardItem`; populate in the row mapper with `(content_rtf IS NOT NULL OR content_html IS NOT NULL)` in the SELECT. Update `ClipboardItem` literals in tests (search `ClipboardItem {`).
6. **Tests (`src/db/tests.rs`):**
   - Migration adds both columns to a legacy-schema DB.
   - Insert with formats → `formatted_text_for_item` round-trips bytes verbatim.
   - Insert text that classifies as `secret` with formats → blobs are `NULL`, fetch returns `None`, `has_formatted_text == false`.
   - Promotion: re-inserting identical content with new formats replaces formats on the new row and preserves label/notes/pin.
   - Backup/restore round-trip preserves blobs (follow existing backup test pattern).
7. **Gate:** full verification trio green. No user-visible change yet (formats always `NULL`).

---

## Phase 2: Platform Capture (Windows + macOS; Linux stub)

**Files:** `src/platform/windows/clipboard.rs`, `src/platform/macos.rs`, `src/platform/clipboard_ops.rs`, `src/monitor.rs`

1. **Windows read (`read_cf_unicodetext_while_open`, ~L150):**
   - Cache registered format IDs in `static OnceLock<(u32, u32)>` via `RegisterClipboardFormatW("Rich Text Format" / "HTML Format")` (call once; IDs are process-global).
   - While the clipboard is open for the text read: for each format, `IsClipboardFormatAvailable` → `GetClipboardData` → `GlobalSize` checked against `MAX_FORMATTED_BYTES` **before** `GlobalLock` (mirror the oversized-`CF_UNICODETEXT` guard at ~L167) → copy out → `GlobalUnlock`.
   - Failures are per-format graceful: text capture must not regress to `Occupied` because a format read hiccuped. Only the existing text-read failure modes keep current semantics.
2. **macOS read (`src/platform/macos.rs`):**
   - Add `read_clipboard_formats() -> ClipboardFormats` reading `public.rtf` / `public.html` (`NSPasteboardTypeRTF`/`NSPasteboardTypeHTML`) from the general pasteboard via `dataForType:`; check `NSData.length` ≤ cap before copying to `Vec<u8>`. Follow existing autoreleasepool discipline in this file.
   - Snapshot consistency: capture `clipboard_change_token()` before and after reading text+formats in `clipboard_ops.rs`; if the token moved, drop formats (keep text, matching today's best-effort race posture).
3. **Non-Windows wiring (`clipboard_ops.rs::read_clipboard_text`):** after arboard `get_text()` succeeds, call the macOS backend formats read under `#[cfg(target_os = "macos")]`; Linux/other targets return `ClipboardFormats::default()`.
4. **Monitor wiring (`monitor.rs::poll_clipboard_text`):** destructure the new snapshot; pass `sanitize_formats(formats)` into `insert_with_excel_source`. Consecutive-duplicate early-return path unchanged (formats not refreshed — accepted v1 limitation, spec §4). Log sizes only (existing metadata-only style).
5. **Gate:** trio green on macOS; Windows job in CI green (`cargo check`/clippy for `x86_64-pc-windows-msvc` target as configured). Manual: copy styled text in a browser → row in DB has non-null blobs (verify via existing debug tooling/tests, not by logging contents).

---

## Phase 3: Platform Publish + App Wiring + Settings + Badge UI

**Files:** `src/platform/clipboard_ops.rs`, `src/platform/windows/clipboard.rs`, `src/platform/macos.rs`, `src/app/mod.rs`, `src/app/card_view/header.rs`, `src/settings.rs`, `src/i18n.rs`, `locales/en.json`, `locales/fr.json`, `src/app/settings_view/behavior.rs`

1. **Windows publish (`windows/clipboard.rs`):** extract the alloc-populate sequence from `write_clipboard_text` (~L257) into a helper `alloc_clipboard_bytes(&[u8]) -> Result<HANDLE-ish, String>` (GMEM_MOVEABLE, ownership rules documented in SAFETY comments). Add `write_clipboard_text_formatted(text, rtf, html)`: allocate all payloads **before** opening the clipboard (existing lock-minimization pattern), `EmptyClipboard`, then `SetClipboardData` for `CF_UNICODETEXT` + each present format; on any failure, close, free un-transferred allocations, and fall back to a plain-only rewrite before returning the error.
2. **macOS publish (`macos.rs`):** `clearContents`, build one `NSPasteboardItem` declaring `public.utf8-plain-text` (+ `public.rtf`/`public.html` when present), `setData` per type, publish. Respect main-thread/autoreleasepool guards already used for pasteboard writes.
3. **OS-agnostic entry (`clipboard_ops.rs`):** `write_clipboard_text_formatted` dispatching like `write_clipboard_text` (Windows backend; macOS backend; Linux/other → plain via arboard), calling `record_self_clipboard_write()` on success.
4. **Copy-path wiring (`src/app/mod.rs`):**
   - Add `copy_item_text_with_formats(&mut self, item: &ClipboardItem, dismiss: bool, ctx)` next to `copy_text_with_options`: fetch `db.formatted_text_for_item(item.id)` only when `settings.preserve_formatting && item.kind != ItemKind::Secret && item.has_formatted_text`; publish formatted or plain accordingly; identical toast/dismiss/failure handling to `copy_text_with_options`.
   - Route the item-known copy sites through it: `copy_filtered_item` (History `Enter`/`⌘1–9`), card primary copy action construction (`item_copy_action` in `card_view`), and Quick Look's copy. Leave `CopyRaw`, transforms, colors, secrets, and `ItemAction::CopyText(String)` payloads on the plain path.
5. **Setting (`src/settings.rs` + behavior UI):**
   - `#[serde(default = "default_preserve_formatting")] pub(crate) preserve_formatting: bool` with `fn default_preserve_formatting() -> bool { true }`, field in `AppSettings`, value in `Default::default()`, legacy-settings test (missing key → `true`).
   - Toggle row in `render_behavior_settings_group` (`src/app/settings_view/behavior.rs`) via existing toggle-row helpers; persist through `persist_settings()`.
   - Add `"preserve_formatting_label"` (+ description if the row pattern needs one) to `SettingsStrings` (`src/i18n.rs` ~L452) and both locale files. The persisted key is a machine identifier — never localized.
6. **Badge (`src/app/card_view/header.rs`):** add `• Formatted` segment beside `render_hidden_chars_badge`/`render_identical_badge` (~L58/L85) in the meta-line renderer (~L138), gated on `item.has_formatted_text`, Full Mode only. New localized segment string in `CardStrings`. Keep segments short — quick-filter/meta layout tests must stay green in en + fr at all zooms.
7. **Gate:** trio green; new unit tests for `copy_item_text_with_formats` selection logic (setting off / secret kind / no formats → plain path; on + formats → formatted call) using the existing app-test seams.

---

## Phase 4: Global Paths (separate PR, after Phase 1–3 ship)

**Files:** `src/platform/paste.rs`, `src/app/mod.rs`, `src/platform/windows/drag.rs`, `src/ditto_import.rs`

1. **PasteNext payload:** extend `PasteNextPayload::Text` with `rtf: Option<Vec<u8>>, html: Option<Vec<u8>>`; add a constructor/guard so `conceal: true` always carries `None` formats (enforce in `build_quick_transform_payload` and the history PasteNext builder — audit all construction sites). Paste thread writes via `write_clipboard_text_formatted`; Quick Transform payloads pass `None` (transformed output is plain by definition).
2. **Drag-out:** include RTF/HTML `FormatSpec`s (Windows `drag.rs`; macOS drag pasteboard types) when the dragged item has formats.
3. **Ditto import:** during import, inspect Ditto format metadata (`load_clip_format_metadata`, `decode_format_blob` in `src/ditto_import.rs`) for `"Rich Text Format"`/`"HTML Format"` blobs; validate with the Phase-0 helpers and store via the extended insert path. Update the README Ditto limitations and `docs/FEATURE_DITTO_IMPORT.md` accordingly. (Verify actual Ditto format names from a sample DB at implementation time — do not guess.)
4. **Gate:** trio green + PasteNext/Form-Mode regression tests (existing `paste_stack` tests) green; manual Paste Next into Word (formatted) and terminal (plain).

---

## Phase 5: Documentation, Manual Platform Matrix, Verification

**Files:** `docs/QUICK_START.md`, `docs/locales/fr/QUICK_START.md`, `README.md`, `CHANGELOG.md`

1. **Starter cards:** one line in Quick Start (en + fr): formatted clips paste with formatting; `Shift+Enter` always plain. No keyboard-shortcut changes → shortcuts card untouched.
2. **README:** update the Ditto-import limitation (RTF/HTML ignored → imported when present, Phase 4), Known Limitations if any remain, and a bullet under Built-In Developer Utilities / clipboard fidelity.
3. **Manual matrix (macOS + Windows, both themes):** browser→Word bold/link/table round-trip; Word→LibreOffice RTF; terminal/IDE paste is plain; Excel TSV still reconstructs grids; `preserve_formatting` off = pre-feature behavior; password-manager concealed copy unchanged; oversized-format source (huge web page copy) still captures plain text; RDP session clipboard readable on Windows.
4. **UI checks per repo rules:** badge/meta line at zoom 90%/100%/150%, en + fr, narrow window widths (no overlap/shift), Minimal Mode rows unchanged.
5. **Final gate:**
   ```bash
   cargo fmt -- --check
   cargo clippy --all-targets --all-features -- -D warnings
   cargo test --all-targets
   ```
   Windows FFI cannot run on the macOS host — require green Windows CI plus the manual Windows matrix above before release.

---

## Risks and Open Questions

- **Clipboard lock duration (Windows):** reading three formats while holding the clipboard open lengthens the lock; allocations happen before open for *writes*, but reads necessarily interleave. Mitigation: caps bound the copy; keep format reads after the text read and skip formats entirely when the plain text is oversized/whitespace (already early-return paths).
- **Delayed rendering (RDP/`mstsc.exe`):** providers may render RTF/HTML lazily or not at all; treat missing formats as normal (text `Occupied` retry semantics unchanged), never block capture on them.
- **Storage pressure:** 2 MiB × 2 blobs per item against the 25 MB minimum default budget can evict plain history faster. Accepted for v1 (budget counts DB bytes honestly); revisit cap only with evidence of churn.
- **Dedupe semantics:** identical plain text with different formatting is still one item (new formats win on promotion). Richer per-format identity is out of scope.
- **macOS type availability:** some sources publish HTML without RTF (or vice versa); both are independently optional everywhere in this design.
