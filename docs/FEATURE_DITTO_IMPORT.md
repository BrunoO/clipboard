# Feature Study: Import a Ditto Database (`Ditto.db`)

**Priority:** Low  
**Status:** Design Study (not yet scheduled for implementation)

---

## 1. Motivation & Strategic Fit

- **Natural migration path:** [Ditto](https://github.com/sabrogden/Ditto) is one of the most widely used Windows clipboard managers, and CipherClipboard already appeals to Ditto users (Minimal Mode, Microsoft Store distribution, encrypted vault). Offering a clean one-click migration removes friction for users switching over.
- **Zero new dependencies for Phase 1:** `Ditto.db` is a standard unencrypted SQLite 3 database. CipherClipboard already bundles `rusqlite` (SQLCipher opens plain SQLite files transparently when no `PRAGMA key` is set) and `rfd` for native file pickers.
- **Cross-platform benefit:** Reading `Ditto.db` through `rusqlite` works identically on **Windows, macOS, and Linux**, enabling users migrating from Windows to macOS to bring their Ditto history with them.

---

## 2. Ditto SQLite Schema & Data Mapping

Based on upstream Ditto (`sabrogden/Ditto/src/DatabaseUtilities.cpp`), the two relevant tables are `Main` and `Data`:

```sql
CREATE TABLE Main(
    lID INTEGER PRIMARY KEY AUTOINCREMENT,
    lDate INTEGER,
    mText TEXT,
    lShortCut INTEGER,
    lDontAutoDelete INTEGER,
    CRC INTEGER,
    bIsGroup INTEGER,
    lParentID INTEGER,
    QuickPasteText TEXT,
    clipOrder REAL,
    clipGroupOrder REAL,
    globalShortCut INTEGER,
    lastPasteDate INTEGER,
    stickyClipOrder REAL,
    stickyClipGroupOrder REAL,
    MoveToGroupShortCut INTEGER,
    GlobalMoveToGroupShortCut INTEGER
);

CREATE TABLE Data(
    lID INTEGER PRIMARY KEY AUTOINCREMENT,
    lParentID INTEGER,
    strClipBoardFormat TEXT,
    ooData BLOB
);
```

### Column-to-Vault Mapping

| Ditto Column | Type | CipherClipboard Mapping |
|---|---|---|
| `Main.lID` | `INTEGER PK` | Foreign key join to `Data.lParentID` |
| `Main.lDate` | `INTEGER` (Unix epoch sec) | `created_at` (`YYYY-MM-DD HH:MM:SS` UTC) — preserves chronological order |
| `Main.bIsGroup` | `INTEGER` (`0`/`1`) | Rows with `bIsGroup = 1` are folders, not clips → build a `group_id → mText` lookup map |
| `Main.lParentID` | `INTEGER` | If `> 0`, preserve group name in `notes` (e.g., `Ditto group: <name>`) |
| `Main.QuickPasteText` | `TEXT` | Map non-empty value into `label` |
| `Main.lDontAutoDelete` / `Main.stickyClipOrder` | `INTEGER` / `REAL` | If non-zero (`> 0`), optionally set `is_pinned = true` |
| `Main.mText` | `TEXT` | Fallback preview text only when no `Data` rows exist |
| `Data.strClipBoardFormat` + `Data.ooData` | `TEXT` + `BLOB` | Primary payload source (see format priority below) |

### Format Decoding Priority per Clip (`Data` Table)

1. **`CF_UNICODETEXT`** *(most common)*: UTF-16LE bytes (strip trailing NUL `0x0000`) → `String`. Run through CipherClipboard's standard classifiers (`Url`, `Code`, `Color`, **`Secret`** via `crate::secret::is_likely_secret` so plaintext credentials from Ditto are automatically masked upon entering the encrypted vault).
2. **`CF_TEXT`** *(legacy fallback)*: ASCII / lossy UTF-8 decode (strip trailing `\0`) if `CF_UNICODETEXT` is absent.
3. **`PNG`**: Raw PNG bytes → validate via `crate::media::png_header_within_bounds` (`MAX_IMAGE_PIXELS` guard) → `ItemKind::Image`.
4. **`CF_DIB` / `CF_DIBV5`** *(Phase 2 — how Ditto stores most screenshots)*: Raw Windows DIB without the 14-byte `BITMAPFILEHEADER`. Decode by prepending a 14-byte BMP header and enabling the `bmp` feature on the existing `image` crate (0 new transitive crates), then re-encode to lossless PNG.
5. **`CF_HDROP`** *(Phase 2)*: Windows file list → `ItemKind::Files` (`file://` URLs).

*(Rich/proprietary formats such as `CF_RTF` and `HTML Format` are intentionally ignored; CipherClipboard stores clean text, images, and file references.)*

---

## 3. Security, Performance & Edge-Case Guardrails

1. **Strictly read-only access to `Ditto.db`:** Open with `SQLITE_OPEN_READ_ONLY | SQLITE_OPEN_NO_MUTEX`. Never write to, migrate, or vacuum the source database. If Ditto is currently running and holds an incompatible lock, display a clear message advising the user to quit Ditto or select a copied `Ditto.db`.
2. **Protection against multi-gigabyte databases:** Real-world `Ditto.db` files can grow to several GB (accumulated uncompressed `CF_DIB` screenshots):
   - Stream rows via a SQLite cursor ordered by `lDate DESC` with a user-selectable scope (**Sticky & Grouped only**, **Last 500**, **Last 2,000**, or **All**).
   - Enforce per-item size limits (`MAX_IMAGE_PIXELS` and a max text byte cap) and skip oversized or corrupt blobs gracefully while tracking a skipped count.
   - Run both pre-scan and import on a **named background thread** (`clipboard-ditto-import`), committing to SQLCipher in chunked transactions so the `egui` UI never stalls.
3. **Idempotent deduplication & storage budget:**
   - Reuse CipherClipboard's existing deduplication (content match / `image_fingerprint`) so importing the same `Ditto.db` twice skips duplicates cleanly.
   - Warn if the estimated unpinned import size exceeds the user's configured byte-based vault storage budget (preventing immediate pruning of newly imported items).
4. **Plaintext reminder:** After a successful import, remind the user that the original `Ditto.db` remains unencrypted on disk if they wish to delete or archive it.
5. **Multiplatform organization (`AGENTS.md`):** Keep all Ditto SQLite reading/parsing 100% OS-agnostic safe Rust (`src/ditto_import.rs`). Confine any OS-specific default file-picker directory (`%APPDATA%\Ditto\Ditto.db` on Windows, `None` elsewhere) to `src/platform/`.

---

## 4. Proposed UX

- **Entry point:** **Settings → Vault & Security → Import from Ditto…** (alongside **Export…** and **Restore…**).
- **2-step preview modal:**
  1. **Select `Ditto.db`** → fast read-only scan displays a summary:
     > `Found 1,420 text clips (24 sticky/protected, 5 groups), 110 images`
  2. **Configure options:**
     - Scope: `Sticky & Grouped only` / `Last 500` / `Last 2,000` / `All`
     - `[x] Include text clips` · `[ ] Include images`
     - `[x] Pin Ditto sticky / never-auto-delete items`
     - `[x] Preserve QuickPaste text as Label & Group name in Notes`
  3. **Import** → background progress indicator → completion toast (`Imported 412 items · 38 duplicates skipped · 7 secrets auto-masked`).

---

## 5. Phased Implementation Plan

### Phase 1 (MVP — 0 new crates)
- `src/ditto_import.rs`: Read-only scanner + importer for `CF_UNICODETEXT`, `CF_TEXT`, `PNG`, and `Main.mText` fallback; group/QuickPaste/sticky mapping; automatic secret classification; deduplication; unit tests using synthetic SQLite fixtures created via `rusqlite`.
- Settings entry point + 2-step preview/options dialog + background worker + `en`/`fr` i18n.

### Phase 2 (Optional Follow-Ups)
- `CF_DIB` / `CF_DIBV5` screenshot conversion (enable `bmp` feature on `image`).
- `CF_HDROP` file-list import.
- Optional "Index imported images for OCR/QR" toggle (off by default to avoid triggering an unexpected large background OCR backlog).
