# Formatted Text Preservation (RTF/HTML) — Specification

> **Status:** Phases 1–2 implemented (2026-12-20) — capture, opaque storage, formatted publish on window copies, `preserve_formatting` setting, and the `Formatted` badge on macOS & Windows; plus Paste Next/Form Mode formats (concealed payloads always drop formats), drag-out RTF/HTML formats, and Ditto-import RTF/HTML blobs. Linux remains plain-text. Phase 3 (Linux targets, optional Quick Look rich preview) is not yet implemented. See [`IMPLEMENTATION_PLAN_FORMATTED_TEXT.md`](IMPLEMENTATION_PLAN_FORMATTED_TEXT.md).
> **Related:** [`SECURITY_LESSONS.md`](SECURITY_LESSONS.md), [`MULTIPLATFORM_LESSONS.md`](MULTIPLATFORM_LESSONS.md), [`CONCURRENCY_AND_PERF_LESSONS.md`](CONCURRENCY_AND_PERF_LESSONS.md), [`FEATURE_FILE_CLIPBOARD.md`](FEATURE_FILE_CLIPBOARD.md), [`FEATURE_DITTO_IMPORT.md`](FEATURE_DITTO_IMPORT.md)

## 1. Problem and Goal

CipherClipboard captures only the plain-text representation of a copied item (Windows `CF_UNICODETEXT`, macOS `public.utf8-plain-text`). Copying a styled heading, hyperlink, or table from a browser, Word, or email client and pasting it later from history yields bare, unstyled text, because the RTF and HTML representations the source app placed on the clipboard are discarded.

**Goal:** capture the RTF and HTML representations alongside plain text, store them opaquely in the encrypted vault, and re-publish them verbatim on copy so the receiving app can reproduce the original formatting. Plain text remains the canonical representation for search, classification, transforms, previews, and secret detection.

**Core principle — opaque passthrough:** format payloads are never parsed, rendered, normalized, or searched in-app. They are size-capped, sanity-checked at capture, stored as BLOBs, and written back byte-for-byte. This adds no parser attack surface and no new crate dependencies.

## 2. Product Decisions (locked 2026-12-20)

Research basis: Ditto, Maccy, Raycast Clipboard History, CopyQ, and Windows Win+V all preserve formats by default and offer plain text as the deliberate alternative; password managers mark copies concealed and managers exclude them by default.

1. **Preserve by default (ON), with a settings flip.**
   New setting `preserve_formatting` (default `true`, Settings → General → Behavior). When on, a normal copy of an item that has stored formats publishes plain + RTF + HTML atomically; the receiving app picks what it accepts (terminals/editors get plain automatically). When off, behavior is byte-identical to today (plain text only). **Copy Raw (`Shift+Enter`) is always plain-only** regardless of the setting — it remains the escape hatch.
2. **Secrets never carry formats.**
   Formats are never captured/stored for items classified `Secret`, and never read from concealed sources. The drop happens authoritatively in `Database::insert_with_excel_source` (where classification already runs), so formats for a secret-classified item are discarded in the same transaction and never persisted. Revealed-secret copies continue down the existing plain secret path (concealed marking + auto-clear) — Phase 1 publishes no formats for `Secret` kind even when revealed.
3. **Show a subtle `• Formatted` meta segment on cards** that have stored formats, alongside the existing `• ✓ Identical` / `• ⚠ N hidden` / `• via <app>` segments. In Minimal Mode's collapsed rows the segment is omitted, consistent with other meta segments. It signals that paste fidelity is available without rendering anything.

## 3. User Experience

### Capture

- Copying styled text in any app (browser, Word, LibreOffice, email) creates a normal history item; if the source offered RTF/HTML and they pass validation (§6), they are stored with it. Nothing is visible to the user at capture time.
- Copying plain text (terminals, editors, IDEs) creates items with no formats and no badge — unchanged behavior.
- Oversized or malformed format payloads (§6) are dropped individually; the plain-text item is still captured. A format problem must never reject an otherwise valid text capture.

### Copy / paste

| Action | Behavior |
| --- | --- |
| Normal copy (`Enter`, card copy button, Quick Look copy) | If `preserve_formatting` is on and the item has formats: publish plain + stored RTF + stored HTML in one clipboard transaction. Otherwise plain only (today's behavior). |
| Copy Raw (`Shift+Enter`) | Plain text only, always. |
| Transforms, color copies, generated passwords | Plain only — a transformed/new result has no formatted variant. |
| Secret copy (masked or revealed) | Plain only, existing concealed + auto-clear path. |
| Paste Next / Quick Transform (global) | Phase 2 (§9): formats ride along under the same rules; `conceal: true` forbids formats by construction. |

Self-capture suppression is unaffected: re-publishing an item writes the same plain text, so the existing skip-capture/settle-window logic (`platform/clipboard_ops.rs`) applies unchanged.

### Settings

One toggle in **Settings → General → Behavior**: *"Preserve formatting when copying"* (`preserve_formatting`, default on). Turning it off stops publishing formats; already-stored formats are retained (they cost only budget-checked space) and shown via the badge, so re-enabling restores fidelity without re-copying.

## 4. Persistence and Data Model

Flat columns on `clipboard_history`, following the `ocr_text`/`source_app` precedent (`src/db/mod.rs` migration list):

```sql
ALTER TABLE clipboard_history ADD COLUMN content_rtf BLOB;
ALTER TABLE clipboard_history ADD COLUMN content_html BLOB;
```

- **Blobs stay out of `ClipboardItem`.** The list struct is constructed for every row (and its literals appear across tests); dragging up to 2 MiB × 2 per row into windowed rendering would bloat memory and queries. Instead `ClipboardItem` gains only `has_formatted_text: bool`, populated in the row mapper via `(content_rtf IS NOT NULL OR content_html IS NOT NULL)`, for the badge.
- **On-demand fetch:** `Database::formatted_text_for_item(id) -> Option<FormattedText>` where `FormattedText { rtf: Option<Vec<u8>>, html: Option<Vec<u8>> }`, called only at copy/paste time for the specific item.
- **Insert:** `insert_with_excel_source` accepts `Option<&FormattedText>` (callers that produce text internally — secrets, Workbench saves, transforms — pass `None`). Within the insert transaction: classify first; if kind is `secret`, store `NULL` formats regardless of the argument. Duplicate promotion (delete-older + re-insert) attaches the *new* capture's formats to the new row; consecutive duplicates are ignored as today, so their formats are not refreshed in v1.
- **Budget & backup:** blobs live in the SQLCipher file, count toward the existing byte-budget pruning, inherit `PRAGMA secure_delete = ON`, and are preserved by the file-level backup/restore flow with no extra code.
- **Ditto import (Phase 2, implemented):** Ditto `Data` rows named `Rich Text Format` / `HTML Format` are decoded into the new columns for text clips (capped at 2 MiB, validated via `sanitize_formats`); secret-classified imported clips drop formats like live capture.

## 5. Platform Capture

Capture happens in the monitor thread inside the existing text-poll path (`monitor.rs::poll_clipboard_text`), reading formats from the **same clipboard snapshot** as the plain text.

- **Windows** (`src/platform/windows/clipboard.rs`): while the clipboard is open for the existing `CF_UNICODETEXT` read, also check the registered formats `"Rich Text Format"` and `"HTML Format"` (IDs from `RegisterClipboardFormatW`, cached in a `OnceLock`). For each available format: check `GlobalSize()` against the cap *before* locking (same pattern as the oversized-`CF_UNICODETEXT` guard), copy bytes out under the existing lock discipline, then validate (§6). Transient failures keep today's `Occupied` retry semantics for the text read; format read failures degrade to "no formats", never to capture failure.
- **macOS** (`src/platform/macos.rs`): from the same `NSPasteboardItem` used for the string read, read `dataForType:` for `public.rtf` and `public.html`; check `NSData.length` against the cap before copying into a `Vec<u8>`. All FFI stays in this file under existing `unsafe` discipline.
- **Linux:** Phase 1 returns no formats (arboard is text-only; X11/Wayland target negotiation is separate work, deferred like file-clipboard capture). Capture logic must not depend on formats being present.

## 6. Validation and Caps (security invariants)

- **Caps:** `MAX_FORMATTED_BYTES = 2_097_152` (2 MiB) per format, checked **before allocation/read** on every platform. (Plain text cap remains 500 KB — `monitor.rs::MAX_TEXT_LENGTH`.) Caps live beside `MAX_TEXT_LENGTH` in `monitor.rs` or `platform/clipboard_ops.rs`, one definition shared by capture and Ditto import.
- **RTF sanity:** payload must start with `{\rtf`. Anything else is dropped.
- **HTML sanity:** payload is stored **verbatim, including the Windows `StartHTML` offset header**. Because the blob is re-published unchanged, the header's byte offsets stay valid — no regeneration. On macOS the `public.html` data is published as captured. Malformed/absent payloads are dropped; no offset surgery is attempted.
- **No parsing, no rendering:** previews, search, and classification continue to use plain text exclusively. Stored markup is never shown in egui, so no sanitizer is needed in v1 (see §9, Phase 3 note).
- **Logging:** byte sizes and format availability may be logged (existing metadata-only diagnostics pattern); contents never.
- **Concealed sources:** clipboard data that hits the existing concealed/skip-capture paths never reaches format reads.

## 7. Platform Publish (paste-back)

New OS-agnostic entry in `src/platform/clipboard_ops.rs` beside `write_clipboard_text`:

```rust
pub(crate) fn write_clipboard_text_formatted(
    clipboard: &mut arboard::Clipboard,
    text: &str,
    rtf: Option<&[u8]>,
    html: Option<&[u8]>,
) -> Result<(), String>
```

- **Windows backend:** `EmptyClipboard`, then `SetClipboardData` for `CF_UNICODETEXT`, the RTF format, and the HTML format (GMEM_MOVEABLE allocations; clipboard owns memory after successful `SetClipboardData`, per existing image-write discipline). If any publish step fails, close and retry plain-only so the clipboard is never left holding formats without their plain counterpart, and surface the existing failure toast on final failure.
- **macOS backend:** one `NSPasteboardItem` declaring `public.utf8-plain-text` plus `public.rtf`/`public.html` as available, `setData` for each, published atomically after `clearContents` (existing autoreleasepool + main-thread discipline).
- **Linux backend:** plain text via arboard; format arguments ignored in Phase 1.
- On success, `record_self_clipboard_write()` runs exactly as for today's text writes.

App-layer wiring: the copy paths that know the item (History `Enter` copy, card primary copy, Quick Look copy) fetch formats via `formatted_text_for_item` when `preserve_formatting` is on, the item is not `Secret`, and `has_formatted_text` is set; all other copy paths keep calling `write_clipboard_text` unchanged. `ItemAction::CopyText(String)` payloads (transforms, colors) are untouched.

## 8. Privacy and Safety

- Formatted payloads can carry content invisible in plain text (link targets, hidden text, HTML comments). They receive the same protection tier as the item itself: encrypted at rest, governed by the same storage budget, dropped for `Secret` kind at insert (§2.2), and excluded from export surfaces that already exclude content.
- Publishing formats on copy is user-initiated (the user chose to copy that item); the paste target then parses the payload exactly as it would have from the original copy. CipherClipboard itself never interprets the bytes.
- Oversized/malformed payloads degrade to plain capture — availability of the core feature never depends on format validity.
- No new dependencies (`windows` crate for `RegisterClipboardFormatW`/`SetClipboardData` formats already in the tree; `objc2-app-kit` pasteboard types already used), no schema beyond two nullable columns, no network, no `unsafe` outside `src/platform/macos.rs` and `src/platform/windows/`.

## 9. Phasing

- **Phase 1 — capture, store, publish (implemented):** migration + caps/validation, Windows/macOS capture in the monitor, `formatted_text_for_item`, atomic formatted publish on window copies, `preserve_formatting` setting, `• Formatted` badge, i18n (§10). Linux: plain capture/copy unchanged.
- **Phase 2 — global paths (implemented):** `PasteNextPayload::Text` carries stored `formats` (dropped by construction/executor when `conceal: true`), outbound drag advertises RTF/HTML formats on macOS & Windows, Ditto import reads `Rich Text Format` / `HTML Format` blobs (validated/capped, dropped for secret-classified clips).
- **Phase 3 — deferred:** Linux X11/Wayland format targets; optional Quick Look rich preview (sanitized HTML subset, cached, single-item only — explicitly **not** card rendering; see §11).

## 10. Localization and Starter Cards

- New i18n keys in `src/i18n.rs` + `locales/en.json` + `locales/fr.json` (parity-tested): behavior setting label/description, card meta `formatted` segment. Badge/settings strings must be short enough to keep quick-filter tabs and meta lines within existing layout tests.
- `docs/QUICK_START.md` gains one line under copying (formatted paste preserved; `Shift+Enter` always plain); mirror in `docs/locales/fr/QUICK_START.md`. Keyboard shortcuts card unchanged (`Shift+Enter` semantics already documented).

## 11. Explicit Non-Goals

- **No rendering of RTF/HTML in cards or Quick Look in Phase 1–2.** egui has no HTML/RTF renderer; a sanitized subset renderer is a separate feature with its own parser/security review. Cards keep plain previews (recognition needs words, not styling) and gain only the badge.
- No parsing/normalizing/regenerating of format payloads (offsets, encodings) — verbatim passthrough only.
- No formats on transforms, Workbench output, generated passwords, or secret copies.
- No Linux format capture in Phase 1; no per-format user editing UI.

## 12. Acceptance Criteria

1. Copy styled text from a browser/Word on Windows and macOS → history item shows `• Formatted`; normal copy + paste into a rich editor reproduces bold/links/tables; paste into a terminal/code editor yields plain text.
2. With `preserve_formatting` off, copies publish only `CF_UNICODETEXT`/`public.utf8-plain-text` (byte-identical to pre-feature behavior); `Shift+Enter` is plain-only in both modes.
3. An item classified `Secret` never has `content_rtf`/`content_html` persisted, even when the source clipboard offered formats; concealed-source copies are unaffected by this feature.
4. A format payload over 2 MiB is dropped with the plain item still captured; malformed RTF (no `{\rtf` prefix) is dropped; HTML round-trips verbatim including its header.
5. Re-copying identical plain text with different formatting promotes the item and stores the new formats; promotion preserves label/notes/pin as today.
6. Backup → restore preserves formats and badge state; storage-budget pruning accounts for blob bytes.
7. Linux builds capture and copy plain text exactly as before (formats APIs are no-ops).
8. No clipboard contents or format payloads appear in logs (sizes/availability only).

## 13. Test Plan

- **Unit:** migration adds both columns to a legacy DB; insert/fetch round-trip; `secret` classification drops formats in-tx; cap and `{\rtf` validation reject/accept fixtures; CF_HTML verbatim passthrough (offsets unchanged); promotion attaches new formats; `has_formatted_text` mapping; settings default/`preserve_formatting` persistence.
- **Platform (manual, macOS + Windows):** browser→Word→mail→terminal round-trips; LibreOffice RTF paste; Excel TSV still reconstructs grids; password-manager concealed copy unchanged; RDP clipboard still readable (existing HWND write path).
- **Regression gates:**
  ```bash
  cargo fmt -- --check
  cargo clippy --all-targets --all-features --locked -- -D warnings
  cargo test --all-targets --locked
  ```
  Note: Windows format FFI cannot be exercised from a macOS host — CI's Windows job plus manual verification on Windows are required before release.

## 14. Repository Fit and References

- Capture: `src/monitor.rs::poll_clipboard_text`, `src/platform/clipboard_ops.rs`, `src/platform/windows/clipboard.rs`, `src/platform/macos.rs`
- Storage: `src/db/mod.rs` (migration list ~L511, `insert_with_excel_source`, `ClipboardItem`)
- Publish: `src/app/mod.rs` copy paths, `src/platform/paste.rs::PasteNextPayload` (Phase 2)
- Precedents: flat derived columns (`ocr_text`, `source_app`), blob-outside-list-struct (`image_data`), Linux-deferred platform features (`FEATURE_FILE_CLIPBOARD.md`), metadata-only logging (`log_clipboard_unhandled_diagnostics`)
- Invariants: `docs/SECURITY_LESSONS.md` (caps before allocation, URL validation, `Zeroizing` for secrets), `docs/MULTIPLATFORM_LESSONS.md` (FFI confined to `src/platform/`), `docs/CONCURRENCY_AND_PERF_LESSONS.md` (monitor thread stays bounded; no hidden-window repaint timers)
