//! Read-only importer for Ditto (`Ditto.db`) SQLite clipboard databases.
//!
//! Completely OS-agnostic safe Rust: opens `Ditto.db` strictly read-only via `rusqlite`,
//! validates the modern Ditto schema (`Main` & `Data`), decodes `CF_UNICODETEXT`, `CF_TEXT`,
//! `PNG`, and `CF_DIB`/`CF_DIBV5` payloads, preserves nested group paths and `QuickPasteText`,
//! tags entries with `source_app = "Ditto"`, and writes to `CipherClipboard`'s encrypted vault
//! in chunked transactions.

use crate::db::Database;
use crate::media;
use jiff::tz::TimeZone;
use jiff::Timestamp;
use rusqlite::{Connection, ErrorCode, OpenFlags};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Value stored in `clipboard_history.source_app` for entries imported from Ditto.
pub(crate) const DITTO_SOURCE_APP: &str = "Ditto";

/// Maximum UTF-8 byte length accepted for a single imported text clip (1 MiB).
pub(crate) const MAX_TEXT_BYTES: usize = 1024 * 1024;

/// Number of prepared clips committed per `SQLCipher` transaction.
const IMPORT_CHUNK_SIZE: usize = 64;

/// Maximum parent-group traversal depth when resolving nested Ditto groups.
const MAX_GROUP_DEPTH: usize = 32;

/// Required columns in Ditto's `Main` table (modern schema, lowercase for case-insensitive check).
const REQUIRED_MAIN_COLUMNS: [&str; 8] = [
    "lid",
    "ldate",
    "mtext",
    "ldontautodelete",
    "bisgroup",
    "lparentid",
    "quickpastetext",
    "stickycliporder",
];

/// Required columns in Ditto's `Data` table (lowercase for case-insensitive check).
const REQUIRED_DATA_COLUMNS: [&str; 3] = ["lparentid", "strclipboardformat", "oodata"];

/// Scope of Ditto clips to import.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum DittoImportScope {
    /// Only sticky / never-auto-delete clips and clips belonging to a Ditto group.
    StickyAndGrouped,
    /// Most recent 500 clips (by `lDate DESC`).
    #[default]
    Last500,
    /// Most recent 2,000 clips (by `lDate DESC`).
    Last2000,
    /// All non-group clips in `Ditto.db`.
    All,
}

impl DittoImportScope {
    pub(crate) const ALL_VARIANTS: [Self; 4] = [
        Self::StickyAndGrouped,
        Self::Last500,
        Self::Last2000,
        Self::All,
    ];

    #[must_use]
    pub(crate) const fn index(self) -> usize {
        match self {
            Self::StickyAndGrouped => 0,
            Self::Last500 => 1,
            Self::Last2000 => 2,
            Self::All => 3,
        }
    }

    #[must_use]
    pub(crate) const fn limit(self) -> Option<usize> {
        match self {
            Self::StickyAndGrouped | Self::All => None,
            Self::Last500 => Some(500),
            Self::Last2000 => Some(2_000),
        }
    }
}

/// User-selected options for a Ditto import run.
#[allow(
    clippy::struct_excessive_bools,
    reason = "tracks independent user checkboxes in the Ditto import dialog"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DittoImportOptions {
    pub(crate) scope: DittoImportScope,
    pub(crate) include_text: bool,
    pub(crate) include_images: bool,
    pub(crate) pin_sticky: bool,
    pub(crate) preserve_metadata: bool,
}

impl Default for DittoImportOptions {
    fn default() -> Self {
        Self {
            scope: DittoImportScope::Last500,
            include_text: true,
            include_images: true,
            pin_sticky: true,
            preserve_metadata: true,
        }
    }
}

/// Per-scope clip count and byte-size breakdown computed during pre-scan.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct DittoScopeEstimate {
    pub(crate) text_clips: usize,
    pub(crate) image_clips: usize,
    pub(crate) sticky_text_bytes: u64,
    pub(crate) unpinned_text_bytes: u64,
    pub(crate) sticky_image_bytes: u64,
    pub(crate) unpinned_image_bytes: u64,
}

impl DittoScopeEstimate {
    /// Estimates the unpinned payload bytes that will count against `max_db_bytes`
    /// for the given `options`.
    #[must_use]
    pub(crate) const fn estimated_unpinned_bytes(self, options: DittoImportOptions) -> u64 {
        let mut total = 0_u64;
        if options.include_text {
            total = total.saturating_add(self.unpinned_text_bytes);
            if !options.pin_sticky {
                total = total.saturating_add(self.sticky_text_bytes);
            }
        }
        if options.include_images {
            total = total.saturating_add(self.unpinned_image_bytes);
            if !options.pin_sticky {
                total = total.saturating_add(self.sticky_image_bytes);
            }
        }
        total
    }

    /// Returns the number of clips matching the selected content-type checkboxes.
    #[must_use]
    pub(crate) const fn selected_clip_count(self, options: DittoImportOptions) -> usize {
        let mut count = 0;
        if options.include_text {
            count += self.text_clips;
        }
        if options.include_images {
            count += self.image_clips;
        }
        count
    }
}

/// Summary produced by the fast read-only scan of `Ditto.db`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct DittoScanSummary {
    pub(crate) total_clips: usize,
    pub(crate) text_clips: usize,
    pub(crate) image_clips: usize,
    pub(crate) sticky_clips: usize,
    pub(crate) group_count: usize,
    pub(crate) scope_estimates: [DittoScopeEstimate; 4],
}

impl DittoScanSummary {
    #[must_use]
    pub(crate) const fn estimate_for(&self, scope: DittoImportScope) -> DittoScopeEstimate {
        self.scope_estimates[scope.index()]
    }
}

/// Progress update emitted during background import.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct DittoImportProgress {
    pub(crate) processed: usize,
    pub(crate) total: usize,
}

/// Result counters returned by [`Database::import_ditto_batch`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct DittoBatchResult {
    pub(crate) imported_text: usize,
    pub(crate) imported_images: usize,
    pub(crate) duplicates_skipped: usize,
    pub(crate) secrets_masked: usize,
}

/// Final summary returned when a Ditto import completes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct DittoImportSummary {
    pub(crate) imported_text: usize,
    pub(crate) imported_images: usize,
    pub(crate) duplicates_skipped: usize,
    pub(crate) secrets_masked: usize,
    pub(crate) skipped_oversized_or_corrupt: usize,
    pub(crate) skipped_unsupported_format: usize,
}

impl DittoImportSummary {
    #[must_use]
    pub(crate) const fn total_imported(self) -> usize {
        self.imported_text + self.imported_images
    }

    const fn merge_batch(&mut self, batch: DittoBatchResult) {
        self.imported_text += batch.imported_text;
        self.imported_images += batch.imported_images;
        self.duplicates_skipped += batch.duplicates_skipped;
        self.secrets_masked += batch.secrets_masked;
    }
}

/// Decoded payload ready to be written into `CipherClipboard`'s encrypted vault.
pub(crate) enum DittoPayload {
    Text {
        text: String,
        formats: crate::platform::ClipboardFormats,
    },
    Image {
        width: u32,
        height: u32,
        png_bytes: Vec<u8>,
    },
}

impl std::fmt::Debug for DittoPayload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Text { text, formats } => f
                .debug_struct("Text")
                .field("len", &text.len())
                .field("formats", formats)
                .finish_non_exhaustive(),
            Self::Image {
                width,
                height,
                png_bytes,
            } => f
                .debug_struct("Image")
                .field("width", width)
                .field("height", height)
                .field("png_bytes", &png_bytes.len())
                .finish(),
        }
    }
}

/// A decoded Ditto clip ready for insertion into `CipherClipboard`.
pub(crate) struct DittoPreparedItem {
    pub(crate) payload: DittoPayload,
    pub(crate) created_at: String,
    pub(crate) label: Option<String>,
    pub(crate) notes: Option<String>,
    pub(crate) is_pinned: bool,
}

impl std::fmt::Debug for DittoPreparedItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DittoPreparedItem")
            .field("payload", &self.payload)
            .field("created_at", &self.created_at)
            .field("has_label", &self.label.is_some())
            .field("has_notes", &self.notes.is_some())
            .field("is_pinned", &self.is_pinned)
            .finish()
    }
}

/// Error returned when scanning or importing a Ditto database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DittoImportError {
    NotFound,
    DatabaseLocked,
    NotASqliteDatabase,
    UnsupportedSchema,
    Sqlite(String),
    VaultWrite(String),
}

impl std::fmt::Display for DittoImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let ui = &crate::i18n::current().ditto_import;
        match self {
            Self::NotFound => write!(f, "{}", ui.err_not_found),
            Self::DatabaseLocked => write!(f, "{}", ui.err_locked),
            Self::NotASqliteDatabase => write!(f, "{}", ui.err_not_sqlite),
            Self::UnsupportedSchema => write!(f, "{}", ui.err_unsupported_schema),
            Self::Sqlite(msg) => write!(f, "{}: {msg}", ui.err_read_failed),
            Self::VaultWrite(msg) => write!(f, "{}: {msg}", ui.err_write_failed),
        }
    }
}

impl std::error::Error for DittoImportError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DittoFormat {
    UnicodeText,
    AnsiText,
    Png,
    DibV5,
    Dib,
}

/// Supplementary rich-text formats stored alongside a Ditto clip's plain text.
///
/// Ditto stores registered Windows clipboard format names verbatim, so these match
/// the canonical `Rich Text Format` / `HTML Format` names case-insensitively.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DittoRichFormat {
    Rtf,
    Html,
}

impl DittoRichFormat {
    fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("Rich Text Format") {
            Some(Self::Rtf)
        } else if trimmed.eq_ignore_ascii_case("HTML Format") {
            Some(Self::Html)
        } else {
            None
        }
    }
}

impl DittoFormat {
    fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("CF_UNICODETEXT") || trimmed == "13" {
            Some(Self::UnicodeText)
        } else if trimmed.eq_ignore_ascii_case("CF_TEXT") || trimmed == "1" {
            Some(Self::AnsiText)
        } else if trimmed.eq_ignore_ascii_case("PNG")
            || trimmed.eq_ignore_ascii_case("image/png")
            || trimmed.eq_ignore_ascii_case("Portable Network Graphics")
        {
            Some(Self::Png)
        } else if trimmed.eq_ignore_ascii_case("CF_DIBV5") || trimmed == "17" {
            Some(Self::DibV5)
        } else if trimmed.eq_ignore_ascii_case("CF_DIB") || trimmed == "8" {
            Some(Self::Dib)
        } else {
            None
        }
    }

    const fn is_text(self) -> bool {
        matches!(self, Self::UnicodeText | Self::AnsiText)
    }

    const fn is_image(self) -> bool {
        matches!(self, Self::Png | Self::DibV5 | Self::Dib)
    }

    const fn priority(self) -> u8 {
        match self {
            Self::UnicodeText => 0,
            Self::AnsiText => 1,
            Self::Png => 2,
            Self::DibV5 => 3,
            Self::Dib => 4,
        }
    }

    const fn max_blob_bytes(self) -> usize {
        match self {
            Self::UnicodeText => MAX_TEXT_BYTES.saturating_mul(4),
            Self::AnsiText => MAX_TEXT_BYTES,
            Self::Png | Self::DibV5 | Self::Dib => media::MAX_IMAGE_PIXELS * 4 + 65_536,
        }
    }
}

#[derive(Debug, Clone)]
struct ClipHeaderRow {
    id: i64,
    date_epoch: i64,
    fallback_text: String,
    is_sticky: bool,
    parent_id: i64,
    quick_paste_text: String,
}

/// Opens `Ditto.db` strictly read-only and verifies the modern Ditto schema.
fn open_ditto_readonly(path: &Path) -> Result<Connection, DittoImportError> {
    if !path.is_file() {
        return Err(DittoImportError::NotFound);
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(path, flags).map_err(map_sqlite_error)?;
    let _ = conn.busy_timeout(Duration::from_millis(500));
    validate_ditto_schema(&conn)?;
    Ok(conn)
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "used directly as a Result::map_err function pointer"
)]
fn map_sqlite_error(err: rusqlite::Error) -> DittoImportError {
    if let Some(code) = err.sqlite_error_code() {
        match code {
            ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked => {
                return DittoImportError::DatabaseLocked;
            }
            ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt => {
                return DittoImportError::NotASqliteDatabase;
            }
            ErrorCode::CannotOpen => return DittoImportError::NotFound,
            _ => {}
        }
    }
    DittoImportError::Sqlite(err.to_string())
}

fn validate_ditto_schema(conn: &Connection) -> Result<(), DittoImportError> {
    let main_cols = table_columns_lowercase(conn, "Main")?;
    let data_cols = table_columns_lowercase(conn, "Data")?;

    let main_ok = REQUIRED_MAIN_COLUMNS
        .iter()
        .all(|col| main_cols.contains(*col));
    let data_ok = REQUIRED_DATA_COLUMNS
        .iter()
        .all(|col| data_cols.contains(*col));

    if main_ok && data_ok {
        Ok(())
    } else {
        Err(DittoImportError::UnsupportedSchema)
    }
}

fn table_columns_lowercase(
    conn: &Connection,
    table: &str,
) -> Result<HashSet<String>, DittoImportError> {
    let sql = format!("PRAGMA table_info({table})");
    let mut stmt = conn.prepare(&sql).map_err(map_sqlite_error)?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(map_sqlite_error)?;
    let mut cols = HashSet::new();
    for col in rows {
        cols.insert(col.map_err(map_sqlite_error)?.to_ascii_lowercase());
    }
    Ok(cols)
}

/// Scans `Ditto.db` read-only without loading image/text BLOBs into memory.
///
/// # Errors
/// Returns [`DittoImportError`] if the file cannot be opened, is locked, is not a SQLite
/// database, or uses an older/unsupported Ditto schema.
pub(crate) fn scan_ditto_db(path: &Path) -> Result<DittoScanSummary, DittoImportError> {
    let conn = open_ditto_readonly(path)?;
    let group_count = count_groups(&conn)?;

    // Collect format metadata per clip using LENGTH(ooData) so multi-GB blobs are never read.
    let format_meta = load_clip_format_metadata(&conn)?;

    let mut stmt = conn
        .prepare(
            "SELECT lID,
                    COALESCE(lDontAutoDelete, 0),
                    COALESCE(stickyClipOrder, 0.0),
                    COALESCE(lParentID, 0),
                    COALESCE(LENGTH(CAST(mText AS BLOB)), 0)
             FROM Main
             WHERE COALESCE(bIsGroup, 0) = 0
             ORDER BY COALESCE(lDate, 0) DESC, lID DESC",
        )
        .map_err(map_sqlite_error)?;

    let mut rows = stmt.query([]).map_err(map_sqlite_error)?;
    let mut summary = DittoScanSummary {
        group_count,
        ..DittoScanSummary::default()
    };
    let mut raw_rank = 0_usize;

    while let Some(row) = rows.next().map_err(map_sqlite_error)? {
        let rank = raw_rank;
        raw_rank += 1;

        let clip_id: i64 = row.get(0).map_err(map_sqlite_error)?;
        let dont_auto_delete: i64 = row.get(1).map_err(map_sqlite_error)?;
        let sticky_order: f64 = row.get(2).map_err(map_sqlite_error)?;
        let parent_id: i64 = row.get(3).map_err(map_sqlite_error)?;
        let fallback_len = row
            .get::<_, i64>(4)
            .map_err(map_sqlite_error)?
            .max(0)
            .cast_unsigned();

        let is_sticky = dont_auto_delete != 0 || sticky_order > 0.0;
        let is_grouped = parent_id > 0;
        let Some((is_text, est_bytes)) =
            classify_scanned_clip(format_meta.get(&clip_id), fallback_len)
        else {
            continue;
        };

        summary.total_clips += 1;
        if is_text {
            summary.text_clips += 1;
        } else {
            summary.image_clips += 1;
        }
        if is_sticky {
            summary.sticky_clips += 1;
        }

        record_scope_estimate(
            &mut summary.scope_estimates[DittoImportScope::All.index()],
            is_text,
            is_sticky,
            est_bytes,
        );
        if is_sticky || is_grouped {
            record_scope_estimate(
                &mut summary.scope_estimates[DittoImportScope::StickyAndGrouped.index()],
                is_text,
                is_sticky,
                est_bytes,
            );
        }
        if rank < 500 {
            record_scope_estimate(
                &mut summary.scope_estimates[DittoImportScope::Last500.index()],
                is_text,
                is_sticky,
                est_bytes,
            );
        }
        if rank < 2_000 {
            record_scope_estimate(
                &mut summary.scope_estimates[DittoImportScope::Last2000.index()],
                is_text,
                is_sticky,
                est_bytes,
            );
        }
    }

    Ok(summary)
}

#[derive(Debug, Clone, Copy)]
struct ClipFormatMeta {
    best_text_bytes: Option<u64>,
    best_image_bytes: Option<u64>,
    has_any_data: bool,
}

fn load_clip_format_metadata(
    conn: &Connection,
) -> Result<HashMap<i64, ClipFormatMeta>, DittoImportError> {
    let mut stmt = conn
        .prepare(
            "SELECT lParentID, COALESCE(strClipBoardFormat, ''), COALESCE(LENGTH(ooData), 0)
             FROM Data",
        )
        .map_err(map_sqlite_error)?;
    let mut rows = stmt.query([]).map_err(map_sqlite_error)?;
    let mut map: HashMap<i64, ClipFormatMeta> = HashMap::new();

    while let Some(row) = rows.next().map_err(map_sqlite_error)? {
        let parent_id: i64 = row.get(0).map_err(map_sqlite_error)?;
        let fmt_str: String = row.get(1).map_err(map_sqlite_error)?;
        let raw_len = row
            .get::<_, i64>(2)
            .map_err(map_sqlite_error)?
            .max(0)
            .cast_unsigned();

        // Rich-text rows are supplementary; ignore them for scan estimates so a clip
        // whose only text payload is RTF/HTML still falls back to `mText` estimation.
        if DittoRichFormat::parse(&fmt_str).is_some() {
            continue;
        }

        let entry = map.entry(parent_id).or_insert(ClipFormatMeta {
            best_text_bytes: None,
            best_image_bytes: None,
            has_any_data: false,
        });
        entry.has_any_data = true;

        let Some(fmt) = DittoFormat::parse(&fmt_str) else {
            continue;
        };
        if fmt.is_text() {
            // UTF-16LE is ~2x UTF-8 for ASCII; estimate conservative UTF-8 byte size.
            let est = if fmt == DittoFormat::UnicodeText {
                (raw_len / 2).min(MAX_TEXT_BYTES as u64)
            } else {
                raw_len.min(MAX_TEXT_BYTES as u64)
            };
            if entry.best_text_bytes.is_none() || fmt == DittoFormat::UnicodeText {
                entry.best_text_bytes = Some(est);
            }
        } else if fmt.is_image() {
            // DIB is uncompressed; PNG re-encoding typically shrinks it (~4x), keep conservative ~35%.
            let est = if fmt == DittoFormat::Png {
                raw_len
            } else {
                (raw_len / 3).max(4096)
            };
            if entry.best_image_bytes.is_none() || fmt == DittoFormat::Png {
                entry.best_image_bytes = Some(est);
            }
        }
    }

    Ok(map)
}

const fn classify_scanned_clip(
    meta: Option<&ClipFormatMeta>,
    fallback_text_bytes: u64,
) -> Option<(bool, u64)> {
    match meta {
        Some(m) => {
            if let Some(text_bytes) = m.best_text_bytes {
                Some((true, text_bytes))
            } else if let Some(img_bytes) = m.best_image_bytes {
                Some((false, img_bytes))
            } else if !m.has_any_data && fallback_text_bytes > 0 {
                Some((true, fallback_text_bytes))
            } else {
                None
            }
        }
        None if fallback_text_bytes > 0 => Some((true, fallback_text_bytes)),
        None => None,
    }
}

const fn record_scope_estimate(
    est: &mut DittoScopeEstimate,
    is_text: bool,
    is_sticky: bool,
    bytes: u64,
) {
    if is_text {
        est.text_clips += 1;
        if is_sticky {
            est.sticky_text_bytes = est.sticky_text_bytes.saturating_add(bytes);
        } else {
            est.unpinned_text_bytes = est.unpinned_text_bytes.saturating_add(bytes);
        }
    } else {
        est.image_clips += 1;
        if is_sticky {
            est.sticky_image_bytes = est.sticky_image_bytes.saturating_add(bytes);
        } else {
            est.unpinned_image_bytes = est.unpinned_image_bytes.saturating_add(bytes);
        }
    }
}

fn count_groups(conn: &Connection) -> Result<usize, DittoImportError> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM Main WHERE COALESCE(bIsGroup, 0) != 0",
            [],
            |row| row.get(0),
        )
        .map_err(map_sqlite_error)?;
    Ok(usize::try_from(count.max(0)).unwrap_or(0))
}

fn load_group_paths(conn: &Connection) -> Result<HashMap<i64, String>, DittoImportError> {
    let mut stmt = conn
        .prepare(
            "SELECT lID, COALESCE(mText, ''), COALESCE(lParentID, 0)
             FROM Main
             WHERE COALESCE(bIsGroup, 0) != 0",
        )
        .map_err(map_sqlite_error)?;
    let mut rows = stmt.query([]).map_err(map_sqlite_error)?;
    let mut raw: HashMap<i64, (String, i64)> = HashMap::new();
    while let Some(row) = rows.next().map_err(map_sqlite_error)? {
        let id: i64 = row.get(0).map_err(map_sqlite_error)?;
        let name: String = row.get(1).map_err(map_sqlite_error)?;
        let parent_id: i64 = row.get(2).map_err(map_sqlite_error)?;
        raw.insert(id, (name.trim().to_string(), parent_id));
    }

    let mut resolved = HashMap::with_capacity(raw.len());
    for &group_id in raw.keys() {
        let mut parts = Vec::new();
        let mut visited = HashSet::new();
        let mut cur = group_id;
        for _ in 0..MAX_GROUP_DEPTH {
            if cur <= 0 || !visited.insert(cur) {
                break;
            }
            let Some((name, parent)) = raw.get(&cur) else {
                break;
            };
            if !name.is_empty() {
                parts.push(name.as_str());
            }
            cur = *parent;
        }
        parts.reverse();
        if !parts.is_empty() {
            resolved.insert(group_id, parts.join(" / "));
        }
    }
    Ok(resolved)
}

fn load_candidate_clips(
    conn: &Connection,
    scope: DittoImportScope,
) -> Result<Vec<ClipHeaderRow>, DittoImportError> {
    let sql = match scope {
        DittoImportScope::StickyAndGrouped => {
            "SELECT lID, COALESCE(lDate, 0), COALESCE(mText, ''),
                    COALESCE(lDontAutoDelete, 0), COALESCE(stickyClipOrder, 0.0),
                    COALESCE(lParentID, 0), COALESCE(QuickPasteText, '')
             FROM Main
             WHERE COALESCE(bIsGroup, 0) = 0
               AND (COALESCE(lDontAutoDelete, 0) != 0
                    OR COALESCE(stickyClipOrder, 0.0) > 0.0
                    OR COALESCE(lParentID, 0) > 0)
             ORDER BY COALESCE(lDate, 0) DESC, lID DESC"
        }
        DittoImportScope::Last500 | DittoImportScope::Last2000 => {
            "SELECT lID, COALESCE(lDate, 0), COALESCE(mText, ''),
                    COALESCE(lDontAutoDelete, 0), COALESCE(stickyClipOrder, 0.0),
                    COALESCE(lParentID, 0), COALESCE(QuickPasteText, '')
             FROM Main
             WHERE COALESCE(bIsGroup, 0) = 0
             ORDER BY COALESCE(lDate, 0) DESC, lID DESC
             LIMIT ?1"
        }
        DittoImportScope::All => {
            "SELECT lID, COALESCE(lDate, 0), COALESCE(mText, ''),
                    COALESCE(lDontAutoDelete, 0), COALESCE(stickyClipOrder, 0.0),
                    COALESCE(lParentID, 0), COALESCE(QuickPasteText, '')
             FROM Main
             WHERE COALESCE(bIsGroup, 0) = 0
             ORDER BY COALESCE(lDate, 0) DESC, lID DESC"
        }
    };

    let mut stmt = conn.prepare(sql).map_err(map_sqlite_error)?;
    let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<ClipHeaderRow> {
        let dont_auto_delete: i64 = row.get(3)?;
        let sticky_order: f64 = row.get(4)?;
        Ok(ClipHeaderRow {
            id: row.get(0)?,
            date_epoch: row.get(1)?,
            fallback_text: row.get(2)?,
            is_sticky: dont_auto_delete != 0 || sticky_order > 0.0,
            parent_id: row.get(5)?,
            quick_paste_text: row.get(6)?,
        })
    };

    let mut clips: Vec<ClipHeaderRow> = if let Some(limit) = scope.limit() {
        let limit_i64 = i64::try_from(limit).unwrap_or(i64::MAX);
        stmt.query_map([limit_i64], map_row)
            .map_err(map_sqlite_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(map_sqlite_error)?
    } else {
        stmt.query_map([], map_row)
            .map_err(map_sqlite_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(map_sqlite_error)?
    };

    // Reverse to oldest-first (lDate ASC, lID ASC) so inserting into CipherClipboard
    // (which orders history by id DESC) places the newest Ditto clips at the top.
    clips.reverse();
    Ok(clips)
}

/// Imports clips from `Ditto.db` into `CipherClipboard`'s encrypted vault in chunked transactions.
///
/// Checks `cancel` between clips so app shutdown can interrupt a large import promptly.
///
/// # Errors
/// Returns [`DittoImportError`] if opening/reading `Ditto.db` or writing to the vault fails.
pub(crate) fn import_ditto_db<F>(
    path: &Path,
    db: &Database,
    options: DittoImportOptions,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<DittoImportSummary, DittoImportError>
where
    F: FnMut(DittoImportProgress),
{
    let conn = open_ditto_readonly(path)?;
    let group_paths = load_group_paths(&conn)?;
    let candidates = load_candidate_clips(&conn, options.scope)?;
    let total = candidates.len();

    let mut data_meta_stmt = conn
        .prepare(
            "SELECT rowid, COALESCE(strClipBoardFormat, ''), COALESCE(LENGTH(ooData), 0)
             FROM Data
             WHERE lParentID = ?1",
        )
        .map_err(map_sqlite_error)?;
    let mut data_blob_stmt = conn
        .prepare("SELECT ooData FROM Data WHERE rowid = ?1")
        .map_err(map_sqlite_error)?;

    let mut summary = DittoImportSummary::default();
    let mut chunk: Vec<DittoPreparedItem> = Vec::with_capacity(IMPORT_CHUNK_SIZE);

    for (idx, clip) in candidates.iter().enumerate() {
        if cancel.load(Ordering::Acquire) {
            break;
        }
        match decode_clip_payload(&mut data_meta_stmt, &mut data_blob_stmt, clip, options)? {
            ClipDecodeOutcome::Payload(payload) => {
                let label = if options.preserve_metadata {
                    let trimmed = clip.quick_paste_text.trim();
                    if trimmed.is_empty() {
                        None
                    } else {
                        Some(trimmed.to_string())
                    }
                } else {
                    None
                };
                let notes = if options.preserve_metadata && clip.parent_id > 0 {
                    group_paths
                        .get(&clip.parent_id)
                        .map(|group| format!("Ditto group: {group}"))
                } else {
                    None
                };

                chunk.push(DittoPreparedItem {
                    payload,
                    created_at: format_epoch_local(clip.date_epoch),
                    label,
                    notes,
                    is_pinned: options.pin_sticky && clip.is_sticky,
                });

                if chunk.len() >= IMPORT_CHUNK_SIZE {
                    let batch = db
                        .import_ditto_batch(&chunk)
                        .map_err(|e| DittoImportError::VaultWrite(e.to_string()))?;
                    summary.merge_batch(batch);
                    chunk.clear();
                }
            }
            ClipDecodeOutcome::SkippedOversizedOrCorrupt => {
                summary.skipped_oversized_or_corrupt += 1;
            }
            ClipDecodeOutcome::SkippedUnsupported => {
                summary.skipped_unsupported_format += 1;
            }
        }

        if idx % 16 == 0 || idx + 1 == total {
            on_progress(DittoImportProgress {
                processed: idx + 1,
                total,
            });
        }
    }

    if !chunk.is_empty() {
        let batch = db
            .import_ditto_batch(&chunk)
            .map_err(|e| DittoImportError::VaultWrite(e.to_string()))?;
        summary.merge_batch(batch);
    }

    Ok(summary)
}

enum ClipDecodeOutcome {
    Payload(DittoPayload),
    SkippedOversizedOrCorrupt,
    SkippedUnsupported,
}

struct CollectedFormatRows {
    format_rows: Vec<(DittoFormat, i64, usize)>,
    rich_format_rows: Vec<(DittoRichFormat, i64, usize)>,
    had_any_data_row: bool,
}

/// Reads the `Data` rows for one clip, classifying each row as a primary format,
/// a supplementary rich format, or an unrecognized row.
fn collect_format_rows(
    data_meta_stmt: &mut rusqlite::Statement<'_>,
    clip_id: i64,
    options: DittoImportOptions,
) -> Result<CollectedFormatRows, DittoImportError> {
    let mut collected = CollectedFormatRows {
        format_rows: Vec::new(),
        rich_format_rows: Vec::new(),
        had_any_data_row: false,
    };
    let mut rows = data_meta_stmt.query([clip_id]).map_err(map_sqlite_error)?;
    while let Some(row) = rows.next().map_err(map_sqlite_error)? {
        let rowid: i64 = row.get(0).map_err(map_sqlite_error)?;
        let fmt_str: String = row.get(1).map_err(map_sqlite_error)?;
        let byte_len_i64: i64 = row.get(2).map_err(map_sqlite_error)?;
        let byte_len = usize::try_from(byte_len_i64.max(0)).unwrap_or(usize::MAX);
        if let Some(fmt) = DittoFormat::parse(&fmt_str) {
            collected.had_any_data_row = true;
            if (fmt.is_text() && !options.include_text)
                || (fmt.is_image() && !options.include_images)
            {
                continue;
            }
            if byte_len > 0 {
                collected.format_rows.push((fmt, rowid, byte_len));
            }
        } else if let Some(rich) = DittoRichFormat::parse(&fmt_str) {
            // Supplementary formats do not count as a primary payload; a clip
            // with only rich rows still falls back to `mText` below.
            if options.include_text && byte_len > 0 {
                collected.rich_format_rows.push((rich, rowid, byte_len));
            }
        } else {
            collected.had_any_data_row = true;
        }
    }
    Ok(collected)
}

fn decode_clip_payload(
    data_meta_stmt: &mut rusqlite::Statement<'_>,
    data_blob_stmt: &mut rusqlite::Statement<'_>,
    clip: &ClipHeaderRow,
    options: DittoImportOptions,
) -> Result<ClipDecodeOutcome, DittoImportError> {
    let collected = collect_format_rows(data_meta_stmt, clip.id, options)?;
    let mut format_rows = collected.format_rows;
    let rich_format_rows = collected.rich_format_rows;
    let had_any_data_row = collected.had_any_data_row;

    format_rows.sort_by_key(|(fmt, _, _)| fmt.priority());

    let mut saw_corrupt_or_oversized = false;
    for (fmt, rowid, byte_len) in format_rows {
        if byte_len > fmt.max_blob_bytes() {
            saw_corrupt_or_oversized = true;
            continue;
        }
        let blob: Vec<u8> = data_blob_stmt
            .query_row([rowid], |row| row.get(0))
            .unwrap_or_default();
        if blob.is_empty() {
            continue;
        }
        match decode_format_blob(fmt, &blob) {
            Some(mut payload) => {
                if let DittoPayload::Text { formats, .. } = &mut payload {
                    *formats = decode_rich_formats(data_blob_stmt, &rich_format_rows);
                }
                return Ok(ClipDecodeOutcome::Payload(payload));
            }
            None => saw_corrupt_or_oversized = true,
        }
    }

    if !had_any_data_row && options.include_text {
        let text = clip.fallback_text.trim_end_matches('\0');
        if !text.is_empty() {
            if text.len() > MAX_TEXT_BYTES {
                return Ok(ClipDecodeOutcome::SkippedOversizedOrCorrupt);
            }
            return Ok(ClipDecodeOutcome::Payload(DittoPayload::Text {
                text: text.to_string(),
                formats: decode_rich_formats(data_blob_stmt, &rich_format_rows),
            }));
        }
    }

    if saw_corrupt_or_oversized {
        Ok(ClipDecodeOutcome::SkippedOversizedOrCorrupt)
    } else {
        Ok(ClipDecodeOutcome::SkippedUnsupported)
    }
}

/// Reads and validates any supplementary RTF/HTML blobs for a text clip.
/// Invalid, oversized, or unreadable formats are dropped individually.
fn decode_rich_formats(
    data_blob_stmt: &mut rusqlite::Statement<'_>,
    rich_rows: &[(DittoRichFormat, i64, usize)],
) -> crate::platform::ClipboardFormats {
    let mut formats = crate::platform::ClipboardFormats::default();
    for &(rich, rowid, byte_len) in rich_rows {
        if byte_len == 0 || byte_len > crate::platform::MAX_FORMATTED_BYTES {
            continue;
        }
        let Ok(blob) = data_blob_stmt.query_row([rowid], |row| row.get::<_, Vec<u8>>(0)) else {
            continue;
        };
        match rich {
            DittoRichFormat::Rtf if formats.rtf.is_none() => formats.rtf = Some(blob),
            DittoRichFormat::Html if formats.html.is_none() => formats.html = Some(blob),
            DittoRichFormat::Rtf | DittoRichFormat::Html => {}
        }
    }
    crate::platform::sanitize_formats(formats)
}

fn decode_format_blob(fmt: DittoFormat, blob: &[u8]) -> Option<DittoPayload> {
    match fmt {
        DittoFormat::UnicodeText => {
            // Quick pre-check: UTF-16LE takes at least 2 bytes per ASCII char.
            if blob.len() > MAX_TEXT_BYTES.saturating_mul(4) {
                return None;
            }
            let text = decode_utf16le_nul_terminated(blob)?;
            if text.is_empty() || text.len() > MAX_TEXT_BYTES {
                return None;
            }
            Some(DittoPayload::Text {
                text,
                formats: crate::platform::ClipboardFormats::default(),
            })
        }
        DittoFormat::AnsiText => {
            if blob.len() > MAX_TEXT_BYTES {
                return None;
            }
            let text = decode_cf_text(blob);
            if text.is_empty() || text.len() > MAX_TEXT_BYTES {
                return None;
            }
            Some(DittoPayload::Text {
                text,
                formats: crate::platform::ClipboardFormats::default(),
            })
        }
        DittoFormat::Png => {
            let (width, height) = media::png_dimensions_within_bounds(blob)?;
            Some(DittoPayload::Image {
                width,
                height,
                png_bytes: blob.to_vec(),
            })
        }
        DittoFormat::Dib | DittoFormat::DibV5 => {
            let (width, height, png_bytes) = media::dib_to_png(blob).ok()?;
            Some(DittoPayload::Image {
                width,
                height,
                png_bytes,
            })
        }
    }
}

/// Decodes a UTF-16LE byte slice (stripping any trailing NUL `0x0000` code units).
fn decode_utf16le_nul_terminated(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 2 {
        return None;
    }
    let mut units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&pair| u16::from_le_bytes(pair))
        .collect();
    if let Some(nul_pos) = units.iter().position(|&u| u == 0) {
        units.truncate(nul_pos);
    }
    let decoded = String::from_utf16_lossy(&units);
    Some(decoded)
}

/// Decodes a NUL-terminated `CF_TEXT` byte slice, using UTF-8 if valid or Windows-1252 otherwise.
fn decode_cf_text(bytes: &[u8]) -> String {
    // Windows-1252 (CP1252) decoding for 0x80..=0x9F; 0x00..=0x7F and 0xA0..=0xFF map 1:1 to Unicode.
    const CP1252_HIGH: [char; 32] = [
        '\u{20AC}', '\u{FFFD}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}',
        '\u{2021}', '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{FFFD}',
        '\u{017D}', '\u{FFFD}', '\u{FFFD}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}',
        '\u{2022}', '\u{2013}', '\u{2014}', '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}',
        '\u{0153}', '\u{FFFD}', '\u{017E}', '\u{0178}',
    ];

    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    let slice = &bytes[..end];
    if let Ok(utf8) = std::str::from_utf8(slice) {
        return utf8.to_string();
    }
    let mut out = String::with_capacity(slice.len());
    for &b in slice {
        if (0x80..=0x9F).contains(&b) {
            out.push(CP1252_HIGH[usize::from(b - 0x80)]);
        } else {
            out.push(char::from(b));
        }
    }
    out
}

fn format_epoch_local(epoch_secs: i64) -> String {
    let ts = if epoch_secs > 0 {
        Timestamp::from_second(epoch_secs).unwrap_or_else(|_| Timestamp::now())
    } else {
        Timestamp::now()
    };
    jiff::ZonedDateTime::new(ts, TimeZone::system())
        .strftime("%Y-%m-%d %H:%M:%S")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::ItemKind;
    use std::io::Cursor;

    fn create_modern_ditto_db(path: &Path) -> Connection {
        let conn = Connection::open(path).expect("create synthetic Ditto.db");
        conn.execute_batch(
            "CREATE TABLE Main(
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
            );",
        )
        .expect("create Ditto tables");
        conn
    }

    fn utf16le_nul(s: &str) -> Vec<u8> {
        let mut out = Vec::with_capacity((s.len() + 1) * 2);
        for u in s.encode_utf16() {
            out.extend_from_slice(&u.to_le_bytes());
        }
        out.extend_from_slice(&0_u16.to_le_bytes());
        out
    }

    fn sample_png_2x2() -> Vec<u8> {
        let rgba = [
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 255,
        ];
        media::rgba_to_png(2, 2, &rgba).expect("encode 2x2 png")
    }

    fn sample_dib_2x2() -> Vec<u8> {
        let img = image::RgbaImage::from_raw(
            2,
            2,
            vec![
                10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 100, 110, 120, 255,
            ],
        )
        .expect("rgba");
        let mut bmp_bytes = Vec::new();
        img.write_to(&mut Cursor::new(&mut bmp_bytes), image::ImageFormat::Bmp)
            .expect("encode bmp");
        // Strip the 14-byte BITMAPFILEHEADER to match Windows CF_DIB.
        bmp_bytes[14..].to_vec()
    }

    fn open_test_vault(dir: &Path) -> Database {
        Database::open(
            &dir.join("vault.db"),
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        )
        .expect("open test vault")
    }

    #[test]
    fn rejects_older_ditto_schema() {
        let dir = tempfile::tempdir().expect("tempdir");
        let ditto_path = dir.path().join("OldDitto.db");
        let conn = Connection::open(&ditto_path).expect("open");
        // Older Ditto schema missing stickyClipOrder
        conn.execute_batch(
            "CREATE TABLE Main(lID INTEGER PRIMARY KEY, lDate INTEGER, mText TEXT);
             CREATE TABLE Data(lID INTEGER PRIMARY KEY, lParentID INTEGER, strClipBoardFormat TEXT, ooData BLOB);",
        )
        .expect("create legacy schema");
        drop(conn);

        let err = scan_ditto_db(&ditto_path).expect_err("should reject older schema");
        assert_eq!(err, DittoImportError::UnsupportedSchema);
    }

    #[test]
    fn decodes_cf_text_cp1252_french_accents() {
        // "Café €" in Windows-1252: 0x43 0x61 0x66 0xE9 0x20 0x80 0x00
        let raw = [0x43, 0x61, 0x66, 0xE9, 0x20, 0x80, 0x00];
        assert_eq!(decode_cf_text(&raw), "Café €");
    }

    fn seed_sample_ditto_db(ditto_path: &Path) {
        let conn = create_modern_ditto_db(ditto_path);

        // Nested groups: Work (id=1) -> SQL (id=2)
        conn.execute(
            "INSERT INTO Main (lID, lDate, mText, bIsGroup, lParentID) VALUES (1, 1000, 'Work', 1, 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO Main (lID, lDate, mText, bIsGroup, lParentID) VALUES (2, 1001, 'SQL', 1, 1)",
            [],
        )
        .unwrap();

        // Clip 10 (oldest): CF_UNICODETEXT, grouped in Work / SQL, sticky + QuickPasteText
        conn.execute(
            "INSERT INTO Main (lID, lDate, mText, lDontAutoDelete, bIsGroup, lParentID, QuickPasteText, stickyClipOrder)
             VALUES (10, 1700000100, 'preview', 1, 0, 2, 'my-query', 1.0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO Data (lParentID, strClipBoardFormat, ooData) VALUES (10, 'CF_UNICODETEXT', ?1)",
            [utf16le_nul("SELECT * FROM users;")],
        )
        .unwrap();

        // Clip 11: CF_TEXT secret (auto-masked)
        let fake_token = "ghp_1234567890abcdefghijklmnopqrstuvwxyz1234";
        conn.execute(
            "INSERT INTO Main (lID, lDate, mText, lDontAutoDelete, bIsGroup, lParentID, QuickPasteText, stickyClipOrder)
             VALUES (11, 1700000200, 'tok', 0, 0, 0, '', 0.0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO Data (lParentID, strClipBoardFormat, ooData) VALUES (11, 'CF_TEXT', ?1)",
            [fake_token.as_bytes()],
        )
        .unwrap();

        // Clip 12: PNG image
        conn.execute(
            "INSERT INTO Main (lID, lDate, mText, lDontAutoDelete, bIsGroup, lParentID, QuickPasteText, stickyClipOrder)
             VALUES (12, 1700000300, 'png', 0, 0, 0, '', 0.0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO Data (lParentID, strClipBoardFormat, ooData) VALUES (12, 'PNG', ?1)",
            [sample_png_2x2()],
        )
        .unwrap();

        // Clip 13: CF_DIB screenshot (BMP without 14-byte header)
        conn.execute(
            "INSERT INTO Main (lID, lDate, mText, lDontAutoDelete, bIsGroup, lParentID, QuickPasteText, stickyClipOrder)
             VALUES (13, 1700000400, 'dib', 0, 0, 0, '', 0.0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO Data (lParentID, strClipBoardFormat, ooData) VALUES (13, 'CF_DIB', ?1)",
            [sample_dib_2x2()],
        )
        .unwrap();

        // Clip 14 (newest): fallback mText with no Data rows
        conn.execute(
            "INSERT INTO Main (lID, lDate, mText, lDontAutoDelete, bIsGroup, lParentID, QuickPasteText, stickyClipOrder)
             VALUES (14, 1700000500, 'Fallback only text', 0, 0, 0, '', 0.0)",
            [],
        )
        .unwrap();
    }

    #[test]
    fn scan_and_import_modern_ditto_db_full_pipeline() {
        let dir = tempfile::tempdir().expect("tempdir");
        let ditto_path = dir.path().join("Ditto.db");
        seed_sample_ditto_db(&ditto_path);

        // 1. Scan
        let scan = scan_ditto_db(&ditto_path).expect("scan");
        assert_eq!(scan.group_count, 2);
        assert_eq!(scan.total_clips, 5);
        assert_eq!(scan.text_clips, 3);
        assert_eq!(scan.image_clips, 2);
        assert_eq!(scan.sticky_clips, 1);
        assert_eq!(
            scan.estimate_for(DittoImportScope::StickyAndGrouped)
                .text_clips,
            1
        );

        // 2. Import into test vault
        let vault = open_test_vault(dir.path());
        vault.insert("Existing clip").expect("seed existing");

        let mut progress_calls = 0;
        let cancel = AtomicBool::new(false);
        let summary = import_ditto_db(
            &ditto_path,
            &vault,
            DittoImportOptions::default(),
            &cancel,
            |_| {
                progress_calls += 1;
            },
        )
        .expect("import");

        assert!(progress_calls > 0);
        assert_eq!(summary.imported_text, 3);
        assert_eq!(summary.imported_images, 2);
        assert_eq!(summary.secrets_masked, 1);
        assert_eq!(summary.duplicates_skipped, 0);
        assert_eq!(summary.skipped_oversized_or_corrupt, 0);

        // Verify order: newest Ditto clip at top, existing clip at bottom, source_app = "Ditto"
        let recent = vault.get_recent(20, None).expect("recent");
        assert_eq!(recent.len(), 6);
        assert_eq!(recent[0].content, "Fallback only text");
        assert_eq!(recent[0].source_app.as_deref(), Some("Ditto"));
        assert_eq!(recent[1].kind, ItemKind::Image);
        assert_eq!(recent[1].width, Some(2));
        assert_eq!(recent[1].height, Some(2));
        assert_eq!(recent[1].source_app.as_deref(), Some("Ditto"));
        assert_eq!(recent[2].kind, ItemKind::Image);
        assert_eq!(recent[3].kind, ItemKind::Secret);
        assert_eq!(recent[4].content, "SELECT * FROM users;");
        assert!(recent[4].is_pinned);
        assert_eq!(recent[4].label.as_deref(), Some("my-query"));
        assert_eq!(recent[4].notes.as_deref(), Some("Ditto group: Work / SQL"));
        assert_eq!(recent[5].content, "Existing clip");

        // 3. Re-importing same DB skips all 5 as duplicates
        let second = import_ditto_db(
            &ditto_path,
            &vault,
            DittoImportOptions::default(),
            &cancel,
            |_| {},
        )
        .unwrap();
        assert_eq!(second.total_imported(), 0);
        assert_eq!(second.duplicates_skipped, 5);
    }

    #[test]
    fn imports_rich_text_formats_and_drops_them_for_secrets() {
        let dir = tempfile::tempdir().expect("tempdir");
        let ditto_path = dir.path().join("RichDitto.db");
        let rtf = br"{\rtf1\ansi styled text}".to_vec();
        let html = b"<html><body><b>styled text</b></body></html>".to_vec();
        {
            let conn = create_modern_ditto_db(&ditto_path);

            // Clip 20: plain text + RTF + HTML representations.
            conn.execute(
                "INSERT INTO Main (lID, lDate, mText, lDontAutoDelete, bIsGroup, lParentID, QuickPasteText, stickyClipOrder)
                 VALUES (20, 1700000100, 'styled text', 0, 0, 0, '', 0.0)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO Data (lParentID, strClipBoardFormat, ooData) VALUES (20, 'CF_UNICODETEXT', ?1)",
                [utf16le_nul("styled text")],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO Data (lParentID, strClipBoardFormat, ooData) VALUES (20, 'Rich Text Format', ?1)",
                [rtf.clone()],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO Data (lParentID, strClipBoardFormat, ooData) VALUES (20, 'HTML Format', ?1)",
                [html.clone()],
            )
            .unwrap();

            // Clip 21 (newest): secret text that also carries RTF/HTML must drop formats.
            let secret_like = ["AKIA", "IOSFODNN7EXAMPLE"].concat();
            conn.execute(
                "INSERT INTO Main (lID, lDate, mText, lDontAutoDelete, bIsGroup, lParentID, QuickPasteText, stickyClipOrder)
                 VALUES (21, 1700000200, 'secret', 0, 0, 0, '', 0.0)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO Data (lParentID, strClipBoardFormat, ooData) VALUES (21, 'CF_TEXT', ?1)",
                [secret_like.as_bytes().to_vec()],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO Data (lParentID, strClipBoardFormat, ooData) VALUES (21, 'Rich Text Format', ?1)",
                [rtf],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO Data (lParentID, strClipBoardFormat, ooData) VALUES (21, 'HTML Format', ?1)",
                [html.clone()],
            )
            .unwrap();
        }

        let vault = open_test_vault(dir.path());
        let cancel = AtomicBool::new(false);
        let summary = import_ditto_db(
            &ditto_path,
            &vault,
            DittoImportOptions::default(),
            &cancel,
            |_| {},
        )
        .expect("import");
        assert_eq!(summary.imported_text, 2);
        assert_eq!(summary.secrets_masked, 1);

        let recent = vault.get_recent(10, None).expect("recent");
        assert_eq!(recent.len(), 2);

        // Newest (secret) item has no stored formats.
        assert_eq!(recent[0].kind, ItemKind::Secret);
        assert!(!recent[0].has_formatted_text);
        assert!(vault
            .formatted_text_for_item(recent[0].id)
            .unwrap()
            .is_none());

        // Styled item keeps both representations verbatim.
        assert_eq!(recent[1].kind, ItemKind::Text);
        assert_eq!(recent[1].content, "styled text");
        assert!(recent[1].has_formatted_text);
        let stored = vault
            .formatted_text_for_item(recent[1].id)
            .unwrap()
            .expect("stored formats");
        assert_eq!(stored.rtf, Some(br"{\rtf1\ansi styled text}".to_vec()));
        assert_eq!(stored.html, Some(html));
    }

    #[test]
    fn group_cycle_does_not_infinite_loop() {
        let dir = tempfile::tempdir().expect("tempdir");
        let ditto_path = dir.path().join("CycleDitto.db");
        let conn = create_modern_ditto_db(&ditto_path);
        conn.execute(
            "INSERT INTO Main (lID, lDate, mText, bIsGroup, lParentID) VALUES (1, 1000, 'A', 1, 2)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO Main (lID, lDate, mText, bIsGroup, lParentID) VALUES (2, 1001, 'B', 1, 1)",
            [],
        )
        .unwrap();
        let paths = load_group_paths(&conn).expect("load_group_paths");
        assert_eq!(paths.get(&1).map(String::as_str), Some("B / A"));
    }

    #[test]
    fn format_parsing_and_text_decoders() {
        assert_eq!(
            DittoFormat::parse("CF_UNICODETEXT"),
            Some(DittoFormat::UnicodeText)
        );
        assert_eq!(DittoFormat::parse(" 13 "), Some(DittoFormat::UnicodeText));
        assert_eq!(DittoFormat::parse("cf_text"), Some(DittoFormat::AnsiText));
        assert_eq!(DittoFormat::parse("1"), Some(DittoFormat::AnsiText));
        assert_eq!(DittoFormat::parse("PNG"), Some(DittoFormat::Png));
        assert_eq!(DittoFormat::parse("image/png"), Some(DittoFormat::Png));
        assert_eq!(DittoFormat::parse("8"), Some(DittoFormat::Dib));
        assert_eq!(DittoFormat::parse("17"), Some(DittoFormat::DibV5));
        assert_eq!(DittoFormat::parse("CF_HDROP"), None);

        assert_eq!(
            DittoRichFormat::parse("Rich Text Format"),
            Some(DittoRichFormat::Rtf)
        );
        assert_eq!(
            DittoRichFormat::parse("  html format "),
            Some(DittoRichFormat::Html)
        );
        assert_eq!(DittoRichFormat::parse("CF_HDROP"), None);

        assert_eq!(DittoFormat::AnsiText.max_blob_bytes(), MAX_TEXT_BYTES);
        assert_eq!(
            DittoFormat::UnicodeText.max_blob_bytes(),
            MAX_TEXT_BYTES * 4
        );

        // UTF-8 fast path + NUL trim
        assert_eq!(
            decode_cf_text(b"hello \xF0\x9F\x94\x90\0ignored"),
            "hello 🔐"
        );
        // UTF-16LE with NUL terminator and odd trailing byte
        let mut utf16 = utf16le_nul("Hi!");
        utf16.push(0xAA);
        assert_eq!(
            decode_utf16le_nul_terminated(&utf16).as_deref(),
            Some("Hi!")
        );
    }

    #[test]
    fn scan_estimate_bytes_and_counts() {
        let est = DittoScopeEstimate {
            text_clips: 4,
            image_clips: 2,
            sticky_text_bytes: 100,
            unpinned_text_bytes: 200,
            sticky_image_bytes: 300,
            unpinned_image_bytes: 400,
        };
        let mut opts = DittoImportOptions::default();
        assert_eq!(est.selected_clip_count(opts), 6);
        assert_eq!(est.estimated_unpinned_bytes(opts), 600);

        opts.pin_sticky = false;
        assert_eq!(est.estimated_unpinned_bytes(opts), 1_000);

        opts.include_images = false;
        assert_eq!(est.selected_clip_count(opts), 4);
        assert_eq!(est.estimated_unpinned_bytes(opts), 300);
    }

    #[test]
    fn skips_oversized_corrupt_and_unsupported_clips() {
        let dir = tempfile::tempdir().expect("tempdir");
        let ditto_path = dir.path().join("EdgeDitto.db");
        let conn = create_modern_ditto_db(&ditto_path);

        // Clip 1: oversized CF_TEXT (> MAX_TEXT_BYTES)
        let huge_text = vec![b'a'; MAX_TEXT_BYTES + 16];
        conn.execute(
            "INSERT INTO Main (lID, lDate, mText, bIsGroup, lParentID) VALUES (1, 100, 'huge', 0, 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO Data (lParentID, strClipBoardFormat, ooData) VALUES (1, 'CF_TEXT', ?1)",
            [huge_text],
        )
        .unwrap();

        // Clip 2: corrupt PNG
        conn.execute(
            "INSERT INTO Main (lID, lDate, mText, bIsGroup, lParentID) VALUES (2, 200, 'badpng', 0, 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO Data (lParentID, strClipBoardFormat, ooData) VALUES (2, 'PNG', ?1)",
            [b"not-a-png".as_slice()],
        )
        .unwrap();

        // Clip 3: unsupported-only format (CF_HDROP) with empty mText
        conn.execute(
            "INSERT INTO Main (lID, lDate, mText, bIsGroup, lParentID) VALUES (3, 300, '', 0, 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO Data (lParentID, strClipBoardFormat, ooData) VALUES (3, 'CF_HDROP', ?1)",
            [b"C:\\test.txt".as_slice()],
        )
        .unwrap();
        drop(conn);

        let scan = scan_ditto_db(&ditto_path).expect("scan");
        assert_eq!(scan.total_clips, 2);

        let vault = open_test_vault(dir.path());
        let cancel = AtomicBool::new(false);
        let summary = import_ditto_db(
            &ditto_path,
            &vault,
            DittoImportOptions::default(),
            &cancel,
            |_| {},
        )
        .expect("import");
        assert_eq!(summary.total_imported(), 0);
        assert_eq!(summary.skipped_oversized_or_corrupt, 2);
        assert_eq!(summary.skipped_unsupported_format, 1);
    }

    #[test]
    fn options_filtering_and_cancellation() {
        let dir = tempfile::tempdir().expect("tempdir");
        let ditto_path = dir.path().join("OptsDitto.db");
        seed_sample_ditto_db(&ditto_path);
        let vault = open_test_vault(dir.path());

        // Pre-set cancel flag -> imports nothing.
        let cancelled = AtomicBool::new(true);
        let cancelled_summary = import_ditto_db(
            &ditto_path,
            &vault,
            DittoImportOptions::default(),
            &cancelled,
            |_| {},
        )
        .expect("cancelled import");
        assert_eq!(cancelled_summary.total_imported(), 0);

        // StickyAndGrouped + images only + pin_sticky=false + preserve_metadata=false
        let active = AtomicBool::new(false);
        let opts = DittoImportOptions {
            scope: DittoImportScope::StickyAndGrouped,
            include_text: true,
            include_images: false,
            pin_sticky: false,
            preserve_metadata: false,
        };
        let summary = import_ditto_db(&ditto_path, &vault, opts, &active, |_| {}).expect("import");
        assert_eq!(summary.imported_text, 1);
        assert_eq!(summary.imported_images, 0);

        let recent = vault.get_recent(10, None).expect("recent");
        assert_eq!(recent.len(), 1);
        assert!(!recent[0].is_pinned);
        assert_eq!(recent[0].label, None);
        assert_eq!(recent[0].notes, None);
    }

    #[test]
    fn last500_scan_and_import_count_parity_with_unsupported_rows() {
        let dir = tempfile::tempdir().expect("tempdir");
        let ditto_path = dir.path().join("ParityDitto.db");
        let conn = create_modern_ditto_db(&ditto_path);

        // Seed 502 clips: newest 500 include 10 unsupported CF_HDROP rows with empty mText.
        // Scan and import must agree on how many supported clips fall within the newest 500 raw rows.
        for i in 1_i64..=502 {
            let is_hdrop = i > 492;
            let mtext = if is_hdrop { "" } else { "ok" };
            conn.execute(
                "INSERT INTO Main (lID, lDate, mText, bIsGroup, lParentID) VALUES (?1, ?2, ?3, 0, 0)",
                rusqlite::params![i, 1_700_000_000 + i, mtext],
            )
            .unwrap();
            let fmt = if is_hdrop { "CF_HDROP" } else { "CF_TEXT" };
            let payload = format!("clip-{i}");
            conn.execute(
                "INSERT INTO Data (lParentID, strClipBoardFormat, ooData) VALUES (?1, ?2, ?3)",
                rusqlite::params![i, fmt, payload.as_bytes()],
            )
            .unwrap();
        }
        drop(conn);

        let scan = scan_ditto_db(&ditto_path).expect("scan");
        let est = scan.estimate_for(DittoImportScope::Last500);
        assert_eq!(est.text_clips, 490);

        let vault = open_test_vault(dir.path());
        let cancel = AtomicBool::new(false);
        let summary = import_ditto_db(
            &ditto_path,
            &vault,
            DittoImportOptions {
                scope: DittoImportScope::Last500,
                ..DittoImportOptions::default()
            },
            &cancel,
            |_| {},
        )
        .expect("import");
        assert_eq!(summary.imported_text, est.text_clips);
        assert_eq!(summary.skipped_unsupported_format, 10);
    }
}
