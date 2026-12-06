# Feature Document: Background Image Text & QR Indexing for Search

> **Status:** Implemented (2026-12-05)
> **Date:** 2026-12-05
> **Related:** [FEATURE_TEXT_TRANSFORMATIONS.md](FEATURE_TEXT_TRANSFORMATIONS.md), [SECURITY_LESSONS.md](SECURITY_LESSONS.md), [CONCURRENCY_AND_PERF_LESSONS.md](CONCURRENCY_AND_PERF_LESSONS.md)
>
> **Decisions locked in this design:**
> - OCR indexing defaults **ON** on supported platforms (macOS / Windows).
> - QR payloads are stored **structurally** (JSON) so the existing Open/Copy UI can read them without rescanning.
> - The periodic backfill is **newest-N by default** (N = 2,000) with an explicit "index all images" opt-in.
> - OCR text that matches `crate::secret::is_likely_secret` gets a **warning badge** and a settings disclosure; it is not auto-classified as `Secret` in v1.
>
> This document supersedes the earlier “QR results stay in memory only” MVP rule for the explicit **Scan QR** action. The explicit action is already shipped; this document describes turning image analysis into a silent, searchable background index.
>
> **Implementation status (2026-12-05):** Phase 1 landed in commit `cf583a8`; Phases 2–4 are implemented on top of it. The `clipboard-image-indexer` thread performs its own candidate query, decoding, and write, with per-engine settled bits, partial-failure retry, a 4 KiB per-row cap, a 32 MiB vault budget, newest-2,000 backfill, and a shutdown flag. Settings expose QR/OCR/index-all toggles plus a confirmed **Clear image index**; image cards show persisted QR payloads and a searchable-text badge, and the context menu offers **Re-index image** / **Forget extracted text**. Deviations from the design below: the worker owns its result/wake channels instead of storing them on `AppServices`, and the optional “Show extracted text” popover and OS low-priority helper are not implemented.

---

## 1. Problem Statement

Today an image entry is searchable only by its synthetic content string and annotations:

```text
content = "[Image 1920x1080]"
```

Users cannot find a screenshot by the text inside it (an error message, a ticket ID, a table cell) or by the URL inside a QR code. The explicit **Scan QR** / **Extract Text** actions prove the decoders work, but they are foreground, per-image, and their results are not attached to the entry.

**Goal:** a low-priority background process that analyses stored images and attaches derived text to the entry so the existing history search finds images by their contents — silently, without blocking clipboard capture or the UI.

**Non-goals (v1):**

- No separate OS process (the worker needs the SQLCipher key and in-process state; IPC would duplicate key handling).
- No full-text SQL index (FTS5). Search is already an in-memory substring scan over at most 25k rows.
- No automatic opening of URLs found in images.
- No changes to secret or file search privacy rules.
- No automatic re-classification of an image as `ItemKind::Secret` based on OCR text.

---

## 2. How Search Works Today

| Area | Current behaviour | Anchor |
| :--- | :--- | :--- |
| Item model | `ClipboardItem { id, kind, content, width, height, ... }` | `src/db/mod.rs` (`ClipboardItem`) |
| Image content | `insert_image` stores `content = "[Image {w}x{h}]"` | `src/db/mod.rs` (`insert_image`) |
| Row loading | Up to `MAX_LOADED_HISTORY_ROWS = 25_000` rows loaded into RAM | `src/app/mod.rs` |
| Primary search | `compute_filtered_indices` → `item_matches_search_query`, a case-insensitive substring match over `content`, `label`, `notes`, and file basenames | `src/app/mod.rs` |
| SQL search path | `fetch_raw_recent_rows(limit, filter)` supports a `LIKE` filter and special-cases `secret` (label/notes only) and `files`; the app currently calls `get_recent(..., None)` | `src/db/mod.rs`, `src/app/mod.rs` |
| Incremental refresh | `get_since_id` selects a fixed column list and prepends new rows | `src/db/mod.rs`, `src/app/mod.rs` |
| OCR engines | macOS Vision and Windows WinRT; `platform::supports_image_ocr()` gates the UI | `src/platform/mod.rs` |
| QR engine | Pure-Rust `rqrr` via `decode_qr_codes_from_png`, cross-platform | `src/media.rs` |
| Storage | SQLCipher + WAL + `secure_delete = ON` | `src/db/mod.rs` |
| Prune accounting | Counts `content` UTF-8 bytes + `image_data` bytes only | `src/db/mod.rs` (`prune_in_tx`) |
| Image dedupe | Deletes the older identical row and inserts a new one, carrying `label` / `notes` / `is_pinned` | `src/db/mod.rs` (`insert_image`, `existing_image_metadata`) |
| Migrations | `ALTER TABLE ... ADD COLUMN` with duplicate-column suppression (no `user_version`) | `src/db/mod.rs` (`Database::open`) |
| Settings | Flat JSON `AppSettings` | `src/settings.rs` |

**Two consequences that shape the design:**

1. Because the primary search is in-memory, derived text must live on `ClipboardItem` and be included in `item_matches_search_query`. The DB `LIKE` path is secondary but must be kept consistent for tests and any future SQL-driven search.
2. The SQL `files` branch in `fetch_raw_recent_rows` is currently `CASE WHEN kind = 'files' THEN 1` (it matches every files row); only the in-memory path filters by file basename. The SQL path is not a parity oracle for files, and this design does not claim that it is.

---

## 3. Data Model

### 3.1 Recommendation: flat columns on `clipboard_history`

```sql
ALTER TABLE clipboard_history ADD COLUMN ocr_text TEXT;
ALTER TABLE clipboard_history ADD COLUMN qr_payloads TEXT;
ALTER TABLE clipboard_history ADD COLUMN index_state INTEGER NOT NULL DEFAULT 0;
ALTER TABLE clipboard_history ADD COLUMN index_version INTEGER NOT NULL DEFAULT 0;
ALTER TABLE clipboard_history ADD COLUMN index_failures INTEGER NOT NULL DEFAULT 0;
ALTER TABLE clipboard_history ADD COLUMN indexed_at TEXT;

CREATE INDEX IF NOT EXISTS idx_clipboard_history_image_index
    ON clipboard_history(index_version, id DESC)
    WHERE kind = 'image';
```

| Column | Type | Meaning |
| :--- | :--- | :--- |
| `ocr_text` | `TEXT NULL` | Normalized, whitespace-collapsed OCR text. Used only for search and behind an explicit “Show extracted text” action; never rendered inline by default. `NULL` until OCR completes or is known unavailable. |
| `qr_payloads` | `TEXT NULL` | JSON array of decoded QR strings (`["https://...","Hello"]`). Structural storage so the card can offer Open/Copy without rescanning. |
| `index_state` | `INTEGER` | Bitmask: `QR_SETTLED = 1`, `OCR_SETTLED = 2`. A bit means “this engine was attempted for the current `index_version`”. Non-image rows stay `0` and are filtered out by `kind = 'image'`. |
| `index_version` | `INTEGER` | Pipeline version. Bump when the decoder/OCR pipeline changes so all rows are reconsidered. `0` on existing rows means “never indexed”. |
| `index_failures` | `INTEGER` | Consecutive analysis failures. Used for bounded retries/backoff; reset to `0` on success or an explicit re-index. |
| `indexed_at` | `TEXT NULL` | Timestamp of the last completed attempt (diagnostics and backoff). |

**Why a bitmask instead of a single status:** a single `index_status` cannot represent “QR done, OCR not yet attempted”, which is exactly the state that appears when OCR indexing is enabled later. Independent settled bits let the candidate query ask only for the engines that are currently enabled, without a version bump or a mass reset.

**Why flat columns instead of a side table:** the read path (`fetch_raw_recent_rows`, `get_since_id`, `classify_raw_rows`) already loads a fixed column list for every refresh. Adding columns avoids a JOIN on every refresh across up to 25k rows, and derived data is naturally deleted/pruned with the row. Revisit a side table if more independent metadata sources appear.

### 3.2 Text normalization and the combined bound

The two payloads are stored separately (no duplicated combined blob) but share **one per-row budget**:

- `MAX_DERIVED_BYTES_PER_ROW = 4 * 1024` (4 KiB) covers `ocr_text` **and** the serialized `qr_payloads` together.
- Allocate the QR JSON first (it is tiny), then give the remainder to OCR text.
- OCR: collapse runs of whitespace/newlines to single spaces, trim, cut on a UTF-8 char boundary.
- QR: decode payloads; keep them as distinct JSON strings. `decode_qr_codes_from_png` already caps the number of grids at the private `MAX_QR_CODES_PER_IMAGE = 8`, so the worker does not re-cap. If the serialized array would exceed the budget, drop the oldest payloads and re-serialize rather than truncating mid-string (never produce invalid JSON).
- No URL-normalized duplicate is appended to OCR text; search matches the QR payload strings directly.

Rationale for 4 KiB: at the 25k loaded-row ceiling, 16 KiB per row would reserve roughly 400 MB of extra `ClipboardItem` heap. 4 KiB keeps the worst case near 100 MB even if every loaded row is an indexed image, and typical screenshots use far less.

### 3.3 State constants (Rust)

```rust
const INDEX_STATE_QR_SETTLED: i64 = 1 << 0;
const INDEX_STATE_OCR_SETTLED: i64 = 1 << 1;
const IMAGE_INDEX_VERSION: i64 = 1;
const MAX_INDEX_FAILURES: i64 = 3;
const MAX_DERIVED_BYTES_PER_ROW: usize = 4 * 1024;
const DEFAULT_BACKFILL_LIMIT: u32 = 2_000;
```

A row is “fully settled” when both enabled engines have their bit set (or are disabled). “Partial” is not a stored status; it is derived at read time from `(index_state & required_bits) == required_bits` plus which payloads are non-empty.

---

## 4. Background Worker

### 4.1 Why a dedicated worker

Do **not** reuse `OcrWorker` or `QrWorker`:

- They are foreground, user-triggered workers with small bounded queues (`try_send`) and user-visible toasts.
- Background jobs would starve explicit actions and produce noisy “Scanning…” / “Found N QR codes” toasts.
- Explicit jobs have destinations (clipboard/workbench); background jobs write to the DB.

Instead add a dedicated `ImageIndexWorker` that is silent, self-querying, and throttled.

### 4.2 Structure and placement

Match the existing split:

- Channels live on `AppServices` (`src/app/mod.rs`): add `image_index_rx: Receiver<IndexResultMsg>` and `image_index_wake_tx: crossbeam_channel::Sender<()>`.
- The worker itself lives on `ClipboardApp` as `image_index_worker: Option<ImageIndexWorker>`, alongside `ocr_worker` / `qr_worker`.
- Construction in `src/main.rs` wires the channels into `AppServices`.

```rust
struct ImageIndexWorker {
    wake_rx: crossbeam_channel::Receiver<()>, // bounded(1), coalesced
    handle: std::thread::JoinHandle<()>,
}

enum IndexResultMsg {
    Updated {
        id: i64,
        ocr_text: Option<String>,
        qr_payloads: Vec<String>,
        state: i64,
    },
    Failed { id: i64 },
}
```

- Thread name: `clipboard-image-indexer`.
- The worker owns a `Database` clone, the result `Sender<IndexResultMsg>`, and an `egui::Context`, so it does its own candidate query + PNG read + result write. The UI thread never loads images or runs decoders for indexing.
- Wake channel is `crossbeam_channel::bounded(1)` so repeated `try_send` calls coalesce into one pending wake (matches the repo’s coalesced-wakeup guidance in `docs/CONCURRENCY_AND_PERF_LESSONS.md`).
- `shutdown()` drops the wake sender and joins the thread, exactly like `OcrWorker` / `QrWorker`. Wire it into `shutdown_resources()`.
- The result message carries the derived values, so `handle_index_results` does not need an extra DB round-trip. A single-row `get_item(id)` helper is added anyway (see §5.5) for the explicit re-index/forget paths and future use.

### 4.3 Processing loop

```text
loop {
    wait for wake (with timeout)
    loop {
        id = db.next_image_to_index(version, qr_enabled, ocr_enabled, backfill_limit)?
        if id is None { break }
        png = db.get_image_data(id)?
        match analyze(png, config) {
            Ok(result) => {
                if db.set_image_index(id, &result, version).is_err() {
                    // transient DB failure: leave the row pending, back off, retry later
                    sleep(FAILURE_BACKOFF);
                    break;
                }
                result_tx.send(Updated { .. })
            }
            Err(_) => {
                // analysis failure: count it, leave the engine bit unset
                let _ = db.record_index_failure(id);
                result_tx.send(Failed { id })
            }
        }
        ctx.request_repaint();
        sleep(INTER_ITEM_DELAY);         // low-priority throttle
        if batch_budget exhausted { break }
    }
}
```

- `next_image_to_index` orders newest-first and only returns rows that still need work:
  ```sql
  SELECT id FROM clipboard_history
  WHERE kind = 'image'
    AND index_failures < ?4
    AND (
      index_version < ?1
      OR (?2 = 1 AND (index_state & 1) = 0)   -- QR enabled and not settled
      OR (?3 = 1 AND (index_state & 2) = 0)   -- OCR enabled and not settled
    )
    AND (?5 = 0 OR id >= (
      SELECT id FROM clipboard_history
      WHERE kind = 'image' ORDER BY id DESC LIMIT 1 OFFSET ?5
    ))                                       -- newest-N backfill window
  ORDER BY id DESC
  LIMIT 1
  ```
  `?4 = MAX_INDEX_FAILURES`, `?5 = backfill_limit - 1` (or `0` for “index all”).
- `INTER_ITEM_DELAY` ≈ 300–750 ms; `batch_budget` ≈ 8 images per wake. This is the “low priority” mechanism. No OS thread-priority FFI in v1; a future `platform::set_current_thread_low_priority()` helper can be added behind `src/platform/` if needed.
- Skip images above `MAX_INDEX_PIXELS` (e.g., 40 MP, matching `MAX_IMAGE_PIXELS`) or clamp OCR input size. QR decode already goes through the guarded `decode_png` path.
- Never log `ocr_text`, QR payloads, or search text.

### 4.4 Analysis order

1. **QR** (fast, cross-platform): `media::decode_qr_codes_from_png`.
2. **OCR** (expensive, macOS/Windows only): `platform::extract_text_from_png`, only if `supports_image_ocr()` and the setting is enabled.
3. Normalize, apply the shared byte budget, and return the two payloads plus the settled-bit mask.

Engine outcomes:

- Both enabled engines ran (including “found nothing”): set both bits.
- OCR unsupported/disabled: set only the QR bit; the row is settled for the current configuration.
- One engine errored: leave that engine's bit unset so it can retry, but still persist the other engine's result. After `MAX_INDEX_FAILURES`, the candidate query stops selecting the row until a version bump or explicit **Re-index** — this avoids a hot failure loop without flipping a permanent `FAILED` flag for a transient error.

### 4.5 Triggers and backfill

- **Startup/backfill:** after `refresh_items()`, call `db.has_pending_image_index(version, qr_enabled, ocr_enabled, backfill_limit)`. This queries the DB, **not** `self.items`, because `self.items` is capped at 25k and would miss pending rows beyond the load window. Wake once if true; the worker drains at its own pace.
- **New captures:** after `refresh_items_incremental()`, wake the indexer if the new batch contains an image whose state is not settled for the enabled engines. The existing monitor → notify → refresh path is unchanged.
- **Explicit actions:** optional. When a foreground **Scan QR** / **Extract Text** completes for an image, write the same derived data and set the matching bit so the worker skips it.
- **Settings change:**
  - Enabling OCR: no mass reset needed. Rows whose OCR bit is unset are already candidates.
  - Disabling OCR: stop selecting the OCR bit; existing text is kept.
  - “Index all images”: clears the newest-N window (sets the backfill limit to unlimited) and wakes the worker.
  - Toggling a decoder setting that changes output should bump `IMAGE_INDEX_VERSION` if the intent is to regenerate existing text.

### 4.6 Avoiding duplicate work and stale results

- Processing is single-threaded inside the worker, and `index_state` is updated before the next candidate query, so the same row is not picked twice.
- An explicit foreground job running at the same time is rare and harmless; both writes are idempotent per engine bit.
- If a row is deleted while the worker decodes it, `UPDATE ... WHERE id = ?` affects zero rows. The result handler must ignore ids no longer present in `self.items` (same rule as `handle_qr_results`).
- A crash only loses the in-flight item; because the settled bit is written after analysis, the row remains pending and is retried.

---

## 5. Search Integration

### 5.1 `ClipboardItem`

Add two fields (not one):

```rust
pub(crate) ocr_text: Option<String>,
pub(crate) qr_payloads: Vec<String>, // parsed from JSON for search and card UI
```

- `ocr_text` participates in search and the optional “Show extracted text” popover.
- `qr_payloads` participates in search and renders Open/Copy; parse failures yield an empty list (never a hard error).
- Both are redacted from `Debug` (see §8).

### 5.2 Struct literals and `Default`

`ClipboardItem` is constructed in **21** places across 6 files, not just `src/app/mod.rs`:

| File | Literal sites |
| :--- | :--- |
| `src/app/history_view.rs` | 801 |
| `src/app/workbench.rs` | 604, 702, 724 |
| `src/db/mod.rs` | 1262 |
| `src/platform/mod.rs` | 2562 |
| `src/script.rs` | 961, 978, 1029 |
| `src/transform/tests.rs` | 12 sites |

Strategy: derive/implement `Default` for `ClipboardItem` (and `#[default] Text` for `ItemKind`), then update each literal to either set the two new fields explicitly or end with `..Default::default()`. Production paths that build rows from the DB must set them from the selected columns; test helpers can use the default.

The touch map in §13 enumerates every file and line above.

### 5.3 Every read path must select the new columns

Update all places that build `RawRecentRow` / `ClipboardItem`:

- `fetch_raw_recent_rows`
- `get_since_id`
- `classify_raw_rows`
- Any backup/import code that reconstructs rows (exports copy the DB file rather than re-inserting rows; verify before relying on it).

Missing `get_since_id` is a subtle bug: newly captured images would remain unsearchable until a full refresh.

### 5.4 In-memory predicate

```rust
fn item_matches_search_query(item: &ClipboardItem, query_lower: &str) -> bool {
    // label / notes unchanged
    match item.kind {
        ItemKind::Secret => false,
        ItemKind::Files => /* file basenames unchanged */,
        _ => {
            contains_case_insensitive(&item.content, query_lower)
                || item
                    .ocr_text
                    .as_deref()
                    .is_some_and(|text| contains_case_insensitive(text, query_lower))
                || item
                    .qr_payloads
                    .iter()
                    .any(|payload| contains_case_insensitive(payload, query_lower))
        }
    }
}
```

QR payloads are matched from the parsed vector, not from a duplicated combined blob. Secret entries still return `false` before this arm, so derived text can never bypass the secret privacy boundary. (Images are never `ItemKind::Secret`.)

### 5.5 Single-row getter and result handling

Add a DB helper so the UI can update or re-read one row without a full refresh:

```rust
fn get_item(&self, id: i64) -> Result<Option<ClipboardItem>>;
```

`IndexResultMsg` carries the derived values, so the normal path is:

```text
handle_index_results():
  drain image_index_rx
  for each Updated { id, ocr_text, qr_payloads, state }:
    if let Some(item) = self.items.iter_mut().find(|item| item.id == id):
      item.ocr_text = ocr_text
      item.qr_payloads = qr_payloads
  for each Failed { id }:
    if the item is loaded, leave its previous payloads intact
  if search_query is non-empty and anything changed:
    recompute filter_counts + filtered_indices
  request repaint
```

`get_item(id)` is used by **Re-index** / **Forget** actions and as a fallback if a future message variant omits values. Recompute counts only when a result actually changes a loaded item and a search is active, to avoid per-result layout churn.

### 5.6 SQL filter path

In `fetch_raw_recent_rows`, extend the non-secret, non-files branch:

```sql
(content LIKE ?1 ESCAPE '\'
 OR COALESCE(ocr_text, '') LIKE ?1 ESCAPE '\'
 OR COALESCE(qr_payloads, '') LIKE ?1 ESCAPE '\'
 OR COALESCE(label, '') LIKE ?1 ESCAPE '\'
 OR COALESCE(notes, '') LIKE ?1 ESCAPE '\')
```

Notes:

- Matching `qr_payloads` as raw JSON is a best-effort superset (it can match JSON punctuation and escapes), which is acceptable because this path is not the UI's primary search.
- Leave the `secret` branch (label/notes only) untouched.
- Leave the `files` branch untouched. It currently matches every files row; do not assert SQL parity with the in-memory basename filter until that asymmetry is separately fixed.

### 5.7 Prune accounting and derived-byte budget

`prune_in_tx` must count derived bytes, otherwise OCR text can push the vault over budget invisibly:

```sql
COALESCE(LENGTH(CAST(content AS BLOB)), 0)
+ COALESCE(LENGTH(image_data), 0)
+ COALESCE(LENGTH(CAST(ocr_text AS BLOB)), 0)
+ COALESCE(LENGTH(CAST(qr_payloads AS BLOB)), 0)
```

Apply this to both the total and the per-row scan.

**Feedback-loop handling.** Counting derived bytes means indexing grows the vault and can prune older images mid-backfill. Mitigate with:

- A **derived-text budget** (`MAX_DERIVED_VAULT_BYTES`, e.g. 32 MiB). The worker stops claiming new images when the sum of `ocr_text + qr_payloads` exceeds it; it does not prune to make room.
- Newest-first ordering, so the backfill never churns the newest entries first.
- A documented note that per-image text is capped, so the worst case is bounded by 4 KiB × indexed images.

This is an explicit, measured trade-off rather than an unbounded loop.

---

## 6. Dedupe, Migration, and Lifecycle

### 6.1 Image dedupe must carry derived data

`insert_image` deletes an older identical image and inserts a new row. Extend `existing_image_metadata` (or add a dedicated image metadata query) to fetch `ocr_text`, `qr_payloads`, `index_state`, `index_version`, `index_failures`, and `indexed_at`, then carry them into the new row. Otherwise re-copying the same image loses its index and the worker re-processes it.

### 6.2 Migration

Follow the existing `ALTER TABLE` loop in `Database::open`:

- Add the six `ALTER TABLE ... ADD COLUMN` statements.
- Add the partial index in the `execute_batch` block after the ALTERs.
- `index_state INTEGER NOT NULL DEFAULT 0` and `index_version INTEGER NOT NULL DEFAULT 0` make every existing image a candidate automatically, subject to the newest-N window.
- Old binaries ignore unknown columns; downgrade is safe.

### 6.3 Deletion, clear, and backup

- **Delete / Clear All / prune:** derived columns vanish with the row; `secure_delete = ON` already overwrites freed pages.
- **Backup/export:** the exported SQLCipher file includes derived text and QR payloads. Document this in the feature/security notes. If a “metadata-free backup” is ever added, it must explicitly strip these columns.
- **Pinned images:** pinned rows are exempt from prune, so their derived text persists until explicitly forgotten.

---

## 7. UI and Settings

### 7.1 Settings

Add to `AppSettings` (flat JSON, serde defaults preserved for older configs):

```rust
#[serde(default = "default_index_images_qr")]
pub(crate) index_images_qr: bool,          // default true

#[serde(default = "default_index_images_ocr")]
pub(crate) index_images_ocr: bool,         // default true; effective only where supported

#[serde(default = "default_index_all_images")]
pub(crate) index_all_images: bool,         // default false (newest-N backfill)
```

Surface in **Settings → Vault & Security**:

> “Extract text and QR links from clipboard images in the background so you can search them. Extracted text is stored encrypted in the vault and never leaves your device. Screenshots may contain passwords or tokens; extracted text is searchable even if it looks like a secret.”

- On Linux, present OCR as “QR only on this platform” rather than a disabled checkbox.
- Provide **Index all images** (default off) and **Clear image index** (confirmation required). Clear sets `ocr_text = NULL`, `qr_payloads = NULL`, `index_state = 0`, `index_failures = 0`, `indexed_at = NULL` for all images.

### 7.2 Image card

- Subtle single-line badge when derived text is present: shows `🔍 <OCR snippet…>` (collapsed whitespace, capped at ~60 characters and truncated to one line; centered around the match when a search query is active), falling back to `🔍 Searchable text` when only QR payloads are present.
- If `ocr_text` matches `crate::secret::is_likely_secret`, suppress the OCR snippet and show a warning badge (`⚠ Possible secret in extracted text`) instead. This is a disclosure, not a classification: the kind stays `Image` and normal search still works.
- Context menu adds:
  - **Re-index image** (`ItemAction::ReindexImage(id)`) → clear the settled bits, reset `index_failures`, bump/keep the version, and wake the worker.
  - **Forget extracted text** (`ItemAction::ForgetImageText(id)`) → clear derived columns and refresh the item.
- Existing **Scan QR** and **Extract Text** remain foreground actions.
- Optional: a user-initiated **Show extracted text** popover with Copy. Full OCR text is never rendered inline by default, and inline previews are always suppressed when `ocr_looks_secret` is true.

### 7.3 QR Open/Copy

The existing card logic reads `qr_scan_results` from memory. With structural persistence:

- On render, prefer persisted `item.qr_payloads`; fall back to the in-memory explicit scan result if present.
- Keep the explicit **Scan QR** action for rescanning.
- Open still goes through `sanitize_browser_url` and the existing `OpenBrowser` action; Copy uses `CopyText`.
- Never auto-open.

---

## 8. Privacy and Security Invariants

These preserve the rules in `docs/SECURITY_LESSONS.md`, cited per section:

- **In-memory hygiene (§1).** Derived text is sensitive; do not keep extra copies beyond the `ClipboardItem` and the DB. Redact it in `Debug`.
- **Database & deletion (§2).** Store derived text only inside SQLCipher; rely on row deletion + `secure_delete = ON`; no plaintext sidecars or caches that outlive the row.
- **Clipboard privacy (§3).** Derived text never gets written back to the OS clipboard automatically and never changes concealed-marker behaviour.
- **Input validation & media decoding (§5).** Reuse the guarded `decode_png` path and `MAX_IMAGE_PIXELS`; validate every persisted QR URL with `sanitize_browser_url` on Open; never log OCR text, QR payloads, or search text in release builds.

Specific invariants:

1. **No logging of derived content.** Never log `ocr_text`, QR payloads, or search text in release builds. Gate any debug preview with `#[cfg(debug_assertions)]` and redact.
2. **Manual `Debug`.** `ClipboardItem` currently derives `Debug`; adding derived fields would put OCR/QR plaintext into `{:?}`. Replace the derive with a manual `impl fmt::Debug` that prints `ocr_text: Some("[redacted]")` / `qr_payloads: [redacted; N]`.
3. **Encrypted at rest.** Derived columns live inside SQLCipher; no plaintext sidecar files or caches.
4. **Bounded work.** Enforce `MAX_IMAGE_PIXELS`, `MAX_DERIVED_BYTES_PER_ROW`, and the QR grid cap already applied inside `decode_qr_codes_from_png`; skip oversized images.
5. **No automatic URL launching.** Persisted QR URLs are untrusted input; validate on every Open.
6. **Secret boundary unchanged.** Only `kind = 'image'` rows are indexed; `secret` search remains label/notes only. OCR text never promotes an item to `ItemKind::Secret` in v1.
7. **Screenshot secrets are disclosed, not hidden.** The settings copy states that screenshots can contain secrets, and a warning badge appears when OCR text matches the secret heuristic. Users can forget per-item text or clear the index globally.
8. **Off the hot paths.** No decoding in the clipboard monitor thread, the UI thread, or `get_recent`/`refresh_items`.
9. **Disclosure.** Document that backups include derived text.

---

## 9. Testing Plan

| Test | What it verifies |
| :--- | :--- |
| Migration from an older schema | Columns are added idempotently; existing images become candidates. |
| `item_matches_search_query` | Image matches via OCR text and via QR payloads; text/url/code unchanged; secret content still never matches. |
| `fetch_raw_recent_rows` filter | SQL `LIKE` path matches `ocr_text`/`qr_payloads`; secret branch unchanged; files asymmetry documented rather than asserted. |
| `get_since_id` | Newly captured images include `ocr_text`/`qr_payloads` in the incremental path. |
| `get_item(id)` | Returns a single populated row and `None` for missing ids. |
| `prune_in_tx` accounting | Large derived text counts toward the byte budget and triggers the expected prune. |
| Derived-text budget | The worker stops claiming images once `MAX_DERIVED_VAULT_BYTES` is reached. |
| Image dedupe | Re-inserting identical bytes carries `ocr_text`, `qr_payloads`, state, version, and failures to the new row. |
| `next_image_to_index` | Newest-first ordering; newest-N window; QR-only rows are re-queued when OCR is enabled; `index_failures >= MAX_INDEX_FAILURES` rows are skipped; version bump re-queues. |
| `has_pending_image_index` | Detects pending rows beyond the 25k in-memory window. |
| QR analysis | `tests/fixtures/qr_hello_world.png` yields the expected payloads and JSON round-trips. |
| Combined byte cap | OCR + QR JSON never exceed `MAX_DERIVED_BYTES_PER_ROW`; truncation respects UTF-8 boundaries and keeps valid JSON. |
| Worker shutdown | Dropping the wake sender joins the thread; no toasts from background results. |
| Stale result | A result for a deleted id updates `self.items` safely (no panic, no resurrection). |
| Failure semantics | Analysis failures increment `index_failures` and retry up to the cap; a simulated DB write error leaves the row pending. |

Abstract the analysis step (`analyze_image(png, config) -> IndexResult`) from the worker loop so QR can be tested deterministically and OCR can be stubbed.

---

## 10. Implementation Phases

### Phase 1 — Schema and search (no worker)

- Add columns + partial index in `Database::open`.
- Add `ocr_text` / `qr_payloads` to `ClipboardItem`, `RawRecentRow`, `classify_raw_rows`, `fetch_raw_recent_rows`, `get_since_id`; add `Default` and update all 21 literal sites.
- Replace derived `Debug` with a redacting manual impl.
- Extend `item_matches_search_query` and the SQL filter.
- Extend prune accounting and add the derived-byte budget.
- Add DB helpers: `get_item`, `set_image_index`, `next_image_to_index`, `record_index_failure`, `has_pending_image_index`, `clear_image_index`.
- Tests for migration, matching, prune, dedupe carry-over, `get_item`.

### Phase 2 — QR background indexer

- `ImageIndexWorker` + `IndexResultMsg`; channels on `AppServices`, worker on `ClipboardApp`.
- `analyze_image` doing QR via `media::decode_qr_codes_from_png`, JSON serialization, normalization, and the combined cap.
- Hook startup backfill (`has_pending_image_index`) + incremental refresh wake.
- `handle_index_results` in `logic()`; join in `shutdown_resources()`.
- Card reads persisted QR payloads; add badge and Re-index/Forget actions.
- Settings toggle `index_images_qr` (default `true`) and `index_all_images` (default `false`).
- Tests: worker loop, stale id, failure cap, newest-N window, QR fixture.

### Phase 3 — OCR background indexer

- Extend `analyze_image` with `platform::extract_text_from_png` when supported and enabled.
- Add `index_images_ocr` (default `true`) to settings and the Vault & Security UI.
- Per-engine settled bits; enabling OCR re-queues rows without a version bump.
- Cost controls: per-item delay, batch budget, pixel cap, combined text cap.
- Secret-heuristic warning badge.
- Tests for merge/normalize/cap; OCR itself is platform-gated and covered by existing OCR tests/manual checks.

### Phase 4 — Polish

- Version-based re-index (`IMAGE_INDEX_VERSION`).
- Global **Clear image index** with confirmation.
- Optional “Show extracted text” popover.
- Optional OS low-priority helper behind `src/platform/`.
- Documentation: README feature bullet, `docs/QUICK_START.md`, and a note in `docs/SECURITY_LESSONS.md` about derived image text.

---

## 11. Alternatives Considered

| Option | Why not (for v1) |
| :--- | :--- |
| **Side table** `image_index(item_id, ...)` | Adds a JOIN to every refresh and a cascade/carry-over problem on image dedupe. Better when many independent metadata sources exist. |
| **FTS5 virtual table** | Unnecessary at ≤25k in-memory rows; depends on the SQLCipher build enabling FTS5. Revisit if search moves into SQL. |
| **Separate OS process** | Needs the DB key and duplicates IPC/state; a thread is sufficient and simpler to join deterministically. |
| **Reuse `OcrWorker` / `QrWorker`** | Foreground semantics (toasts, tiny queues, result destinations) would starve explicit actions. |
| **Append text to `content`** | Breaks `"[Image WxH]"` display, dedupe equality, and kind classification. |
| **Single `index_status` column** | Cannot represent “QR done, OCR pending”, so enabling OCR later would silently skip existing rows. |
| **Index during capture in the monitor** | Violates the “no decoding in clipboard polling” rule and risks dropping captures. |

---

## 12. Decisions and Remaining Questions

**Decided:**

1. **Backfill scope:** newest-N (2,000) by default, with an explicit **Index all images** opt-in. The worker is throttled, so “all” is feasible but can take hours on a large vault.
2. **OCR on Linux:** unsupported; present the setting as “QR only on this platform”.
3. **Displaying extracted text:** hidden behind an explicit popover.
4. **Screenshot secrets:** disclose in the settings copy and show a warning badge when OCR text matches the secret heuristic; no auto-classification/exclusion in v1.

**Remaining questions:**

1. Should the warning badge also offer a one-click “Mark as secret” promotion? (Deferred; it would reuse `ItemAction` secret promotion.)
2. Should `MAX_DERIVED_VAULT_BYTES` be user-configurable or tied to `max_db_size_mb`? (Start fixed.)

---

## 13. File Touch Map (expected)

| File | Change |
| :--- | :--- |
| `src/db/mod.rs` | Columns + index, `RawRecentRow`, selects, `classify_raw_rows`, `ClipboardItem` fields + `Default` + manual `Debug`, prune accounting + derived-byte budget, dedupe carry-over, index helpers (`get_item`, `set_image_index`, `next_image_to_index`, `record_index_failure`, `has_pending_image_index`, `clear_image_index`). Literal at line 1262. |
| `src/app/mod.rs` | `ClipboardItem` wiring, `ImageIndexWorker`, channels, triggers, `handle_index_results`, shutdown. |
| `src/app/image_index.rs` *(optional)* | Worker loop and `analyze_image`. |
| `src/app/history_view.rs` | New `ItemAction` variants + dispatch. Literal at line 801. |
| `src/app/workbench.rs` | Struct literals at lines 604, 702, 724; optional foreground OCR write-back. |
| `src/app/card_view.rs` | Badge, warning badge, persisted QR payload rendering. |
| `src/app/card_menu.rs` | Re-index / Forget actions. |
| `src/app/settings_view.rs` | Vault & Security toggles, Index all, Clear image index. |
| `src/settings.rs` | `index_images_qr`, `index_images_ocr`, `index_all_images` with defaults. |
| `src/main.rs` | New result/wake channels in `AppServices`. |
| `src/media.rs` | Keep `decode_qr_codes_from_png`; expose the analysis helper seam if needed. `MAX_QR_CODES_PER_IMAGE` stays private and is already applied inside decode. |
| `src/platform/mod.rs` | Struct literal at line 2562; no change to `supports_image_ocr`. |
| `src/script.rs` | Struct literals at lines 961, 978, 1029. |
| `src/transform/tests.rs` | 12 struct literals (use `..Default::default()`). |
| `docs/QUICK_START.md`, `README.md` | User-facing description. |
| `docs/SECURITY_LESSONS.md` | Note on derived image text and the `Debug` redaction invariant. |
