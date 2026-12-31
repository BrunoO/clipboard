use jiff::ZonedDateTime;
use rusqlite::{params, Connection, OptionalExtension, Result};
use std::fmt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Represents the type of clipboard content.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ItemKind {
    #[default]
    Text,
    Image,
    Files,
    Url,
    Code,
    Color,
    Secret,
}

/// Returns true if the string is a valid HTTP or HTTPS URL with a host.
pub(crate) fn is_valid_url(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        if let Ok(parsed) = url::Url::parse(trimmed) {
            return parsed.has_host();
        }
    }
    false
}

/// Represents a single clipboard record in history.
#[derive(Default, Clone)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "history row flags mirror independent persisted columns"
)]
pub(crate) struct ClipboardItem {
    pub(crate) id: i64,
    pub(crate) kind: ItemKind,
    pub(crate) content: String,
    pub(crate) width: Option<u32>,
    pub(crate) height: Option<u32>,
    pub(crate) created_at: String,
    pub(crate) embedded_colors: Vec<crate::color::ParsedColor>,
    pub(crate) file_refs: Vec<crate::files::FileRef>,
    pub(crate) label: Option<String>,
    pub(crate) notes: Option<String>,
    pub(crate) is_pinned: bool,
    pub(crate) is_excel: bool,
    /// Derived OCR text for image entries. Sensitive: inline preview is capped to a single line
    /// and suppressed whenever `ocr_looks_secret` is true.
    pub(crate) ocr_text: Option<String>,
    /// Precomputed secret-heuristic disclosure flag for `ocr_text` to avoid per-frame scans.
    pub(crate) ocr_looks_secret: bool,
    /// Derived QR payloads for image entries (decoded from the `qr_payloads` JSON column).
    pub(crate) qr_payloads: Vec<String>,
    /// Best-effort application that produced this entry (display name). Metadata, not content.
    pub(crate) source_app: Option<String>,
    /// Stable source identifier (bundle id / exe basename / `WM_CLASS`).
    pub(crate) source_app_id: Option<String>,
    /// Whether RTF and/or HTML representations were captured alongside the plain
    /// text (metadata only; the blobs are fetched on demand at copy time).
    pub(crate) has_formatted_text: bool,
}

impl fmt::Debug for ClipboardItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Redact secret content and derived image analysis so plaintext never enters debug logs.
        let content_summary: &str = if self.kind == ItemKind::Secret {
            "[redacted]"
        } else {
            &self.content
        };
        let ocr_summary = self.ocr_text.as_ref().map(|_| "[redacted]");
        let qr_summary = format!("[redacted; {} payload(s)]", self.qr_payloads.len());
        f.debug_struct("ClipboardItem")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .field("content", &content_summary)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("created_at", &self.created_at)
            .field("embedded_colors", &self.embedded_colors)
            .field("file_refs", &self.file_refs)
            .field("label", &self.label)
            .field("notes", &self.notes)
            .field("is_pinned", &self.is_pinned)
            .field("is_excel", &self.is_excel)
            .field("ocr_text", &ocr_summary)
            .field("ocr_looks_secret", &self.ocr_looks_secret)
            .field("qr_payloads", &qr_summary)
            .field("source_app", &self.source_app)
            .field("source_app_id", &self.source_app_id)
            .field("has_formatted_text", &self.has_formatted_text)
            .finish()
    }
}

impl ClipboardItem {
    /// Attempts to parse the item content as an HTTP/HTTPS URL.
    pub(crate) fn parsed_url(&self) -> Option<url::Url> {
        if matches!(
            self.kind,
            ItemKind::Image | ItemKind::Files | ItemKind::Secret
        ) {
            return None;
        }
        let trimmed = self.content.trim();
        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            if let Ok(u) = url::Url::parse(trimmed) {
                if u.has_host() {
                    return Some(u);
                }
            }
        }
        None
    }

    /// Extracts the host domain name (e.g. "github.com") if this item is a valid URL.
    pub(crate) fn url_host(&self) -> Option<String> {
        self.parsed_url()
            .and_then(|u| u.host_str().map(str::to_lowercase))
    }

    /// Detects if the item content is a recognized programming language or data format.
    pub(crate) fn code_language(&self) -> Option<crate::code::CodeLanguage> {
        if matches!(
            self.kind,
            ItemKind::Image | ItemKind::Files | ItemKind::Url | ItemKind::Color | ItemKind::Secret
        ) {
            return None;
        }
        crate::code::detect_code_language(&self.content)
    }

    /// Parses the item content as a color if recognized.
    pub(crate) fn parsed_color(&self) -> Option<crate::color::ParsedColor> {
        if matches!(
            self.kind,
            ItemKind::Image | ItemKind::Files | ItemKind::Url | ItemKind::Secret
        ) {
            return None;
        }
        crate::color::parse_color(&self.content)
    }

    /// Returns the precomputed file references when this entry is [`ItemKind::Files`].
    #[must_use]
    pub(crate) fn file_refs(&self) -> &[crate::files::FileRef] {
        &self.file_refs
    }

    /// Returns the precomputed distinct colors embedded within the text or code content.
    #[must_use]
    pub(crate) fn embedded_colors(&self) -> &[crate::color::ParsedColor] {
        &self.embedded_colors
    }
}

/// Failure modes for a full history clear.
#[derive(Debug)]
pub(crate) enum ClearError {
    /// Row deletion failed, so no history was removed.
    Delete(Box<rusqlite::Error>),
    /// Rows were removed, but secure compaction could not be completed.
    Compaction {
        vacuum: Option<Box<rusqlite::Error>>,
        wal_checkpoint: Option<Box<rusqlite::Error>>,
    },
}

impl fmt::Display for ClearError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Delete(error) => write!(f, "failed to delete clipboard history: {error}"),
            Self::Compaction {
                vacuum,
                wal_checkpoint,
            } => {
                write!(f, "history rows were deleted but secure compaction failed")?;
                if let Some(error) = vacuum {
                    write!(f, "; VACUUM: {error}")?;
                }
                if let Some(error) = wal_checkpoint {
                    write!(f, "; WAL checkpoint: {error}")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for ClearError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Delete(error) => Some(error.as_ref() as _),
            Self::Compaction {
                vacuum,
                wal_checkpoint,
            } => vacuum
                .as_ref()
                .or(wal_checkpoint.as_ref())
                .map(|error| error.as_ref() as _),
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PinnedImportSummary {
    pub(crate) added: usize,
    pub(crate) promoted: usize,
    pub(crate) already_pinned: usize,
    pub(crate) duplicate_inputs: usize,
}

/// Complete row snapshot of a single deleted `clipboard_history` entry for lossless Undo.
/// Content is wrapped in `Zeroizing` so deleted secrets are wiped from memory on drop.
pub(crate) struct DeletedItemSnapshot {
    pub(crate) id: i64,
    pub(crate) kind: String,
    pub(crate) content: zeroize::Zeroizing<String>,
    pub(crate) image_data: Option<Vec<u8>>,
    pub(crate) width: Option<u32>,
    pub(crate) height: Option<u32>,
    pub(crate) created_at: String,
    pub(crate) label: Option<String>,
    pub(crate) notes: Option<String>,
    pub(crate) is_pinned: bool,
    pub(crate) is_excel: bool,
    pub(crate) ocr_text: Option<String>,
    pub(crate) qr_payloads: Option<String>,
    pub(crate) index_state: i64,
    pub(crate) index_version: i64,
    pub(crate) index_failures: i64,
    pub(crate) indexed_at: Option<String>,
    pub(crate) source_app: Option<String>,
    pub(crate) source_app_id: Option<String>,
    pub(crate) content_rtf: Option<Vec<u8>>,
    pub(crate) content_html: Option<Vec<u8>>,
}

#[derive(Debug)]
pub(crate) enum PinnedImportError {
    TooManyCommands,
    CommandTooLarge,
    Database(rusqlite::Error),
}

impl std::fmt::Display for PinnedImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooManyCommands => write!(
                f,
                "The import exceeds the {}-command batch limit.",
                crate::shell_history::MAX_IMPORT_COMMANDS
            ),
            Self::CommandTooLarge => write!(f, "An imported command exceeds the size limit."),
            Self::Database(error) => write!(f, "Could not import pinned commands: {error}"),
        }
    }
}

impl std::error::Error for PinnedImportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Database(error) => Some(error),
            Self::TooManyCommands | Self::CommandTooLarge => None,
        }
    }
}

impl From<rusqlite::Error> for PinnedImportError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(error)
    }
}

/// Payload identity to ignore once in the background clipboard monitor.
/// Unified across all payload kinds so new clipboard types cannot bypass skip-loop suppression.
pub(crate) enum SkipCaptureTarget {
    Text(zeroize::Zeroizing<String>),
    Image(u64),
    Files(String),
}

/// Zero-allocation borrowed candidate checked by the monitor against a pending [`SkipCaptureTarget`].
pub(crate) enum SkipCaptureCandidate<'a> {
    Text(&'a str),
    Image(u64),
    Files(&'a str),
}

impl SkipCaptureTarget {
    fn matches(&self, candidate: &SkipCaptureCandidate<'_>) -> bool {
        match (self, candidate) {
            (Self::Text(expected), SkipCaptureCandidate::Text(actual)) => {
                expected.as_str() == *actual
            }
            (Self::Image(expected), SkipCaptureCandidate::Image(actual)) => expected == actual,
            (Self::Files(expected), SkipCaptureCandidate::Files(actual)) => {
                expected.as_str() == *actual
            }
            _ => false,
        }
    }
}

/// Transient signal recorded whenever the clipboard monitor observes an exact
/// byte-for-byte duplicate of an existing history entry (either a consecutive
/// re-copy of the newest entry or a promotion of an older entry).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DuplicateCopyNotice {
    pub(crate) item_id: i64,
    pub(crate) repeat_count: u32,
}

/// Outcome of a deduplicating history insert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InsertOutcome {
    /// A brand-new entry was inserted with this ID.
    Inserted(i64),
    /// The content matched the most recent entry exactly; nothing was inserted.
    AlreadyMostRecent,
    /// The content matched an older entry, which was deleted and re-inserted at the top
    /// with this new ID (net entry count unchanged).
    Promoted(i64),
}

impl InsertOutcome {
    /// Maps the outcome to the legacy `Option<ID>` shape (`None` only for
    /// [`Self::AlreadyMostRecent`]).
    #[must_use]
    pub(crate) const fn into_option(self) -> Option<i64> {
        match self {
            Self::Inserted(id) | Self::Promoted(id) => Some(id),
            Self::AlreadyMostRecent => None,
        }
    }

    /// Builds the outcome for a completed insert given whether an older duplicate existed.
    #[must_use]
    pub(crate) const fn after_insert(new_id: i64, was_promoted: bool) -> Self {
        if was_promoted {
            Self::Promoted(new_id)
        } else {
            Self::Inserted(new_id)
        }
    }
}

struct DatabaseInner {
    conn: Mutex<Connection>,
    max_db_bytes: AtomicU64,
    ignore_concealed: AtomicBool,
    allow_rdp_concealed: AtomicBool,
    auto_detect_secrets: AtomicBool,
    record_source_app: AtomicBool,
    skip_capture: Mutex<Option<SkipCaptureTarget>>,
    last_duplicate_copy: Mutex<Option<DuplicateCopyNotice>>,
}

/// Thread-safe handle to the encrypted `SQLCipher` database.
#[derive(Clone)]
pub(crate) struct Database(Arc<DatabaseInner>);

impl std::fmt::Debug for Database {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Database").finish_non_exhaustive()
    }
}

/// Domain error type for database opening, authentication, and schema migration.
#[derive(Debug)]
pub(crate) enum DbOpenError {
    /// SQLite or `SQLCipher` error during connection, pragma, or query execution.
    Sqlite(rusqlite::Error),
    /// Schema migration failed for a column.
    Migration {
        sql: &'static str,
        source: rusqlite::Error,
    },
}

impl std::fmt::Display for DbOpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Sqlite(err) => write!(f, "Database open error: {err}"),
            Self::Migration { sql, source } => {
                write!(f, "Schema migration failed for `{sql}`: {source}")
            }
        }
    }
}

impl std::error::Error for DbOpenError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Sqlite(err) => Some(err),
            Self::Migration { source, .. } => Some(source),
        }
    }
}

impl From<rusqlite::Error> for DbOpenError {
    fn from(err: rusqlite::Error) -> Self {
        Self::Sqlite(err)
    }
}

type AnnotationMeta = (Option<String>, Option<String>, bool);

/// Derived image index bit: the QR decoder has been attempted for `index_version`.
pub(crate) const INDEX_STATE_QR_SETTLED: i64 = 1 << 0;
/// Derived image index bit: OCR has been attempted for `index_version`.
pub(crate) const INDEX_STATE_OCR_SETTLED: i64 = 1 << 1;
/// Current image analysis pipeline version. Bump to re-index existing images.
pub(crate) const IMAGE_INDEX_VERSION: i64 = 1;
/// Consecutive analysis failures after which a row is no longer auto-retried.
pub(crate) const MAX_INDEX_FAILURES: i64 = 3;

/// Snapshot of an image row's derived-index state, used by the background worker to
/// avoid re-running engines whose bits are already settled.
pub(crate) struct ImageIndexRow {
    pub(crate) ocr_text: Option<String>,
    pub(crate) qr_payloads: Vec<String>,
    pub(crate) index_state: i64,
    pub(crate) index_version: i64,
}

fn parse_qr_payloads(raw: Option<String>) -> Vec<String> {
    raw.and_then(|json| serde_json::from_str::<Vec<String>>(&json).ok())
        .unwrap_or_default()
}

/// Existing image metadata preserved when an identical image is re-copied.
#[derive(Default)]
struct ExistingImageMeta {
    label: Option<String>,
    notes: Option<String>,
    is_pinned: bool,
    ocr_text: Option<String>,
    qr_payloads: Option<String>,
    index_state: i64,
    index_version: i64,
    index_failures: i64,
    indexed_at: Option<String>,
    source_app: Option<String>,
    source_app_id: Option<String>,
}

fn normalize_annotation_field(value: Option<&str>) -> Option<String> {
    value.and_then(|s| {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    })
}

/// Returns `true` if the SQLite error represents an expected "duplicate column name" error
/// when running `ALTER TABLE` schema migrations on an already-migrated database.
fn is_duplicate_column_error(err: &rusqlite::Error) -> bool {
    if let rusqlite::Error::SqliteFailure(ffi_err, Some(msg)) = err {
        // SQLite uses generic SQLITE_ERROR (extended_code 1) for duplicate column additions,
        // with the error message prefixed by "duplicate column name".
        ffi_err.extended_code.get() == 1 && msg.starts_with("duplicate column name")
    } else {
        false
    }
}

impl Database {
    /// Opens or creates the SQLite database, unlocks it with the `SQLCipher` key,
    /// enables WAL mode for high performance concurrency, and initializes or migrates the schema.
    ///
    /// # Errors
    /// Returns [`DbOpenError`] if the file cannot be opened, the encryption key is rejected,
    /// or SQLite pragmas/schema initialization/migration fail.
    pub(crate) fn open(
        path: &Path,
        encryption_key: &str,
    ) -> std::result::Result<Self, DbOpenError> {
        let conn = Connection::open(path)?;

        // Apply SQLCipher encryption key
        // Using pragma_update ensures the key is passed safely into SQLCipher.
        conn.pragma_update(None, "key", encryption_key)?;

        // Verify the encryption key is valid by reading the sqlite master catalog.
        // If the key is incorrect or database is corrupted, this will fail immediately.
        let _test: i64 =
            conn.query_row("SELECT count(*) FROM sqlite_master", [], |row| row.get(0))?;

        // Wait up to 5 seconds if SQLite encounters a transient lock (e.g., WAL checkpoint
        // or another process briefly accessing the database).
        conn.busy_timeout(std::time::Duration::from_secs(5))?;

        // Enable WAL mode, normal synchronous writing, foreign keys, and secure_delete
        // so deleted rows/secrets are immediately zero-overwritten on disk.
        let _: String = conn.query_row("PRAGMA journal_mode = WAL;", [], |r| r.get(0))?;
        conn.execute_batch(
            "PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA secure_delete = ON;",
        )?;

        // Initialize schema
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS clipboard_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                kind TEXT NOT NULL DEFAULT 'text',
                content TEXT NOT NULL,
                image_data BLOB,
                width INTEGER,
                height INTEGER,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_clipboard_history_id ON clipboard_history(id DESC);
            CREATE INDEX IF NOT EXISTS idx_clipboard_history_kind_id ON clipboard_history(kind, id DESC);
            CREATE TABLE IF NOT EXISTS app_settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );",
        )?;

        // Graceful migration: ensure all columns exist if created with an older schema.
        // SQLite does not support `ALTER TABLE ... ADD COLUMN IF NOT EXISTS`, so duplicate-column
        // errors from already migrated schemas are filtered via `is_duplicate_column_error`.
        // Any unexpected migration failure immediately aborts `Database::open`.
        let has_legacy_in_vault = {
            let mut stmt = conn.prepare("PRAGMA table_info(clipboard_history)")?;
            let mut rows = stmt.query([])?;
            let mut found = false;
            while let Some(row) = rows.next()? {
                if row.get::<_, String>(1)? == "in_vault" {
                    found = true;
                    break;
                }
            }
            found
        };
        if has_legacy_in_vault {
            const RENAME_LEGACY_PIN_COLUMN: &str =
                "ALTER TABLE clipboard_history RENAME COLUMN in_vault TO is_pinned";
            conn.execute(RENAME_LEGACY_PIN_COLUMN, [])
                .map_err(|source| DbOpenError::Migration {
                    sql: RENAME_LEGACY_PIN_COLUMN,
                    source,
                })?;
        }

        for sql in [
            "ALTER TABLE clipboard_history ADD COLUMN kind TEXT NOT NULL DEFAULT 'text'",
            "ALTER TABLE clipboard_history ADD COLUMN image_data BLOB",
            "ALTER TABLE clipboard_history ADD COLUMN width INTEGER",
            "ALTER TABLE clipboard_history ADD COLUMN height INTEGER",
            "ALTER TABLE clipboard_history ADD COLUMN label TEXT",
            "ALTER TABLE clipboard_history ADD COLUMN notes TEXT",
            "ALTER TABLE clipboard_history ADD COLUMN is_pinned INTEGER NOT NULL DEFAULT 0",
            "ALTER TABLE clipboard_history ADD COLUMN is_excel INTEGER NOT NULL DEFAULT 0",
            "ALTER TABLE clipboard_history ADD COLUMN ocr_text TEXT",
            "ALTER TABLE clipboard_history ADD COLUMN qr_payloads TEXT",
            "ALTER TABLE clipboard_history ADD COLUMN index_state INTEGER NOT NULL DEFAULT 0",
            "ALTER TABLE clipboard_history ADD COLUMN index_version INTEGER NOT NULL DEFAULT 0",
            "ALTER TABLE clipboard_history ADD COLUMN index_failures INTEGER NOT NULL DEFAULT 0",
            "ALTER TABLE clipboard_history ADD COLUMN indexed_at TEXT",
            "ALTER TABLE clipboard_history ADD COLUMN source_app TEXT",
            "ALTER TABLE clipboard_history ADD COLUMN source_app_id TEXT",
            "ALTER TABLE clipboard_history ADD COLUMN content_rtf BLOB",
            "ALTER TABLE clipboard_history ADD COLUMN content_html BLOB",
        ] {
            if let Err(e) = conn.execute(sql, []) {
                if !is_duplicate_column_error(&e) {
                    return Err(DbOpenError::Migration { sql, source: e });
                }
            }
        }
        conn.execute_batch(
            "DROP INDEX IF EXISTS idx_clipboard_history_in_vault;
             CREATE INDEX IF NOT EXISTS idx_clipboard_history_pinned ON clipboard_history(is_pinned, id DESC);
             CREATE INDEX IF NOT EXISTS idx_clipboard_history_content_kind ON clipboard_history(content, kind);
             CREATE INDEX IF NOT EXISTS idx_clipboard_history_image_dims ON clipboard_history(width, height) WHERE kind = 'image';
             CREATE INDEX IF NOT EXISTS idx_clipboard_history_image_index ON clipboard_history(index_version, id DESC) WHERE kind = 'image';",
        )?;

        Ok(Self(Arc::new(DatabaseInner {
            conn: Mutex::new(conn),
            max_db_bytes: AtomicU64::new(100 * 1024 * 1024),
            ignore_concealed: AtomicBool::new(true),
            allow_rdp_concealed: AtomicBool::new(true),
            auto_detect_secrets: AtomicBool::new(true),
            record_source_app: AtomicBool::new(true),
            skip_capture: Mutex::new(None),
            last_duplicate_copy: Mutex::new(None),
        })))
    }

    /// Acquires the database mutex, recovering from poison if a previous thread panicked.
    fn lock_conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.0.conn.lock().unwrap_or_else(|poisoned| {
            crate::logging::log_message("WARN", "Database mutex recovered from poison");
            poisoned.into_inner()
        })
    }

    /// Acquires the skip-capture mutex, recovering from poison if a previous thread panicked.
    fn lock_skip_capture(&self) -> std::sync::MutexGuard<'_, Option<SkipCaptureTarget>> {
        self.0.skip_capture.lock().unwrap_or_else(|poisoned| {
            crate::logging::log_message("WARN", "Skip-capture mutex recovered from poison");
            poisoned.into_inner()
        })
    }

    fn lock_duplicate_copy(&self) -> std::sync::MutexGuard<'_, Option<DuplicateCopyNotice>> {
        self.0
            .last_duplicate_copy
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Records that the latest clipboard copy was byte-for-byte identical to `item_id`.
    pub(crate) fn record_duplicate_copy(&self, item_id: i64) {
        let mut guard = self.lock_duplicate_copy();
        let next_count = match *guard {
            Some(prev) if prev.item_id == item_id => prev.repeat_count.saturating_add(1),
            _ => 1,
        };
        *guard = Some(DuplicateCopyNotice {
            item_id,
            repeat_count: next_count,
        });
    }

    /// Clears the transient duplicate-copy badge (called when a distinct new item is captured).
    pub(crate) fn clear_duplicate_copy(&self) {
        *self.lock_duplicate_copy() = None;
    }

    /// Returns the most recent duplicate-copy notice, if any.
    #[must_use]
    pub(crate) fn last_duplicate_copy(&self) -> Option<DuplicateCopyNotice> {
        *self.lock_duplicate_copy()
    }

    /// Returns the ID of the newest history row, if the table is non-empty.
    pub(crate) fn latest_item_id(&self) -> Result<Option<i64>, rusqlite::Error> {
        let conn = self.lock_conn();
        conn.query_row(
            "SELECT id FROM clipboard_history ORDER BY id DESC LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()
    }

    /// Sets the maximum unpinned storage budget in bytes (`0` = Unlimited).
    pub(crate) fn set_max_db_bytes(&self, max_bytes: u64) {
        self.0.max_db_bytes.store(max_bytes, Ordering::Relaxed);
    }

    /// Retrieves the current maximum unpinned storage budget in bytes.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn max_db_bytes(&self) -> u64 {
        self.0.max_db_bytes.load(Ordering::Relaxed)
    }

    /// Sets whether to ignore concealed clipboard data from password managers.
    pub(crate) fn set_ignore_concealed(&self, ignore: bool) {
        self.0.ignore_concealed.store(ignore, Ordering::Relaxed);
    }

    /// Checks whether to ignore concealed clipboard data.
    #[must_use]
    pub(crate) fn ignore_concealed(&self) -> bool {
        self.0.ignore_concealed.load(Ordering::Relaxed)
    }

    /// Sets whether Remote Desktop clients are exempted from concealed-marker skipping.
    pub(crate) fn set_allow_rdp_concealed(&self, allow: bool) {
        self.0.allow_rdp_concealed.store(allow, Ordering::Relaxed);
    }

    /// Checks whether Remote Desktop clients are exempted from concealed-marker skipping.
    #[must_use]
    pub(crate) fn allow_rdp_concealed(&self) -> bool {
        self.0.allow_rdp_concealed.load(Ordering::Relaxed)
    }

    /// Sets whether to automatically classify likely secrets/API keys as `secret`.
    pub(crate) fn set_auto_detect_secrets(&self, enabled: bool) {
        self.0.auto_detect_secrets.store(enabled, Ordering::Relaxed);
    }

    /// Checks whether automatic secret detection is enabled.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn auto_detect_secrets(&self) -> bool {
        self.0.auto_detect_secrets.load(Ordering::Relaxed)
    }

    /// Sets whether the clipboard monitor records the source application of new captures.
    pub(crate) fn set_record_source_app(&self, enabled: bool) {
        self.0.record_source_app.store(enabled, Ordering::Relaxed);
    }

    /// Checks whether the clipboard monitor records the source application of new captures.
    #[must_use]
    pub(crate) fn record_source_app(&self) -> bool {
        self.0.record_source_app.load(Ordering::Relaxed)
    }

    /// Synchronizes runtime atomic settings flags from persistent application settings.
    pub(crate) fn apply_settings(&self, settings: &crate::settings::AppSettings) {
        self.set_max_db_bytes(settings.max_db_bytes());
        self.set_ignore_concealed(settings.ignore_concealed);
        self.set_allow_rdp_concealed(settings.allow_rdp_concealed);
        self.set_auto_detect_secrets(settings.auto_detect_secrets);
        self.set_record_source_app(settings.record_source_app);
    }

    /// Marks the given payload target to be ignored once by the background clipboard monitor.
    pub(crate) fn skip_next_capture(&self, target: SkipCaptureTarget) {
        let mut guard = self.lock_skip_capture();
        *guard = Some(target);
    }

    /// Clears any pending skip-capture marker (e.g. if a clipboard write failed).
    pub(crate) fn clear_skip_capture(&self) {
        let mut guard = self.lock_skip_capture();
        *guard = None;
    }

    /// Returns true (and clears the marker) if `candidate` matches a pending programmatic write.
    #[must_use]
    pub(crate) fn take_if_skipped(&self, candidate: &SkipCaptureCandidate<'_>) -> bool {
        let mut guard = self.lock_skip_capture();
        if guard.as_ref().is_some_and(|t| t.matches(candidate)) {
            *guard = None;
            return true;
        }
        false
    }

    /// Prunes oldest unpinned clipboard items until total unpinned logical payload size
    /// (`content` UTF-8 bytes + `image_data` bytes) is within `max_bytes`.
    /// Pinned items are always exempt, and the newest unpinned item is always preserved.
    /// Returns the number of purged rows.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the prune query or `DELETE` fails.
    pub(crate) fn prune_by_size(&self, max_bytes: u64) -> Result<usize, rusqlite::Error> {
        if max_bytes == 0 {
            return Ok(0);
        }
        let mut conn = self.lock_conn();
        let tx = conn.transaction()?;
        let deleted = Self::prune_in_tx(&tx, max_bytes)?;
        tx.commit()?;
        Ok(deleted)
    }

    /// Compacts and defragments the encrypted database to reclaim free disk space.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if `VACUUM` fails.
    pub(crate) fn vacuum(&self) -> Result<(), rusqlite::Error> {
        let conn = self.lock_conn();
        conn.execute_batch("VACUUM;")?;
        Ok(())
    }

    /// Classifies text content without holding the database lock.
    fn classify_text_kind(&self, content: &str) -> &'static str {
        if self.0.auto_detect_secrets.load(Ordering::Relaxed)
            && crate::secret::is_likely_secret(content)
        {
            "secret"
        } else if is_valid_url(content) {
            "url"
        } else if crate::color::parse_color(content).is_some() {
            "color"
        } else if crate::code::detect_code_language(content).is_some() {
            "code"
        } else {
            "text"
        }
    }

    /// Prunes oldest unpinned entries exceeding `max_bytes` within an active SQLite transaction.
    /// Pinned items are always exempt, and the newest unpinned entry is always preserved.
    fn prune_in_tx(
        tx: &rusqlite::Transaction<'_>,
        max_bytes: u64,
    ) -> Result<usize, rusqlite::Error> {
        if max_bytes == 0 {
            return Ok(0);
        }

        let total_bytes: u64 = tx
            .query_row(
                "SELECT COALESCE(SUM(
                     LENGTH(CAST(content AS BLOB))
                     + COALESCE(LENGTH(image_data), 0)
                     + COALESCE(LENGTH(CAST(ocr_text AS BLOB)), 0)
                     + COALESCE(LENGTH(CAST(qr_payloads AS BLOB)), 0)
                     + COALESCE(LENGTH(content_rtf), 0)
                     + COALESCE(LENGTH(content_html), 0)
                 ), 0)
                 FROM clipboard_history
                 WHERE is_pinned = 0",
                [],
                |row| row.get::<_, i64>(0),
            )?
            .max(0)
            .cast_unsigned();

        if total_bytes <= max_bytes {
            return Ok(0);
        }

        let mut stmt = tx.prepare(
            "SELECT id,
                 LENGTH(CAST(content AS BLOB))
                 + COALESCE(LENGTH(image_data), 0)
                 + COALESCE(LENGTH(CAST(ocr_text AS BLOB)), 0)
                 + COALESCE(LENGTH(CAST(qr_payloads AS BLOB)), 0)
                 + COALESCE(LENGTH(content_rtf), 0)
                 + COALESCE(LENGTH(content_html), 0)
             FROM clipboard_history
             WHERE is_pinned = 0
             ORDER BY id DESC",
        )?;
        let mut rows = stmt.query([])?;
        let mut kept_bytes: u64 = 0;
        let mut min_kept_id: Option<i64> = None;

        while let Some(row) = rows.next()? {
            let id: i64 = row.get(0)?;
            let row_bytes = row.get::<_, i64>(1)?.max(0).cast_unsigned();
            if min_kept_id.is_none() || kept_bytes.saturating_add(row_bytes) <= max_bytes {
                kept_bytes = kept_bytes.saturating_add(row_bytes);
                min_kept_id = Some(id);
            } else {
                break;
            }
        }
        drop(rows);
        drop(stmt);

        if let Some(cutoff_id) = min_kept_id {
            let deleted = tx.execute(
                "DELETE FROM clipboard_history
                 WHERE is_pinned = 0 AND id < ?1",
                params![cutoff_id],
            )?;
            Ok(deleted)
        } else {
            Ok(0)
        }
    }

    /// Captures the creation timestamp and byte-budget prune limit shared by every insert path.
    fn insert_context(&self) -> (String, u64) {
        (
            ZonedDateTime::now()
                .strftime("%Y-%m-%d %H:%M:%S")
                .to_string(),
            self.0.max_db_bytes.load(Ordering::Relaxed),
        )
    }

    /// Reads the `(kind, content)` of the most recent history row, if any.
    fn last_text_entry(tx: &rusqlite::Transaction<'_>) -> Result<Option<(String, String)>> {
        let mut stmt =
            tx.prepare("SELECT kind, content FROM clipboard_history ORDER BY id DESC LIMIT 1")?;
        let mut rows = stmt.query([])?;
        match rows.next()? {
            Some(row) => Ok(Some((row.get(0)?, row.get(1)?))),
            None => Ok(None),
        }
    }

    fn query_annotation_meta(
        tx: &rusqlite::Transaction<'_>,
        sql: &str,
        params: impl rusqlite::Params,
    ) -> Result<Option<AnnotationMeta>> {
        let mut stmt = tx.prepare(sql)?;
        let mut rows = stmt.query(params)?;
        match rows.next()? {
            Some(row) => Ok(Some((
                row.get(0)?,
                row.get(1)?,
                row.get::<_, i64>(2).unwrap_or(0) != 0,
            ))),
            None => Ok(None),
        }
    }

    fn existing_text_metadata(
        tx: &rusqlite::Transaction<'_>,
        content: &str,
    ) -> Result<Option<AnnotationMeta>> {
        Self::query_annotation_meta(
            tx,
            "SELECT label, notes, is_pinned
             FROM clipboard_history
             WHERE content = ?1 AND kind IN ('text', 'url', 'code', 'color', 'secret')
             ORDER BY id DESC LIMIT 1",
            params![content],
        )
    }

    fn existing_secret_metadata(
        tx: &rusqlite::Transaction<'_>,
        content: &str,
    ) -> Result<Option<AnnotationMeta>> {
        Self::query_annotation_meta(
            tx,
            "SELECT label, notes, is_pinned
             FROM clipboard_history
             WHERE content = ?1 AND kind = 'secret'
             ORDER BY id DESC LIMIT 1",
            params![content],
        )
    }

    fn existing_image_metadata(
        tx: &rusqlite::Transaction<'_>,
        width: u32,
        height: u32,
        png_bytes: &[u8],
    ) -> Result<Option<ExistingImageMeta>> {
        let mut stmt = tx.prepare(
            "SELECT label, notes, is_pinned, ocr_text, qr_payloads,
                    index_state, index_version, index_failures, indexed_at,
                    source_app, source_app_id
             FROM clipboard_history
             WHERE kind = 'image' AND width = ?1 AND height = ?2 AND image_data = ?3
             ORDER BY id DESC LIMIT 1",
        )?;
        let mut rows = stmt.query(params![width, height, png_bytes])?;
        match rows.next()? {
            Some(row) => Ok(Some(ExistingImageMeta {
                label: row.get(0)?,
                notes: row.get(1)?,
                is_pinned: row.get::<_, i64>(2).unwrap_or(0) != 0,
                ocr_text: row.get(3)?,
                qr_payloads: row.get(4)?,
                index_state: row.get::<_, i64>(5).unwrap_or(0),
                index_version: row.get::<_, i64>(6).unwrap_or(0),
                index_failures: row.get::<_, i64>(7).unwrap_or(0),
                indexed_at: row.get(8)?,
                source_app: row.get(9)?,
                source_app_id: row.get(10)?,
            })),
            None => Ok(None),
        }
    }

    /// Inserts a new text clipboard entry, deduplicating against history.
    /// If an identical item was already the most recent, returns `Ok(None)`.
    /// If an identical item exists earlier in history, deletes the stale copy and promotes
    /// the item to the top with an updated timestamp.
    /// Also automatically enforces the `max_history` limit.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if any statement in the insert transaction fails.
    #[cfg(test)]
    pub(crate) fn insert(&self, content: &str) -> Result<Option<i64>, rusqlite::Error> {
        self.insert_with_excel(content, false)
    }

    /// Inserts a new text clipboard entry along with whether it was captured from native
    /// Microsoft Excel clipboard formats, deduplicating against history.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if any statement in the insert transaction fails.
    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "compat wrapper retained for tests; production callers use InsertOutcome"
        )
    )]
    pub(crate) fn insert_with_excel(
        &self,
        content: &str,
        is_excel: bool,
    ) -> Result<Option<i64>, rusqlite::Error> {
        self.insert_with_excel_outcome(content, is_excel)
            .map(InsertOutcome::into_option)
    }

    /// Like [`Self::insert_with_excel`], but reports whether the content was inserted,
    /// matched the most recent entry, or promoted an older entry.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if any statement in the insert transaction fails.
    pub(crate) fn insert_with_excel_outcome(
        &self,
        content: &str,
        is_excel: bool,
    ) -> Result<InsertOutcome, rusqlite::Error> {
        self.insert_with_excel_source_outcome(content, is_excel, None, None)
    }

    /// Inserts a new text clipboard entry, recording the best-effort source application.
    ///
    /// Behaves like [`Self::insert_with_excel`]; `source` is stored in the same transaction
    /// so a re-copied item attributes the latest source ("latest source wins" on promotion).
    ///
    /// # Errors
    /// Returns the underlying SQLite error if any statement in the insert transaction fails.
    pub(crate) fn insert_with_excel_source(
        &self,
        content: &str,
        is_excel: bool,
        source: Option<&crate::platform::SourceApp>,
        formats: Option<&crate::platform::ClipboardFormats>,
    ) -> Result<Option<i64>, rusqlite::Error> {
        self.insert_with_excel_source_outcome(content, is_excel, source, formats)
            .map(InsertOutcome::into_option)
    }

    /// Like [`Self::insert_with_excel_source`], but reports the [`InsertOutcome`].
    ///
    /// # Errors
    /// Returns the underlying SQLite error if any statement in the insert transaction fails.
    pub(crate) fn insert_with_excel_source_outcome(
        &self,
        content: &str,
        is_excel: bool,
        source: Option<&crate::platform::SourceApp>,
        formats: Option<&crate::platform::ClipboardFormats>,
    ) -> Result<InsertOutcome, rusqlite::Error> {
        // Run CPU-bound classification (secret/URL/color/code heuristics) before
        // acquiring the database mutex so UI reads are not blocked.
        let kind_str = self.classify_text_kind(content);
        // Formatted representations are never persisted for secret-classified text:
        // markup can carry content invisible in the plain text, so the drop is
        // authoritative here regardless of what the caller captured.
        let (rtf, html) = match (kind_str, formats) {
            ("secret", _) | (_, None) => (None, None),
            (_, Some(formats)) => (formats.rtf.as_deref(), formats.html.as_deref()),
        };
        let (now, max_limit) = self.insert_context();

        let mut conn = self.lock_conn();
        let tx = conn.transaction()?;

        // 1. Check if the most recent entry has the exact same content
        if let Some((last_kind, last_content)) = Self::last_text_entry(&tx)? {
            if matches!(
                last_kind.as_str(),
                "text" | "url" | "code" | "color" | "secret"
            ) && last_content == content
            {
                return Ok(InsertOutcome::AlreadyMostRecent); // Exact consecutive duplicate, ignore
            }
        }

        // 2. Remove any older duplicate so the item moves to the top of history,
        // preserving any existing vault annotation/metadata.
        let existing = Self::existing_text_metadata(&tx, content)?;
        let was_promoted = existing.is_some();
        tx.execute(
            "DELETE FROM clipboard_history
             WHERE content = ?1 AND kind IN ('text', 'url', 'code', 'color', 'secret')",
            params![content],
        )?;

        let (label, notes, is_pinned) = existing.unwrap_or((None, None, false));
        tx.execute(
            "INSERT INTO clipboard_history (kind, content, created_at, label, notes, is_pinned, is_excel,
                                            source_app, source_app_id, content_rtf, content_html)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                kind_str,
                content,
                now,
                label,
                notes,
                i64::from(is_pinned),
                i64::from(is_excel),
                source.map(|s| s.name.as_str()),
                source.map(|s| s.id.as_str()),
                rtf,
                html
            ],
        )?;

        let new_id = tx.last_insert_rowid();

        // 3. Automatically prune older entries beyond max_history
        Self::prune_in_tx(&tx, max_limit)?;
        tx.commit()?;
        drop(conn);

        if was_promoted {
            self.record_duplicate_copy(new_id);
        } else {
            self.clear_duplicate_copy();
        }

        Ok(InsertOutcome::after_insert(new_id, was_promoted))
    }

    /// Seeds pinned text entries only when the history is completely empty.
    ///
    /// The emptiness check and insert share one transaction so a concurrent
    /// clipboard capture cannot cause this starter entry to be added to an
    /// already-populated history.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the check or insert fails.
    pub(crate) fn seed_pinned_texts_if_empty(
        &self,
        entries: &[(&str, &str)],
    ) -> Result<bool, rusqlite::Error> {
        let prepared = entries
            .iter()
            .map(|(content, label)| (self.classify_text_kind(content), *content, *label))
            .collect::<Vec<_>>();
        let (now, _) = self.insert_context();
        let mut conn = self.lock_conn();
        let tx = conn.transaction()?;

        let item_count: i64 =
            tx.query_row("SELECT COUNT(*) FROM clipboard_history", [], |row| {
                row.get(0)
            })?;
        if item_count > 0 {
            tx.commit()?;
            return Ok(false);
        }

        for (kind, content, label) in prepared {
            tx.execute(
                "INSERT INTO clipboard_history (kind, content, created_at, label, is_pinned)
                 VALUES (?1, ?2, ?3, ?4, 1)",
                params![kind, content, now, label],
            )?;
        }
        tx.commit()?;
        Ok(true)
    }

    /// Seeds one pinned text entry when its pinned parent entry still exists.
    ///
    /// An existing child label is left untouched, including when the user has
    /// manually unpinned that entry.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the check or insert fails.
    pub(crate) fn seed_pinned_text_if_parent_exists(
        &self,
        content: &str,
        label: &str,
        parent_label: &str,
    ) -> Result<bool, rusqlite::Error> {
        let kind = self.classify_text_kind(content);
        let (now, _) = self.insert_context();
        let mut conn = self.lock_conn();
        let tx = conn.transaction()?;

        let parent_exists: bool = tx.query_row(
            "SELECT EXISTS(
                 SELECT 1 FROM clipboard_history
                 WHERE label = ?1 AND is_pinned = 1
             )",
            params![parent_label],
            |row| row.get(0),
        )?;
        let child_exists: bool = tx.query_row(
            "SELECT EXISTS(
                 SELECT 1 FROM clipboard_history
                 WHERE label = ?1
             )",
            params![label],
            |row| row.get(0),
        )?;
        if !parent_exists || child_exists {
            tx.commit()?;
            return Ok(false);
        }

        tx.execute(
            "INSERT INTO clipboard_history (kind, content, created_at, label, is_pinned)
             VALUES (?1, ?2, ?3, ?4, 1)",
            params![kind, content, now, label],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// Imports a bounded batch of command text as pinned history items atomically.
    ///
    /// Exact existing items are promoted in place so their labels, notes, and kind survive.
    /// Repeated commands in the import selection are collapsed before writing.
    ///
    /// # Errors
    /// Returns an error if a batch/command limit is exceeded or a database statement fails.
    pub(crate) fn import_pinned_commands(
        &self,
        commands: &[&str],
    ) -> std::result::Result<PinnedImportSummary, PinnedImportError> {
        if commands.len() > crate::shell_history::MAX_IMPORT_COMMANDS {
            return Err(PinnedImportError::TooManyCommands);
        }

        let mut unique_commands = Vec::with_capacity(commands.len());
        let mut seen = std::collections::HashSet::with_capacity(commands.len());
        let mut summary = PinnedImportSummary::default();
        for command in commands {
            if command.len() > crate::shell_history::MAX_COMMAND_BYTES {
                return Err(PinnedImportError::CommandTooLarge);
            }
            if command.trim().is_empty() {
                continue;
            }
            if seen.insert(*command) {
                unique_commands.push((*command, self.classify_text_kind(command)));
            } else {
                summary.duplicate_inputs += 1;
            }
        }

        let (now, max_limit) = self.insert_context();
        let mut conn = self.lock_conn();
        let tx = conn.transaction()?;

        for (command, kind) in unique_commands {
            let existing = tx
                .query_row(
                    "SELECT id, is_pinned
                     FROM clipboard_history
                     WHERE content = ?1
                       AND kind IN ('text', 'url', 'code', 'color', 'secret')
                     ORDER BY id DESC
                     LIMIT 1",
                    params![command],
                    |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)? != 0)),
                )
                .optional()?;

            if let Some((id, is_pinned)) = existing {
                if is_pinned {
                    summary.already_pinned += 1;
                    continue;
                }

                tx.execute(
                    "UPDATE clipboard_history
                     SET is_pinned = 1, created_at = ?1
                     WHERE id = ?2",
                    params![now, id],
                )?;
                summary.promoted += 1;
            } else {
                tx.execute(
                    "INSERT INTO clipboard_history
                        (kind, content, created_at, is_pinned)
                     VALUES (?1, ?2, ?3, 1)",
                    params![kind, command, now],
                )?;
                summary.added += 1;
            }
        }

        Self::prune_in_tx(&tx, max_limit)?;
        tx.commit()?;
        Ok(summary)
    }

    /// Returns the current unpinned payload bytes counted against `max_db_bytes`.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the query fails.
    pub(crate) fn unpinned_bytes_total(&self) -> Result<u64, rusqlite::Error> {
        let conn = self.lock_conn();
        let total: i64 = conn.query_row(
            "SELECT COALESCE(SUM(
                 LENGTH(CAST(content AS BLOB))
                 + COALESCE(LENGTH(image_data), 0)
                 + COALESCE(LENGTH(CAST(ocr_text AS BLOB)), 0)
                 + COALESCE(LENGTH(CAST(qr_payloads AS BLOB)), 0)
                 + COALESCE(LENGTH(content_rtf), 0)
                 + COALESCE(LENGTH(content_html), 0)
             ), 0)
             FROM clipboard_history
             WHERE is_pinned = 0",
            [],
            |row| row.get(0),
        )?;
        Ok(total.max(0).cast_unsigned())
    }

    /// Imports a batch of prepared Ditto clips in a single SQLite transaction.
    ///
    /// Existing duplicates (matching text content across non-image kinds, or matching image
    /// dimensions and PNG bytes) are skipped without modifying existing vault entries.
    /// Imported entries are tagged with `source_app = "Ditto"`, preserve `created_at`, and
    /// leave image `index_state` at its default so automatic background OCR/QR indexes them.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if any statement in the transaction fails.
    #[allow(
        clippy::too_many_lines,
        reason = "single-transaction batch import handles text and image branches with duplicate checks"
    )]
    pub(crate) fn import_ditto_batch(
        &self,
        items: &[crate::ditto_import::DittoPreparedItem],
    ) -> Result<crate::ditto_import::DittoBatchResult, rusqlite::Error> {
        if items.is_empty() {
            return Ok(crate::ditto_import::DittoBatchResult::default());
        }

        // Classify text items outside the DB mutex to keep the critical section short.
        let kinds: Vec<Option<&'static str>> = items
            .iter()
            .map(|item| match &item.payload {
                crate::ditto_import::DittoPayload::Text { text, .. } => {
                    Some(self.classify_text_kind(text))
                }
                crate::ditto_import::DittoPayload::Image { .. } => None,
            })
            .collect();

        let (_, max_limit) = self.insert_context();
        let mut conn = self.lock_conn();
        let tx = conn.transaction()?;
        let mut result = crate::ditto_import::DittoBatchResult::default();

        for (item, kind_opt) in items.iter().zip(kinds) {
            match &item.payload {
                crate::ditto_import::DittoPayload::Text { text, formats } => {
                    let exists: bool = tx.query_row(
                        "SELECT EXISTS(
                                 SELECT 1 FROM clipboard_history
                                 WHERE content = ?1
                                   AND kind IN ('text', 'url', 'code', 'color', 'secret')
                             )",
                        params![text],
                        |row| row.get::<_, i64>(0),
                    )? != 0;
                    if exists {
                        result.duplicates_skipped += 1;
                        continue;
                    }
                    let kind = kind_opt.unwrap_or("text");
                    // Same authoritative rule as live capture: never store RTF/HTML
                    // representations for secret-classified text.
                    let (rtf, html) = if kind == "secret" {
                        (None, None)
                    } else {
                        (formats.rtf.as_deref(), formats.html.as_deref())
                    };
                    tx.execute(
                        "INSERT INTO clipboard_history (
                             kind, content, created_at, label, notes, is_pinned, source_app,
                             content_rtf, content_html
                         )
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                        params![
                            kind,
                            text,
                            &item.created_at,
                            item.label.as_deref(),
                            item.notes.as_deref(),
                            i64::from(item.is_pinned),
                            crate::ditto_import::DITTO_SOURCE_APP,
                            rtf,
                            html,
                        ],
                    )?;
                    result.imported_text += 1;
                    if kind == "secret" {
                        result.secrets_masked += 1;
                    }
                }
                crate::ditto_import::DittoPayload::Image {
                    width,
                    height,
                    png_bytes,
                } => {
                    let exists: bool = tx.query_row(
                        "SELECT EXISTS(
                                 SELECT 1 FROM clipboard_history
                                 WHERE kind = 'image'
                                   AND width = ?1
                                   AND height = ?2
                                   AND image_data = ?3
                             )",
                        params![width, height, png_bytes],
                        |row| row.get::<_, i64>(0),
                    )? != 0;
                    if exists {
                        result.duplicates_skipped += 1;
                        continue;
                    }
                    let content = format!("[Image {width}x{height}]");
                    tx.execute(
                        "INSERT INTO clipboard_history (
                             kind, content, image_data, width, height, created_at,
                             label, notes, is_pinned, source_app
                         )
                         VALUES ('image', ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                        params![
                            content,
                            png_bytes,
                            width,
                            height,
                            &item.created_at,
                            item.label.as_deref(),
                            item.notes.as_deref(),
                            i64::from(item.is_pinned),
                            crate::ditto_import::DITTO_SOURCE_APP,
                        ],
                    )?;
                    result.imported_images += 1;
                }
            }
        }

        Self::prune_in_tx(&tx, max_limit)?;
        tx.commit()?;
        Ok(result)
    }

    /// Inserts a secret/sensitive text entry (e.g., generated password), deduplicating against
    /// existing secret entries and enforcing the `max_history` limit.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if any statement in the insert transaction fails.
    pub(crate) fn insert_secret(&self, content: &str) -> Result<Option<i64>, rusqlite::Error> {
        self.insert_secret_outcome(content)
            .map(InsertOutcome::into_option)
    }

    /// Like [`Self::insert_secret`], but reports the [`InsertOutcome`].
    ///
    /// # Errors
    /// Returns the underlying SQLite error if any statement in the insert transaction fails.
    pub(crate) fn insert_secret_outcome(
        &self,
        content: &str,
    ) -> Result<InsertOutcome, rusqlite::Error> {
        self.insert_secret_source_outcome(content, None)
    }

    /// Inserts a secret entry, optionally recording the source application, reporting
    /// whether it was inserted, matched the most recent entry, or promoted an older one.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if any statement in the insert transaction fails.
    pub(crate) fn insert_secret_source_outcome(
        &self,
        content: &str,
        source: Option<&crate::platform::SourceApp>,
    ) -> Result<InsertOutcome, rusqlite::Error> {
        let (now, max_limit) = self.insert_context();

        let mut conn = self.lock_conn();
        let tx = conn.transaction()?;

        if let Some((last_kind, last_content)) = Self::last_text_entry(&tx)? {
            if last_kind == "secret" && last_content == content {
                return Ok(InsertOutcome::AlreadyMostRecent);
            }
        }

        let existing = Self::existing_secret_metadata(&tx, content)?;
        let was_promoted = existing.is_some();
        tx.execute(
            "DELETE FROM clipboard_history WHERE content = ?1 AND kind = 'secret'",
            params![content],
        )?;

        let (label, notes, is_pinned) = existing.unwrap_or((None, None, false));
        tx.execute(
            "INSERT INTO clipboard_history (kind, content, created_at, label, notes, is_pinned,
                                            source_app, source_app_id)
             VALUES ('secret', ?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                content,
                now,
                label,
                notes,
                i64::from(is_pinned),
                source.map(|s| s.name.as_str()),
                source.map(|s| s.id.as_str())
            ],
        )?;

        let new_id = tx.last_insert_rowid();

        Self::prune_in_tx(&tx, max_limit)?;
        tx.commit()?;

        Ok(InsertOutcome::after_insert(new_id, was_promoted))
    }

    fn existing_files_metadata(
        tx: &rusqlite::Transaction<'_>,
        content: &str,
    ) -> Result<Option<AnnotationMeta>> {
        Self::query_annotation_meta(
            tx,
            "SELECT label, notes, is_pinned
             FROM clipboard_history
             WHERE content = ?1 AND kind = 'files'
             ORDER BY id DESC LIMIT 1",
            params![content],
        )
    }

    /// Inserts a validated serialized file-reference list (`kind = 'files'`), deduplicating
    /// against existing file entries while preserving annotations and pin state.
    ///
    /// Returns `Ok(None)` if the payload is invalid/oversized or already the most recent entry.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if any statement in the insert transaction fails.
    #[cfg(test)]
    pub(crate) fn insert_files(
        &self,
        serialized_urls: &str,
    ) -> Result<Option<i64>, rusqlite::Error> {
        self.insert_files_source(serialized_urls, None)
    }

    /// Inserts a file-reference entry, optionally recording the source application.
    ///
    /// Returns `Ok(None)` if the payload is invalid/oversized or already the most recent entry.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if any statement in the insert transaction fails.
    pub(crate) fn insert_files_source(
        &self,
        serialized_urls: &str,
        source: Option<&crate::platform::SourceApp>,
    ) -> Result<Option<i64>, rusqlite::Error> {
        if crate::files::parse_file_list(serialized_urls).is_none() {
            return Ok(None);
        }

        let (now, max_limit) = self.insert_context();

        let mut conn = self.lock_conn();
        let tx = conn.transaction()?;

        if let Some((last_kind, last_content)) = Self::last_text_entry(&tx)? {
            if last_kind == "files" && last_content == serialized_urls {
                return Ok(None);
            }
        }

        let existing = Self::existing_files_metadata(&tx, serialized_urls)?;
        let was_promoted = existing.is_some();
        tx.execute(
            "DELETE FROM clipboard_history WHERE content = ?1 AND kind = 'files'",
            params![serialized_urls],
        )?;

        let (label, notes, is_pinned) = existing.unwrap_or((None, None, false));
        tx.execute(
            "INSERT INTO clipboard_history (kind, content, created_at, label, notes, is_pinned,
                                            source_app, source_app_id)
             VALUES ('files', ?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                serialized_urls,
                now,
                label,
                notes,
                i64::from(is_pinned),
                source.map(|s| s.name.as_str()),
                source.map(|s| s.id.as_str())
            ],
        )?;

        let new_id = tx.last_insert_rowid();

        Self::prune_in_tx(&tx, max_limit)?;
        tx.commit()?;
        drop(conn);

        if was_promoted {
            self.record_duplicate_copy(new_id);
        } else {
            self.clear_duplicate_copy();
        }

        Ok(Some(new_id))
    }

    /// Inserts a new image clipboard entry, deduplicating against history.
    /// If an identical image was already the most recent, returns `Ok(None)`.
    /// If an identical image exists earlier in history, deletes the stale copy and
    /// promotes the item to the top with an updated timestamp.
    /// Also automatically enforces the `max_history` limit.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if any statement in the insert transaction fails.
    #[cfg(test)]
    pub(crate) fn insert_image(
        &self,
        width: u32,
        height: u32,
        png_bytes: &[u8],
    ) -> Result<Option<i64>, rusqlite::Error> {
        self.insert_image_source(width, height, png_bytes, None)
    }

    /// Inserts an image entry, optionally recording the source application.
    ///
    /// Behaves like `Self::insert_image`; when `source` is `Some` it wins over any
    /// carried-over value from an identical earlier image ("latest source wins").
    ///
    /// # Errors
    /// Returns the underlying SQLite error if any statement in the insert transaction fails.
    pub(crate) fn insert_image_source(
        &self,
        width: u32,
        height: u32,
        png_bytes: &[u8],
        source: Option<&crate::platform::SourceApp>,
    ) -> Result<Option<i64>, rusqlite::Error> {
        self.insert_image_source_outcome(width, height, png_bytes, source)
            .map(InsertOutcome::into_option)
    }

    /// Like [`Self::insert_image_source`], but reports the [`InsertOutcome`].
    ///
    /// # Errors
    /// Returns the underlying SQLite error if any statement in the insert transaction fails.
    pub(crate) fn insert_image_source_outcome(
        &self,
        width: u32,
        height: u32,
        png_bytes: &[u8],
        source: Option<&crate::platform::SourceApp>,
    ) -> Result<InsertOutcome, rusqlite::Error> {
        let (now, max_limit) = self.insert_context();
        let content = format!("[Image {width}x{height}]");

        let mut conn = self.lock_conn();
        let tx = conn.transaction()?;

        // 1. Check if the most recent entry has the exact same image content
        {
            let mut stmt = tx.prepare(
                "SELECT kind, image_data FROM clipboard_history ORDER BY id DESC LIMIT 1",
            )?;
            let mut rows = stmt.query([])?;
            if let Some(row) = rows.next()? {
                let last_kind: String = row.get(0)?;
                if last_kind == "image" {
                    if let Ok(last_bytes) = row.get::<_, Vec<u8>>(1) {
                        if last_bytes == png_bytes {
                            return Ok(InsertOutcome::AlreadyMostRecent); // Exact consecutive duplicate, ignore
                        }
                    }
                }
            }
        }

        // 2. Remove any older duplicate image so the new copy moves to the top,
        // preserving any existing vault annotation/pin metadata.
        let existing = Self::existing_image_metadata(&tx, width, height, png_bytes)?;
        let was_promoted = existing.is_some();
        tx.execute(
            "DELETE FROM clipboard_history
             WHERE kind = 'image' AND width = ?1 AND height = ?2 AND image_data = ?3",
            params![width, height, png_bytes],
        )?;

        let existing = existing.unwrap_or_default();
        // Latest source wins; fall back to the carried-over value when unknown.
        let source_app = source.map(|s| s.name.clone()).or(existing.source_app);
        let source_app_id = source.map(|s| s.id.clone()).or(existing.source_app_id);
        tx.execute(
            "INSERT INTO clipboard_history (
                 kind, content, image_data, width, height, created_at, label, notes, is_pinned,
                 ocr_text, qr_payloads, index_state, index_version, index_failures, indexed_at,
                 source_app, source_app_id
             )
             VALUES ('image', ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
            params![
                content,
                png_bytes,
                width,
                height,
                now,
                existing.label,
                existing.notes,
                i64::from(existing.is_pinned),
                existing.ocr_text,
                existing.qr_payloads,
                existing.index_state,
                existing.index_version,
                existing.index_failures,
                existing.indexed_at,
                source_app,
                source_app_id
            ],
        )?;

        let new_id = tx.last_insert_rowid();

        // 3. Automatically prune older entries beyond max_history
        Self::prune_in_tx(&tx, max_limit)?;
        tx.commit()?;
        drop(conn);

        if was_promoted {
            self.record_duplicate_copy(new_id);
        } else {
            self.clear_duplicate_copy();
        }

        Ok(InsertOutcome::after_insert(new_id, was_promoted))
    }
}

struct RawRecentRow {
    id: i64,
    kind_str: String,
    content: String,
    width: Option<u32>,
    height: Option<u32>,
    created_at: String,
    label: Option<String>,
    notes: Option<String>,
    is_pinned: bool,
    is_excel: bool,
    ocr_text: Option<String>,
    qr_payloads: Option<String>,
    source_app: Option<String>,
    source_app_id: Option<String>,
    has_formatted_text: bool,
}

impl Database {
    /// Queries raw recent rows from SQLite holding the connection lock only during row extraction.
    fn fetch_raw_recent_rows(
        &self,
        limit: usize,
        filter: Option<&str>,
    ) -> Result<Vec<RawRecentRow>, rusqlite::Error> {
        let limit_i64 = if limit == 0 {
            i64::MAX
        } else {
            i64::try_from(limit).unwrap_or(i64::MAX)
        };
        let search_pattern = filter.filter(|s| !s.trim().is_empty()).map(|search| {
            let escaped = search
                .trim()
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            format!("%{escaped}%")
        });

        let conn = self.lock_conn();
        let mut raw_rows = Vec::new();
        let extract_row = Self::extract_raw_recent_row;

        if let Some(pattern) = search_pattern {
            let mut stmt = conn.prepare(
                "SELECT id, kind, content, width, height, created_at, label, notes, is_pinned, is_excel,
                        ocr_text, qr_payloads, source_app, source_app_id,
                        (content_rtf IS NOT NULL OR content_html IS NOT NULL)
                 FROM clipboard_history
                 WHERE (
                     CASE WHEN kind = 'secret' THEN
                         (COALESCE(label, '') LIKE ?1 ESCAPE '\\' OR COALESCE(notes, '') LIKE ?1 ESCAPE '\\'
                          OR COALESCE(source_app, '') LIKE ?1 ESCAPE '\\'
                          OR COALESCE(source_app_id, '') LIKE ?1 ESCAPE '\\')
                     WHEN kind = 'files' THEN
                         1
                     ELSE
                         (content LIKE ?1 ESCAPE '\\'
                          OR COALESCE(ocr_text, '') LIKE ?1 ESCAPE '\\'
                          OR COALESCE(qr_payloads, '') LIKE ?1 ESCAPE '\\'
                          OR COALESCE(label, '') LIKE ?1 ESCAPE '\\'
                          OR COALESCE(notes, '') LIKE ?1 ESCAPE '\\'
                          OR COALESCE(source_app, '') LIKE ?1 ESCAPE '\\'
                          OR COALESCE(source_app_id, '') LIKE ?1 ESCAPE '\\')
                     END
                 )
                 ORDER BY id DESC LIMIT ?2",
            )?;
            let mut rows = stmt.query(params![pattern, limit_i64])?;
            while let Some(row) = rows.next()? {
                raw_rows.push(extract_row(row)?);
            }
        } else {
            let mut stmt = conn.prepare(
                "SELECT id, kind, content, width, height, created_at, label, notes, is_pinned, is_excel,
                        ocr_text, qr_payloads, source_app, source_app_id,
                        (content_rtf IS NOT NULL OR content_html IS NOT NULL)
                 FROM clipboard_history
                 WHERE is_pinned = 1
                    OR id IN (
                        SELECT id FROM clipboard_history
                        WHERE is_pinned = 0
                        ORDER BY id DESC LIMIT ?1
                    )
                 ORDER BY id DESC",
            )?;
            let mut rows = stmt.query(params![limit_i64])?;
            while let Some(row) = rows.next()? {
                raw_rows.push(extract_row(row)?);
            }
        }
        Ok(raw_rows)
    }

    /// Classifies raw SQLite rows into typed `ClipboardItem`s outside the database lock.
    fn classify_raw_rows(raw_rows: Vec<RawRecentRow>) -> Vec<ClipboardItem> {
        raw_rows
            .into_iter()
            .map(|r| {
                let kind = match r.kind_str.as_str() {
                    "image" => ItemKind::Image,
                    "files" => ItemKind::Files,
                    "url" => ItemKind::Url,
                    "code" => ItemKind::Code,
                    "color" => ItemKind::Color,
                    "secret" => ItemKind::Secret,
                    _ => {
                        if is_valid_url(&r.content) {
                            ItemKind::Url
                        } else if crate::color::parse_color(&r.content).is_some() {
                            ItemKind::Color
                        } else if crate::code::detect_code_language(&r.content).is_some() {
                            ItemKind::Code
                        } else {
                            ItemKind::Text
                        }
                    }
                };
                let embedded_colors = if kind == ItemKind::Text || kind == ItemKind::Code {
                    crate::color::extract_colors(&r.content)
                } else if kind == ItemKind::Color {
                    crate::color::parse_color(&r.content).into_iter().collect()
                } else {
                    Vec::new()
                };
                let file_refs = if kind == ItemKind::Files {
                    crate::files::parse_file_list(&r.content).unwrap_or_default()
                } else {
                    Vec::new()
                };
                let label = r.label.and_then(|s| {
                    let trimmed = s.trim().to_string();
                    if trimmed.is_empty() {
                        None
                    } else {
                        Some(trimmed)
                    }
                });
                let notes = r.notes.and_then(|s| {
                    let trimmed = s.trim().to_string();
                    if trimmed.is_empty() {
                        None
                    } else {
                        Some(trimmed)
                    }
                });
                let ocr_text = r.ocr_text.and_then(|s| {
                    let trimmed = s.trim().to_string();
                    if trimmed.is_empty() {
                        None
                    } else {
                        Some(trimmed)
                    }
                });
                let ocr_looks_secret = ocr_text
                    .as_deref()
                    .is_some_and(crate::secret::is_likely_secret);
                let qr_payloads = parse_qr_payloads(r.qr_payloads);
                ClipboardItem {
                    id: r.id,
                    kind,
                    content: r.content,
                    width: r.width,
                    height: r.height,
                    created_at: r.created_at,
                    embedded_colors,
                    file_refs,
                    label,
                    notes,
                    is_pinned: r.is_pinned,
                    is_excel: r.is_excel,
                    ocr_text,
                    ocr_looks_secret,
                    qr_payloads,
                    source_app: r.source_app,
                    source_app_id: r.source_app_id,
                    has_formatted_text: r.has_formatted_text,
                }
            })
            .collect()
    }

    fn files_item_matches_query(item: &ClipboardItem, query_lower: &str) -> bool {
        item.file_refs
            .iter()
            .any(|entry| entry.display_name.to_lowercase().contains(query_lower))
            || item
                .label
                .as_deref()
                .is_some_and(|l| l.to_lowercase().contains(query_lower))
            || item
                .notes
                .as_deref()
                .is_some_and(|n| n.to_lowercase().contains(query_lower))
            || item
                .source_app
                .as_deref()
                .is_some_and(|s| s.to_lowercase().contains(query_lower))
            || item
                .source_app_id
                .as_deref()
                .is_some_and(|s| s.to_lowercase().contains(query_lower))
    }

    /// Fetches the most recent clipboard entries, optionally filtered by search text.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the query or row extraction fails.
    pub(crate) fn get_recent(
        &self,
        limit: usize,
        filter: Option<&str>,
    ) -> Result<Vec<ClipboardItem>, rusqlite::Error> {
        let raw_rows = self.fetch_raw_recent_rows(limit, filter)?;
        let mut items = Self::classify_raw_rows(raw_rows);
        if let Some(query) = filter.map(str::trim).filter(|s| !s.is_empty()) {
            let query_lower = query.to_lowercase();
            items.retain(|item| {
                item.kind != ItemKind::Files || Self::files_item_matches_query(item, &query_lower)
            });
        }
        Ok(items)
    }

    /// Returns the newest history entry ID that can participate in Paste Next
    /// (i.e. any entry other than `files`), using a 1-row `ORDER BY id DESC LIMIT 1` query.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the query fails.
    #[cfg(test)]
    pub(crate) fn newest_stackable_item_id(&self) -> Result<Option<i64>, rusqlite::Error> {
        let conn = self.lock_conn();
        conn.query_row(
            "SELECT id FROM clipboard_history WHERE kind != 'files' ORDER BY id DESC LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()
    }

    /// Returns the total number of rows currently stored in `clipboard_history`.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the query fails.
    pub(crate) fn count_items(&self) -> Result<usize, rusqlite::Error> {
        let conn = self.lock_conn();
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM clipboard_history", [], |row| {
            row.get(0)
        })?;
        Ok(usize::try_from(count).unwrap_or(0))
    }

    /// Fetches only entries inserted after `after_id` (ordered newest-first) for O(1)
    /// incremental refreshes when a new clipboard item arrives.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the query or row extraction fails.
    pub(crate) fn get_since_id(
        &self,
        after_id: i64,
        limit: usize,
    ) -> Result<Vec<ClipboardItem>, rusqlite::Error> {
        let raw_rows = {
            let conn = self.lock_conn();
            let limit_i64 = i64::try_from(limit).unwrap_or(i64::MAX);
            let mut stmt = conn.prepare(
                "SELECT id, kind, content, width, height, created_at, label, notes, is_pinned, is_excel,
                        ocr_text, qr_payloads, source_app, source_app_id,
                        (content_rtf IS NOT NULL OR content_html IS NOT NULL)
                 FROM clipboard_history
                 WHERE id > ?1
                 ORDER BY id DESC LIMIT ?2",
            )?;
            let mut rows = stmt.query(params![after_id, limit_i64])?;
            let mut out = Vec::new();
            while let Some(row) = rows.next()? {
                out.push(Self::extract_raw_recent_row(row)?);
            }
            out
        };
        Ok(Self::classify_raw_rows(raw_rows))
    }

    /// Loads the PNG bytes for a single image entry only when the UI needs them.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the query fails; a missing id or
    /// non-image row yields `Ok(None)`.
    pub(crate) fn get_image_data(&self, id: i64) -> Result<Option<Vec<u8>>> {
        let conn = self.lock_conn();
        match conn.query_row(
            "SELECT image_data FROM clipboard_history WHERE id = ?1 AND kind = 'image'",
            params![id],
            |row| row.get::<_, Option<Vec<u8>>>(0),
        ) {
            Ok(data) => Ok(data),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Loads the stored RTF/HTML representations for a single entry, if any.
    /// Blobs are fetched on demand at copy time so list rendering never drags them.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the query fails; a missing id or an
    /// entry without formats yields `Ok(None)`.
    pub(crate) fn formatted_text_for_item(
        &self,
        id: i64,
    ) -> Result<Option<crate::platform::ClipboardFormats>> {
        let conn = self.lock_conn();
        match conn.query_row(
            "SELECT content_rtf, content_html FROM clipboard_history WHERE id = ?1",
            params![id],
            |row| {
                Ok(crate::platform::ClipboardFormats {
                    rtf: row.get(0)?,
                    html: row.get(1)?,
                })
            },
        ) {
            Ok(formats) if !formats.is_empty() => Ok(Some(formats)),
            Ok(_) | Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Loads a single history entry by id, if it still exists.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the query or row extraction fails.
    #[allow(
        dead_code,
        reason = "single-row accessor covered by tests and future UI use"
    )]
    pub(crate) fn get_item(&self, id: i64) -> Result<Option<ClipboardItem>, rusqlite::Error> {
        let raw = {
            let conn = self.lock_conn();
            let mut stmt = conn.prepare(
                "SELECT id, kind, content, width, height, created_at, label, notes, is_pinned, is_excel,
                        ocr_text, qr_payloads, source_app, source_app_id,
                        (content_rtf IS NOT NULL OR content_html IS NOT NULL)
                 FROM clipboard_history
                 WHERE id = ?1",
            )?;
            let mut rows = stmt.query(params![id])?;
            match rows.next()? {
                Some(row) => Some(Self::extract_raw_recent_row(row)?),
                None => None,
            }
        };
        Ok(raw.and_then(|row| Self::classify_raw_rows(vec![row]).pop()))
    }

    fn extract_raw_recent_row(row: &rusqlite::Row<'_>) -> Result<RawRecentRow, rusqlite::Error> {
        Ok(RawRecentRow {
            id: row.get(0)?,
            kind_str: row.get(1).unwrap_or_else(|_| "text".to_string()),
            content: row.get(2)?,
            width: row.get(3)?,
            height: row.get(4)?,
            created_at: row.get(5)?,
            label: row.get(6)?,
            notes: row.get(7)?,
            is_pinned: row.get::<_, i64>(8).unwrap_or(0) != 0,
            is_excel: row.get::<_, i64>(9).unwrap_or(0) != 0,
            ocr_text: row.get(10)?,
            qr_payloads: row.get(11)?,
            source_app: row.get(12)?,
            source_app_id: row.get(13)?,
            has_formatted_text: row.get::<_, i64>(14).unwrap_or(0) != 0,
        })
    }

    /// Loads the derived-index state for one image row used by the background worker.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the query or row extraction fails.
    pub(crate) fn get_image_index_row(
        &self,
        id: i64,
    ) -> Result<Option<ImageIndexRow>, rusqlite::Error> {
        let conn = self.lock_conn();
        let mut stmt = conn.prepare(
            "SELECT ocr_text, qr_payloads, index_state, index_version
             FROM clipboard_history
             WHERE id = ?1 AND kind = 'image'",
        )?;
        let mut rows = stmt.query(params![id])?;
        match rows.next()? {
            Some(row) => Ok(Some(ImageIndexRow {
                ocr_text: row.get(0)?,
                qr_payloads: parse_qr_payloads(row.get(1)?),
                index_state: row.get(2)?,
                index_version: row.get(3)?,
            })),
            None => Ok(None),
        }
    }

    /// Persists derived OCR/QR analysis for one image row.
    ///
    /// `settled_bits` marks the engines that were attempted at `version`. Bits are OR-ed when the
    /// stored version already matches, and reset when a new pipeline version is written.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the `UPDATE` fails.
    pub(crate) fn set_image_index(
        &self,
        id: i64,
        ocr_text: Option<&str>,
        qr_payloads: &[String],
        settled_bits: i64,
        version: i64,
    ) -> Result<(), rusqlite::Error> {
        self.write_image_index(id, ocr_text, qr_payloads, settled_bits, version, false)
    }

    /// Persists any engine that succeeded while recording one failed attempt for another.
    ///
    /// Keeps `index_failures` growing so a persistently failing engine eventually reaches
    /// [`MAX_INDEX_FAILURES`] and stops being selected.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the `UPDATE` fails.
    pub(crate) fn set_image_index_after_failure(
        &self,
        id: i64,
        ocr_text: Option<&str>,
        qr_payloads: &[String],
        settled_bits: i64,
        version: i64,
    ) -> Result<(), rusqlite::Error> {
        self.write_image_index(id, ocr_text, qr_payloads, settled_bits, version, true)
    }

    fn write_image_index(
        &self,
        id: i64,
        ocr_text: Option<&str>,
        qr_payloads: &[String],
        settled_bits: i64,
        version: i64,
        failed: bool,
    ) -> Result<(), rusqlite::Error> {
        let indexed_at = ZonedDateTime::now()
            .strftime("%Y-%m-%d %H:%M:%S")
            .to_string();
        let qr_json = if qr_payloads.is_empty() {
            None
        } else {
            serde_json::to_string(qr_payloads).ok()
        };
        let conn = self.lock_conn();
        conn.execute(
            "UPDATE clipboard_history SET
                 ocr_text = CASE WHEN (?4 & 2) != 0 THEN ?2 ELSE ocr_text END,
                 qr_payloads = CASE WHEN (?4 & 1) != 0 THEN ?3 ELSE qr_payloads END,
                 index_state = CASE WHEN index_version = ?5 THEN (index_state | ?4) ELSE ?4 END,
                 index_failures = CASE
                     WHEN ?7 = 0 THEN 0
                     WHEN index_version = ?5 THEN index_failures + 1
                     ELSE 1
                 END,
                 index_version = ?5,
                 indexed_at = ?6
             WHERE id = ?1 AND kind = 'image'",
            params![
                id,
                ocr_text,
                qr_json,
                settled_bits,
                version,
                indexed_at,
                i64::from(failed)
            ],
        )?;
        Ok(())
    }

    /// Records a failed analysis attempt at `version` so the row is retried with a bounded
    /// cap per pipeline version.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the `UPDATE` fails.
    pub(crate) fn record_index_failure(
        &self,
        id: i64,
        version: i64,
    ) -> Result<(), rusqlite::Error> {
        let indexed_at = ZonedDateTime::now()
            .strftime("%Y-%m-%d %H:%M:%S")
            .to_string();
        let conn = self.lock_conn();
        conn.execute(
            "UPDATE clipboard_history
             SET index_state = CASE WHEN index_version = ?3 THEN index_state ELSE 0 END,
                 index_failures = CASE WHEN index_version = ?3 THEN index_failures + 1 ELSE 1 END,
                 index_version = ?3,
                 indexed_at = ?2
             WHERE id = ?1 AND kind = 'image'",
            params![id, indexed_at, version],
        )?;
        Ok(())
    }

    /// Returns the newest image that still needs analysis for the enabled engines.
    ///
    /// `backfill_limit` of `0` means “all images”; a positive value restricts the scan to the
    /// newest N image rows.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the query fails.
    pub(crate) fn next_image_to_index(
        &self,
        version: i64,
        qr_enabled: bool,
        ocr_enabled: bool,
        backfill_limit: u32,
    ) -> Result<Option<i64>, rusqlite::Error> {
        let window_active = i64::from(backfill_limit > 0);
        let window_offset = if backfill_limit > 0 {
            i64::from(backfill_limit - 1)
        } else {
            0
        };
        let conn = self.lock_conn();
        conn.query_row(
            "SELECT id FROM clipboard_history
             WHERE kind = 'image'
               AND (index_version < ?1 OR index_failures < ?6)
               AND (
                   index_version < ?1
                   OR (?2 = 1 AND (index_state & 1) = 0)
                   OR (?3 = 1 AND (index_state & 2) = 0)
               )
               AND (
                   ?4 = 0
                   OR id >= COALESCE((
                       SELECT id FROM clipboard_history
                       WHERE kind = 'image'
                       ORDER BY id DESC LIMIT 1 OFFSET ?5
                   ), 0)
               )
             ORDER BY id DESC
             LIMIT 1",
            params![
                version,
                i64::from(qr_enabled),
                i64::from(ocr_enabled),
                window_active,
                window_offset,
                MAX_INDEX_FAILURES
            ],
            |row| row.get(0),
        )
        .optional()
    }

    /// Returns whether any image still needs analysis, including rows outside the in-memory window.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the query fails.
    pub(crate) fn has_pending_image_index(
        &self,
        version: i64,
        qr_enabled: bool,
        ocr_enabled: bool,
        backfill_limit: u32,
    ) -> Result<bool, rusqlite::Error> {
        let window_active = i64::from(backfill_limit > 0);
        let window_offset = if backfill_limit > 0 {
            i64::from(backfill_limit - 1)
        } else {
            0
        };
        let conn = self.lock_conn();
        conn.query_row(
            "SELECT EXISTS(
                 SELECT 1 FROM clipboard_history
                 WHERE kind = 'image'
                   AND (index_version < ?1 OR index_failures < ?6)
                   AND (
                       index_version < ?1
                       OR (?2 = 1 AND (index_state & 1) = 0)
                       OR (?3 = 1 AND (index_state & 2) = 0)
                   )
                   AND (
                       ?4 = 0
                       OR id >= COALESCE((
                           SELECT id FROM clipboard_history
                           WHERE kind = 'image'
                           ORDER BY id DESC LIMIT 1 OFFSET ?5
                       ), 0)
                   )
             )",
            params![
                version,
                i64::from(qr_enabled),
                i64::from(ocr_enabled),
                window_active,
                window_offset,
                MAX_INDEX_FAILURES
            ],
            |row| row.get(0),
        )
    }

    /// Clears derived text for one image and marks it for re-analysis.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the `UPDATE` fails.
    pub(crate) fn reset_image_index(&self, id: i64) -> Result<(), rusqlite::Error> {
        let conn = self.lock_conn();
        conn.execute(
            "UPDATE clipboard_history
             SET index_state = 0, index_failures = 0
             WHERE id = ?1 AND kind = 'image'",
            params![id],
        )?;
        Ok(())
    }

    /// Removes derived text for one image and marks all engines settled at the current
    /// pipeline version so background indexing does not immediately re-populate it.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the `UPDATE` fails.
    pub(crate) fn forget_image_text(&self, id: i64) -> Result<(), rusqlite::Error> {
        let conn = self.lock_conn();
        conn.execute(
            "UPDATE clipboard_history
             SET ocr_text = NULL,
                 qr_payloads = NULL,
                 index_state = ?2,
                 index_version = ?3,
                 index_failures = 0,
                 indexed_at = NULL
             WHERE id = ?1 AND kind = 'image'",
            params![
                id,
                INDEX_STATE_QR_SETTLED | INDEX_STATE_OCR_SETTLED,
                IMAGE_INDEX_VERSION
            ],
        )?;
        Ok(())
    }

    /// Clears derived text for every image row. Returns the number of rows touched.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the `UPDATE` fails.
    pub(crate) fn clear_image_index(&self) -> Result<usize, rusqlite::Error> {
        let conn = self.lock_conn();
        let updated = conn.execute(
            "UPDATE clipboard_history
             SET ocr_text = NULL, qr_payloads = NULL, index_state = 0,
                 index_failures = 0, indexed_at = NULL
             WHERE kind = 'image'",
            [],
        )?;
        Ok(updated)
    }

    /// Clears the recorded source application on every row. Returns the number of rows touched.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the `UPDATE` fails.
    pub(crate) fn clear_source_apps(&self) -> Result<usize, rusqlite::Error> {
        let conn = self.lock_conn();
        let updated = conn.execute(
            "UPDATE clipboard_history
             SET source_app = NULL, source_app_id = NULL",
            [],
        )?;
        Ok(updated)
    }

    /// Returns the total bytes stored in derived image columns, for the worker's budget check.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the query fails.
    pub(crate) fn derived_bytes_total(&self) -> Result<u64, rusqlite::Error> {
        let conn = self.lock_conn();
        let total: i64 = conn.query_row(
            "SELECT COALESCE(SUM(
                 COALESCE(LENGTH(CAST(ocr_text AS BLOB)), 0)
                 + COALESCE(LENGTH(CAST(qr_payloads AS BLOB)), 0)
             ), 0)
             FROM clipboard_history
             WHERE kind = 'image'",
            [],
            |row| row.get(0),
        )?;
        Ok(total.max(0).cast_unsigned())
    }

    /// Toggles whether a non-image, non-files history entry is classified as `secret`.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the lookup or `UPDATE` fails.
    pub(crate) fn set_item_secret(&self, id: i64, is_secret: bool) -> Result<(), rusqlite::Error> {
        let conn = self.lock_conn();
        let mut stmt = conn.prepare("SELECT kind, content FROM clipboard_history WHERE id = ?1")?;
        let mut rows = stmt.query(params![id])?;
        let Some(row) = rows.next()? else {
            return Ok(());
        };
        let kind_str: String = row.get(0)?;
        if kind_str == "image" || kind_str == "files" {
            return Ok(());
        }
        let content: String = row.get(1)?;
        drop(rows);
        drop(stmt);

        let new_kind = if is_secret {
            "secret"
        } else if is_valid_url(&content) {
            "url"
        } else if crate::color::parse_color(&content).is_some() {
            "color"
        } else if crate::code::detect_code_language(&content).is_some() {
            "code"
        } else {
            "text"
        };

        if is_secret {
            // Secrets never retain RTF/HTML representations (which can carry hidden links,
            // comments, or styled markup). With `PRAGMA secure_delete = ON`, setting the
            // columns to `NULL` overwrites their SQLite pages on disk.
            conn.execute(
                "UPDATE clipboard_history
                 SET kind = ?1, content_rtf = NULL, content_html = NULL
                 WHERE id = ?2",
                params![new_kind, id],
            )?;
        } else {
            conn.execute(
                "UPDATE clipboard_history SET kind = ?1 WHERE id = ?2",
                params![new_kind, id],
            )?;
        }
        Ok(())
    }

    /// Updates the user annotation (label and notes) for a history entry.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the `UPDATE` fails.
    pub(crate) fn set_item_annotation(
        &self,
        id: i64,
        label: Option<&str>,
        notes: Option<&str>,
    ) -> Result<(), rusqlite::Error> {
        let label = normalize_annotation_field(label);
        let notes = normalize_annotation_field(notes);
        let conn = self.lock_conn();
        conn.execute(
            "UPDATE clipboard_history SET label = ?1, notes = ?2 WHERE id = ?3",
            params![label, notes, id],
        )?;
        Ok(())
    }

    /// Toggles the pinned (prune/clear-protected) state of a history entry and returns the new state.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the lookup or `UPDATE` fails.
    pub(crate) fn toggle_item_pin(&self, id: i64) -> Result<bool, rusqlite::Error> {
        let conn = self.lock_conn();
        let mut stmt = conn.prepare(
            "UPDATE clipboard_history SET is_pinned = 1 - is_pinned WHERE id = ?1 RETURNING is_pinned",
        )?;
        let mut rows = stmt.query(params![id])?;
        let Some(row) = rows.next()? else {
            return Ok(false);
        };
        let is_pinned: i64 = row.get(0).unwrap_or(0);
        Ok(is_pinned != 0)
    }

    /// Inserts a manually created secret entry directly into the encrypted database.
    /// This does not touch the OS clipboard. Callers pass `is_pinned = true` when saving
    /// long-lived credentials that should survive history pruning and Clear All.
    /// Returns the new row id.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the insert transaction fails.
    pub(crate) fn insert_manual_secret(
        &self,
        secret: &str,
        label: Option<&str>,
        notes: Option<&str>,
        is_pinned: bool,
    ) -> Result<i64, rusqlite::Error> {
        let label = normalize_annotation_field(label);
        let notes = normalize_annotation_field(notes);
        let (now, max_limit) = self.insert_context();

        let mut conn = self.lock_conn();
        let tx = conn.transaction()?;

        if let Some((last_kind, last_content)) = Self::last_text_entry(&tx)? {
            if last_kind == "secret" && last_content == secret {
                // Promote existing identical secret instead of creating a duplicate row.
                tx.execute(
                    "UPDATE clipboard_history
                     SET created_at = ?1, label = COALESCE(?2, label), notes = COALESCE(?3, notes), is_pinned = MAX(is_pinned, ?4)
                     WHERE id = (SELECT id FROM clipboard_history WHERE kind = 'secret' AND content = ?5 ORDER BY id DESC LIMIT 1)",
                    params![now, label, notes, i64::from(is_pinned), secret],
                )?;
                let id: i64 = tx.query_row(
                    "SELECT id FROM clipboard_history WHERE kind = 'secret' AND content = ?1 ORDER BY id DESC LIMIT 1",
                    params![secret],
                    |row| row.get(0),
                )?;
                Self::prune_in_tx(&tx, max_limit)?;
                tx.commit()?;
                return Ok(id);
            }
        }

        let existing = Self::existing_secret_metadata(&tx, secret)?;
        tx.execute(
            "DELETE FROM clipboard_history WHERE content = ?1 AND kind = 'secret'",
            params![secret],
        )?;

        let (existing_label, existing_notes, existing_is_pinned) =
            existing.unwrap_or((None, None, false));
        let merged_label = label.or(existing_label);
        let merged_notes = notes.or(existing_notes);
        let merged_is_pinned = is_pinned || existing_is_pinned;
        tx.execute(
            "INSERT INTO clipboard_history (kind, content, created_at, label, notes, is_pinned)
             VALUES ('secret', ?1, ?2, ?3, ?4, ?5)",
            params![
                secret,
                now,
                merged_label,
                merged_notes,
                i64::from(merged_is_pinned)
            ],
        )?;
        let new_id = tx.last_insert_rowid();
        Self::prune_in_tx(&tx, max_limit)?;
        tx.commit()?;
        Ok(new_id)
    }

    /// Deletes a specific entry by its primary key ID.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the `DELETE` fails.
    #[cfg(test)]
    pub(crate) fn delete(&self, id: i64) -> Result<(), rusqlite::Error> {
        let conn = self.lock_conn();
        conn.execute("DELETE FROM clipboard_history WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Captures all columns of row `id` and deletes it inside a single transaction so
    /// the caller can offer an instant, lossless Undo without re-encrypting or losing
    /// annotations, OCR/QR metadata, or image bytes.
    pub(crate) fn delete_with_snapshot(
        &self,
        id: i64,
    ) -> Result<Option<DeletedItemSnapshot>, rusqlite::Error> {
        let mut conn = self.lock_conn();
        let tx = conn.transaction()?;
        let snapshot = tx
            .query_row(
                "SELECT id, kind, content, image_data, width, height, created_at, label, notes, \
                 is_pinned, is_excel, ocr_text, qr_payloads, index_state, index_version, \
                 index_failures, indexed_at, source_app, source_app_id, content_rtf, content_html \
                 FROM clipboard_history WHERE id = ?1",
                params![id],
                |row| {
                    Ok(DeletedItemSnapshot {
                        id: row.get(0)?,
                        kind: row.get(1)?,
                        content: zeroize::Zeroizing::new(row.get::<_, String>(2)?),
                        image_data: row.get(3)?,
                        width: row.get(4)?,
                        height: row.get(5)?,
                        created_at: row.get(6)?,
                        label: row.get(7)?,
                        notes: row.get(8)?,
                        is_pinned: row.get(9)?,
                        is_excel: row.get(10)?,
                        ocr_text: row.get(11)?,
                        qr_payloads: row.get(12)?,
                        index_state: row.get(13)?,
                        index_version: row.get(14)?,
                        index_failures: row.get(15)?,
                        indexed_at: row.get(16)?,
                        source_app: row.get(17)?,
                        source_app_id: row.get(18)?,
                        content_rtf: row.get(19)?,
                        content_html: row.get(20)?,
                    })
                },
            )
            .optional()?;
        if snapshot.is_some() {
            tx.execute("DELETE FROM clipboard_history WHERE id = ?1", params![id])?;
        }
        tx.commit()?;
        Ok(snapshot)
    }

    /// Re-inserts a previously deleted row snapshot with its original `id` and metadata.
    pub(crate) fn restore_deleted_snapshot(
        &self,
        snap: &DeletedItemSnapshot,
    ) -> Result<(), rusqlite::Error> {
        let conn = self.lock_conn();
        conn.execute(
            "INSERT OR REPLACE INTO clipboard_history \
             (id, kind, content, image_data, width, height, created_at, label, notes, \
              is_pinned, is_excel, ocr_text, qr_payloads, index_state, index_version, \
              index_failures, indexed_at, source_app, source_app_id, content_rtf, content_html) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21)",
            params![
                snap.id,
                snap.kind,
                snap.content.as_str(),
                snap.image_data,
                snap.width,
                snap.height,
                snap.created_at,
                snap.label,
                snap.notes,
                snap.is_pinned,
                snap.is_excel,
                snap.ocr_text,
                snap.qr_payloads,
                snap.index_state,
                snap.index_version,
                snap.index_failures,
                snap.indexed_at,
                snap.source_app,
                snap.source_app_id,
                snap.content_rtf,
                snap.content_html,
            ],
        )?;
        Ok(())
    }

    /// Deletes unpinned history and then securely compacts the database and WAL
    /// so previously deleted secrets do not linger on disk. Pinned items
    /// are always preserved.
    ///
    /// # Errors
    /// Returns [`ClearError::Delete`] if row deletion fails, or
    /// [`ClearError::Compaction`] if rows were removed but `VACUUM` or WAL
    /// truncation failed. Callers must not report success for either case.
    pub(crate) fn clear(&self) -> Result<(), ClearError> {
        let conn = self.lock_conn();
        conn.execute("DELETE FROM clipboard_history WHERE is_pinned = 0", [])
            .map_err(|error| ClearError::Delete(Box::new(error)))?;

        let vacuum_error = conn.execute_batch("VACUUM;").err().map(Box::new);
        let wal_checkpoint_error = conn
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .err()
            .map(Box::new);

        if let Some(error) = &vacuum_error {
            crate::logging::log_message(
                "ERROR",
                &format!("Failed to VACUUM database after clear: {error}"),
            );
        }
        if let Some(error) = &wal_checkpoint_error {
            crate::logging::log_message(
                "ERROR",
                &format!("Failed to truncate WAL after clear: {error}"),
            );
        }

        if vacuum_error.is_some() || wal_checkpoint_error.is_some() {
            return Err(ClearError::Compaction {
                vacuum: vacuum_error,
                wal_checkpoint: wal_checkpoint_error,
            });
        }
        Ok(())
    }

    /// Fetches a setting value by key from the database.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the query or row extraction fails.
    pub(crate) fn get_setting(&self, key: &str) -> Result<Option<String>, rusqlite::Error> {
        let conn = self.lock_conn();
        let mut stmt = conn.prepare("SELECT value FROM app_settings WHERE key = ?1")?;
        let mut rows = stmt.query([key])?;
        if let Some(row) = rows.next()? {
            Ok(Some(row.get(0)?))
        } else {
            Ok(None)
        }
    }

    /// Stores or updates a setting value by key.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if the upsert fails.
    pub(crate) fn set_setting(&self, key: &str, value: &str) -> Result<(), rusqlite::Error> {
        let conn = self.lock_conn();
        conn.execute(
            "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// Validates that `path` is a `SQLCipher` database that can be opened with
    /// `encryption_key` and contains the expected clipboard schema.
    ///
    /// # Errors
    /// Returns a descriptive error if the file cannot be opened, keyed, or validated.
    pub(crate) fn validate_backup_file(path: &Path, encryption_key: &str) -> Result<(), String> {
        let conn =
            Connection::open(path).map_err(|e| format!("Failed to open backup file: {e}"))?;
        conn.pragma_update(None, "key", encryption_key)
            .map_err(|e| format!("Failed to decrypt backup (wrong key or invalid file): {e}"))?;
        let _: i64 = conn
            .query_row("SELECT count(*) FROM sqlite_master", [], |row| row.get(0))
            .map_err(|e| format!("Failed to read backup (wrong key or invalid file): {e}"))?;
        let has_history: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='clipboard_history'",
                [],
                |row| row.get(0),
            )
            .map_err(|e| format!("Failed to validate backup schema: {e}"))?;
        if has_history == 0 {
            return Err("Backup does not contain a CipherClipboard history table".to_string());
        }
        Ok(())
    }

    /// Exports a consistent encrypted backup of the database to `dest`.
    ///
    /// Uses the SQLite Online Backup API against the live `SQLCipher` connection,
    /// so the app can remain running. The backup is written to a temporary file
    /// in the destination directory, permissions are restricted, then it is
    /// atomically renamed into place.
    ///
    /// # Errors
    /// Returns a descriptive error if the backup cannot be created, keyed,
    /// permission-restricted, or renamed.
    pub(crate) fn export_backup(&self, dest: &Path, encryption_key: &str) -> Result<(), String> {
        let parent = dest
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .ok_or_else(|| "Backup destination must have a parent directory".to_string())?;
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create backup directory: {e}"))?;

        let file_name = dest
            .file_name()
            .and_then(std::ffi::OsStr::to_str)
            .ok_or_else(|| "Backup destination filename is invalid".to_string())?;
        let tmp_path = parent.join(format!(".{file_name}.tmp-{}", std::process::id()));
        let _ = std::fs::remove_file(&tmp_path);

        let result = (|| -> Result<(), String> {
            crate::platform::fs_security::create_restricted_empty_file(&tmp_path)
                .map_err(|e| format!("Failed to create restricted backup file: {e}"))?;
            let mut dst_conn = Connection::open(&tmp_path)
                .map_err(|e| format!("Failed to create backup file: {e}"))?;
            dst_conn
                .pragma_update(None, "key", encryption_key)
                .map_err(|e| format!("Failed to key backup database: {e}"))?;
            dst_conn
                .execute_batch("PRAGMA cipher_memory_security = ON;")
                .map_err(|e| format!("Failed to configure backup database: {e}"))?;

            let src_conn = self.lock_conn();
            let backup = rusqlite::backup::Backup::new(&src_conn, &mut dst_conn)
                .map_err(|e| format!("Failed to initialize backup: {e}"))?;
            backup
                .run_to_completion(
                    100,
                    std::time::Duration::ZERO,
                    None::<fn(rusqlite::backup::Progress)>,
                )
                .map_err(|e| format!("Failed to export backup: {e}"))?;
            drop(backup);
            drop(src_conn);
            drop(dst_conn);

            if crate::platform::fs_security::set_restricted_permissions(&tmp_path) {
                return Err("Failed to set restrictive permissions on backup file".to_string());
            }

            crate::platform::fs_security::replace_file_atomically(&tmp_path, dest)
                .map_err(|e| format!("Failed to finalize backup file: {e}"))?;
            Ok(())
        })();

        if result.is_err() {
            let _ = std::fs::remove_file(&tmp_path);
        }
        result
    }
}

#[cfg(test)]
mod tests;
