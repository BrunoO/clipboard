# Feature Study: Import a Ditto Database (`Ditto.db`)

**Priority:** Low  
**Status:** Phase 1 Implemented (Phase 2 optional follow-ups deferred)

---

## 1. Motivation & Strategic Fit

- **Natural migration path:** [Ditto](https://github.com/sabrogden/Ditto) is one of the most widely used Windows clipboard managers, and CipherClipboard already appeals to Ditto users (Minimal Mode, Microsoft Store distribution, encrypted vault). Offering a clean one-click migration removes friction for users switching over.
- **Zero new external crates for Phase 1:** `Ditto.db` is a standard unencrypted SQLite 3 database. CipherClipboard already bundles `rusqlite` (SQLCipher opens plain SQLite files transparently when no `PRAGMA key` is set), `rfd` for native file pickers, and `image` (enabling the `bmp` feature adds 0 new transitive crates and unlocks `CF_DIB`/`CF_DIBV5` screenshot conversion).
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

### Schema Version Guard (V1)
- At scan time, inspect `PRAGMA table_info(Main)` and `PRAGMA table_info(Data)` to verify the modern Ditto schema (required columns: `Main(lID, lDate, mText, lDontAutoDelete, bIsGroup, lParentID, QuickPasteText, stickyClipOrder)` and `Data(lParentID, strClipBoardFormat, ooData)`).
- Older/unsupported Ditto database schemas are **skipped with a clear message** advising the user that an older/incompatible Ditto database format was detected.

### Column-to-Vault Mapping

| Ditto Column | Type | CipherClipboard Mapping |
|---|---|---|
| `Main.lID` | `INTEGER PK` | Foreign key join to `Data.lParentID` |
| `Main.lDate` | `INTEGER` (Unix epoch sec) | `created_at` (`YYYY-MM-DD HH:MM:SS` UTC); select top-N by `lDate DESC`, then insert in `lDate ASC` order so newest Ditto clips land on top |
| `Main.bIsGroup` | `INTEGER` (`0`/`1`) | Rows with `bIsGroup = 1` are folders, not clips → build a `group_id → full group path` lookup map (guarding against cycles) |
| `Main.lParentID` | `INTEGER` | If `> 0`, preserve group path in `notes` (e.g., `Ditto group: Work / SQL`) |
| `Main.QuickPasteText` | `TEXT` | Map non-empty value into `label` |
| `Main.lDontAutoDelete` / `Main.stickyClipOrder` | `INTEGER` / `REAL` | If `lDontAutoDelete != 0` or `COALESCE(stickyClipOrder, 0) > 0`, optionally set `is_pinned = true` |
| `Main.mText` | `TEXT` | Fallback preview text only when no `Data` rows exist |
| `Data.strClipBoardFormat` + `Data.ooData` | `TEXT` + `BLOB` | Primary payload source (see format priority below) |
| *(constant)* | — | `source_app = "Ditto"` so imported entries are clearly identifiable in history |

### Format Decoding Priority per Clip (`Data` Table)

1. **`CF_UNICODETEXT`** *(most common)*: UTF-16LE bytes (strip trailing NUL `0x0000`) → `String`. Run through CipherClipboard's standard classifiers (`Url`, `Code`, `Color`, **`Secret`** via `crate::secret::is_likely_secret` so plaintext credentials from Ditto are automatically masked upon entering the encrypted vault).
2. **`CF_TEXT`** *(legacy fallback)*: Decode Windows-1252 / UTF-8 (strip trailing `\0`) if `CF_UNICODETEXT` is absent.
3. **`PNG`**: Raw PNG bytes → validate via `crate::media::png_header_within_bounds` (`MAX_IMAGE_PIXELS` guard) → `ItemKind::Image`.
4. **`CF_DIB` / `CF_DIBV5`** *(included in Phase 1 — how Ditto stores most screenshots)*: Raw Windows DIB without the 14-byte `BITMAPFILEHEADER`. Validate header dimensions against `MAX_IMAGE_PIXELS`, prepend a 14-byte BMP header, decode with `image`'s `bmp` feature (0 new transitive crates), and re-encode to lossless PNG → `ItemKind::Image`.
5. **`CF_HDROP`** *(Phase 2)*: Windows file list → `ItemKind::Files` (`file://` URLs).

*(`Rich Text Format` and `HTML Format` payloads are imported as supplementary formatted-text representations for text clips — capped at 2 MiB each, validated, and never stored for secret-classified clips. Other rich/proprietary formats remain ignored.)*

---

## 3. Security, Performance & Edge-Case Guardrails

1. **Strictly read-only access to `Ditto.db`:** Open with `SQLITE_OPEN_READ_ONLY | SQLITE_OPEN_NO_MUTEX`. Never write to, migrate, or vacuum the source database. If Ditto is currently running and holds an incompatible lock, display a clear message advising the user to quit Ditto or select a copied `Ditto.db`.
2. **Protection against multi-gigabyte databases:** Real-world `Ditto.db` files can grow to several GB (accumulated uncompressed `CF_DIB` screenshots):
   - Select candidate IDs ordered by `lDate DESC` with a user-selectable scope (**Sticky & Grouped only**, **Last 500**, **Last 2,000**, or **All**), then insert in **`lDate ASC`** order so relative chronology is preserved (imported items land at the top of history).
   - Enforce per-item size limits (`MAX_IMAGE_PIXELS` for images and a 1 MiB cap for text clips) and skip oversized or corrupt blobs gracefully while tracking a skipped count.
   - Run both pre-scan and import on a **named background thread** (`clipboard-ditto-import`), committing to SQLCipher in chunked transactions so the `egui` UI never stalls.
3. **Idempotent deduplication & storage budget:**
   - Dedicated batch import method in `src/db/mod.rs` that **skips existing duplicates** (matching text content or image dimensions + bytes) without modifying or bumping existing CipherClipboard entries.
   - Display a **clear pre-import storage budget warning** whenever the estimated unpinned import size plus current unpinned vault usage exceeds the user's configured `max_db_bytes` budget (explaining that older unpinned entries may be pruned).
4. **Automatic background OCR / QR indexing:**
   - Imported images use the default `index_state` so CipherClipboard's existing background OCR/QR worker indexes them automatically when enabled.
5. **Plaintext reminder:** After a successful import, remind the user that the original `Ditto.db` remains unencrypted on disk if they wish to delete or archive it.
6. **Multiplatform organization (`AGENTS.md`):** Keep all Ditto SQLite reading/parsing 100% OS-agnostic safe Rust (`src/ditto_import.rs`). Confine any OS-specific default file-picker directory (`%APPDATA%\Ditto\Ditto.db` on Windows, `None` elsewhere) to `src/platform/`.

---

## 4. Proposed UX

- **Entry point:** **Settings → Vault & Security → Import from Ditto…** (alongside **Export…** and **Restore…**).
- **2-step preview modal:**
  1. **Select `Ditto.db`** → fast read-only scan validates schema version and displays a summary:
     > `Found 1,420 text clips (24 sticky/protected, 5 groups), 110 images`
  2. **Configure options:**
     - Scope: `Sticky & Grouped only` / `Last 500` / `Last 2,000` / `All`
     - `[x] Include text clips` · `[x] Include images (PNG & BMP/DIB)`
     - `[x] Pin Ditto sticky / never-auto-delete items`
     - `[x] Preserve QuickPaste text as Label & Group name in Notes`
     - Pre-import storage budget warning banner if estimated unpinned import exceeds remaining `max_db_bytes`
  3. **Import** → background progress indicator → completion summary (`Imported 412 items · 38 duplicates skipped · 7 secrets auto-masked · 0 oversized/corrupt skipped`) + plaintext `Ditto.db` reminder.

---

## 5. Phased Implementation Plan

### Phase 1 (Ready to Implement — 0 new external crates)
- Enable `bmp` feature on existing `image` crate in `Cargo.toml`.
- `src/ditto_import.rs`: Read-only schema check (reject older Ditto versions with clear message) + scanner + importer for `CF_UNICODETEXT`, `CF_TEXT`, `PNG`, `CF_DIB`/`CF_DIBV5`, and `Main.mText` fallback; nested group path / QuickPaste / sticky mapping; `source_app = "Ditto"`; automatic secret classification; unit tests using synthetic SQLite fixtures created via `rusqlite`.
- `src/db/mod.rs`: Dedicated batch import method with pure duplicate skip, `created_at` preservation, `source_app = "Ditto"`, and default `index_state` so automatic background OCR/QR picks up imported images.
- `src/platform/`: OS-specific default `Ditto.db` picker directory (`%APPDATA%\Ditto` on Windows, `None` elsewhere).
- Settings entry point + 2-step preview/options dialog (with pre-import budget warning) + named background worker + `en`/`fr` i18n.

### Phase 2 (Optional Follow-Ups)
- `CF_HDROP` file-list import.
- Optional support for legacy Ditto database schemas if requested.
