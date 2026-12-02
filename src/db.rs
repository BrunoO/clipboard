use jiff::ZonedDateTime;
use rusqlite::{params, Connection, OptionalExtension, Result};
use std::fmt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Represents the type of clipboard content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ItemKind {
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
#[derive(Debug, Clone)]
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

struct DatabaseInner {
    conn: Mutex<Connection>,
    max_db_bytes: AtomicU64,
    ignore_concealed: AtomicBool,
    auto_detect_secrets: AtomicBool,
    skip_capture: Mutex<Option<SkipCaptureTarget>>,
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
        ffi_err.extended_code == 1 && msg.starts_with("duplicate column name")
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
        let _ = conn.execute(
            "ALTER TABLE clipboard_history RENAME COLUMN in_vault TO is_pinned",
            [],
        );

        for sql in [
            "ALTER TABLE clipboard_history ADD COLUMN kind TEXT NOT NULL DEFAULT 'text'",
            "ALTER TABLE clipboard_history ADD COLUMN image_data BLOB",
            "ALTER TABLE clipboard_history ADD COLUMN width INTEGER",
            "ALTER TABLE clipboard_history ADD COLUMN height INTEGER",
            "ALTER TABLE clipboard_history ADD COLUMN label TEXT",
            "ALTER TABLE clipboard_history ADD COLUMN notes TEXT",
            "ALTER TABLE clipboard_history ADD COLUMN is_pinned INTEGER NOT NULL DEFAULT 0",
            "ALTER TABLE clipboard_history ADD COLUMN is_excel INTEGER NOT NULL DEFAULT 0",
        ] {
            if let Err(e) = conn.execute(sql, []) {
                if !is_duplicate_column_error(&e) {
                    return Err(DbOpenError::Migration { sql, source: e });
                }
            }
        }
        conn.execute_batch(
            "DROP INDEX IF EXISTS idx_clipboard_history_in_vault;
             CREATE INDEX IF NOT EXISTS idx_clipboard_history_pinned ON clipboard_history(is_pinned, id DESC);",
        )?;

        Ok(Self(Arc::new(DatabaseInner {
            conn: Mutex::new(conn),
            max_db_bytes: AtomicU64::new(100 * 1024 * 1024),
            ignore_concealed: AtomicBool::new(true),
            auto_detect_secrets: AtomicBool::new(true),
            skip_capture: Mutex::new(None),
        })))
    }

    /// Acquires the database mutex, recovering from poison if a previous thread panicked.
    fn lock_conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.0.conn.lock().unwrap_or_else(|poisoned| {
            eprintln!("⚠️ Database mutex recovered from poison");
            poisoned.into_inner()
        })
    }

    /// Acquires the skip-capture mutex, recovering from poison if a previous thread panicked.
    fn lock_skip_capture(&self) -> std::sync::MutexGuard<'_, Option<SkipCaptureTarget>> {
        self.0.skip_capture.lock().unwrap_or_else(|poisoned| {
            eprintln!("⚠️ Skip-capture mutex recovered from poison");
            poisoned.into_inner()
        })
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

    /// Synchronizes runtime atomic settings flags from persistent application settings.
    pub(crate) fn apply_settings(&self, settings: &crate::settings::AppSettings) {
        self.set_max_db_bytes(settings.max_db_bytes());
        self.set_ignore_concealed(settings.ignore_concealed);
        self.set_auto_detect_secrets(settings.auto_detect_secrets);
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
                "SELECT COALESCE(SUM(LENGTH(CAST(content AS BLOB)) + COALESCE(LENGTH(image_data), 0)), 0)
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
            "SELECT id, LENGTH(CAST(content AS BLOB)) + COALESCE(LENGTH(image_data), 0)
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
    ) -> Result<Option<AnnotationMeta>> {
        Self::query_annotation_meta(
            tx,
            "SELECT label, notes, is_pinned
             FROM clipboard_history
             WHERE kind = 'image' AND width = ?1 AND height = ?2 AND image_data = ?3
             ORDER BY id DESC LIMIT 1",
            params![width, height, png_bytes],
        )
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
    pub(crate) fn insert_with_excel(
        &self,
        content: &str,
        is_excel: bool,
    ) -> Result<Option<i64>, rusqlite::Error> {
        // Run CPU-bound classification (secret/URL/color/code heuristics) before
        // acquiring the database mutex so UI reads are not blocked.
        let kind_str = self.classify_text_kind(content);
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
                return Ok(None); // Exact consecutive duplicate, ignore
            }
        }

        // 2. Remove any older duplicate so the item moves to the top of history,
        // preserving any existing vault annotation/metadata.
        let existing = Self::existing_text_metadata(&tx, content)?;
        tx.execute(
            "DELETE FROM clipboard_history
             WHERE content = ?1 AND kind IN ('text', 'url', 'code', 'color', 'secret')",
            params![content],
        )?;

        let (label, notes, is_pinned) = existing.unwrap_or((None, None, false));
        tx.execute(
            "INSERT INTO clipboard_history (kind, content, created_at, label, notes, is_pinned, is_excel)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                kind_str,
                content,
                now,
                label,
                notes,
                i64::from(is_pinned),
                i64::from(is_excel)
            ],
        )?;

        let new_id = tx.last_insert_rowid();

        // 3. Automatically prune older entries beyond max_history
        Self::prune_in_tx(&tx, max_limit)?;
        tx.commit()?;

        Ok(Some(new_id))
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

    /// Inserts a secret/sensitive text entry (e.g., generated password), deduplicating against
    /// existing secret entries and enforcing the `max_history` limit.
    ///
    /// # Errors
    /// Returns the underlying SQLite error if any statement in the insert transaction fails.
    pub(crate) fn insert_secret(&self, content: &str) -> Result<Option<i64>, rusqlite::Error> {
        let (now, max_limit) = self.insert_context();

        let mut conn = self.lock_conn();
        let tx = conn.transaction()?;

        if let Some((last_kind, last_content)) = Self::last_text_entry(&tx)? {
            if last_kind == "secret" && last_content == content {
                return Ok(None);
            }
        }

        let existing = Self::existing_secret_metadata(&tx, content)?;
        tx.execute(
            "DELETE FROM clipboard_history WHERE content = ?1 AND kind = 'secret'",
            params![content],
        )?;

        let (label, notes, is_pinned) = existing.unwrap_or((None, None, false));
        tx.execute(
            "INSERT INTO clipboard_history (kind, content, created_at, label, notes, is_pinned)
             VALUES ('secret', ?1, ?2, ?3, ?4, ?5)",
            params![content, now, label, notes, i64::from(is_pinned)],
        )?;

        let new_id = tx.last_insert_rowid();

        Self::prune_in_tx(&tx, max_limit)?;
        tx.commit()?;

        Ok(Some(new_id))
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
    pub(crate) fn insert_files(
        &self,
        serialized_urls: &str,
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
        tx.execute(
            "DELETE FROM clipboard_history WHERE content = ?1 AND kind = 'files'",
            params![serialized_urls],
        )?;

        let (label, notes, is_pinned) = existing.unwrap_or((None, None, false));
        tx.execute(
            "INSERT INTO clipboard_history (kind, content, created_at, label, notes, is_pinned)
             VALUES ('files', ?1, ?2, ?3, ?4, ?5)",
            params![serialized_urls, now, label, notes, i64::from(is_pinned)],
        )?;

        let new_id = tx.last_insert_rowid();

        Self::prune_in_tx(&tx, max_limit)?;
        tx.commit()?;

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
    pub(crate) fn insert_image(
        &self,
        width: u32,
        height: u32,
        png_bytes: &[u8],
    ) -> Result<Option<i64>, rusqlite::Error> {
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
                            return Ok(None); // Exact consecutive duplicate, ignore
                        }
                    }
                }
            }
        }

        // 2. Remove any older duplicate image so the new copy moves to the top,
        // preserving any existing vault annotation/pin metadata.
        let existing = Self::existing_image_metadata(&tx, width, height, png_bytes)?;
        tx.execute(
            "DELETE FROM clipboard_history
             WHERE kind = 'image' AND width = ?1 AND height = ?2 AND image_data = ?3",
            params![width, height, png_bytes],
        )?;

        let (label, notes, is_pinned) = existing.unwrap_or((None, None, false));
        tx.execute(
            "INSERT INTO clipboard_history (kind, content, image_data, width, height, created_at, label, notes, is_pinned)
             VALUES ('image', ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                content,
                png_bytes,
                width,
                height,
                now,
                label,
                notes,
                i64::from(is_pinned)
            ],
        )?;

        let new_id = tx.last_insert_rowid();

        // 3. Automatically prune older entries beyond max_history
        Self::prune_in_tx(&tx, max_limit)?;
        tx.commit()?;

        Ok(Some(new_id))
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
        let extract_row = |row: &rusqlite::Row| -> Result<RawRecentRow, rusqlite::Error> {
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
            })
        };

        if let Some(pattern) = search_pattern {
            let mut stmt = conn.prepare(
                "SELECT id, kind, content, width, height, created_at, label, notes, is_pinned, is_excel
                 FROM clipboard_history
                 WHERE (
                     CASE WHEN kind = 'secret' THEN
                         (COALESCE(label, '') LIKE ?1 ESCAPE '\\' OR COALESCE(notes, '') LIKE ?1 ESCAPE '\\')
                     WHEN kind = 'files' THEN
                         1
                     ELSE
                         (content LIKE ?1 ESCAPE '\\' OR COALESCE(label, '') LIKE ?1 ESCAPE '\\' OR COALESCE(notes, '') LIKE ?1 ESCAPE '\\')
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
                "SELECT id, kind, content, width, height, created_at, label, notes, is_pinned, is_excel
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

        conn.execute(
            "UPDATE clipboard_history SET kind = ?1 WHERE id = ?2",
            params![new_kind, id],
        )?;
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
    pub(crate) fn delete(&self, id: i64) -> Result<(), rusqlite::Error> {
        let conn = self.lock_conn();
        conn.execute("DELETE FROM clipboard_history WHERE id = ?1", params![id])?;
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
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn test_hex_key(seed: u64) -> String {
        format!("{seed:016x}").repeat(4)
    }

    #[test]
    fn test_open_and_insert() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("test.db");
        let db = Database::open(&db_path, &test_hex_key(1)).expect("Failed to open encrypted db");

        let id = db.insert("Hello World").expect("Insert failed");
        assert_eq!(id, Some(1));

        let items = db.get_recent(10, None).expect("Query failed");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, ItemKind::Text);
        assert_eq!(items[0].content, "Hello World");
    }

    #[test]
    fn test_insert_image_and_deduplication() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("image_test.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

        let dummy_png = vec![137, 80, 78, 71, 13, 10, 26, 10, 1, 2, 3, 4];
        let id = db.insert_image(320, 240, &dummy_png).unwrap();
        assert_eq!(id, Some(1));

        // Duplicate insert should be skipped
        let dup = db.insert_image(320, 240, &dummy_png).unwrap();
        assert_eq!(dup, None);

        let items = db.get_recent(10, None).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, ItemKind::Image);
        assert_eq!(items[0].width, Some(320));
        assert_eq!(items[0].height, Some(240));

        let loaded = db.get_image_data(items[0].id).unwrap();
        assert_eq!(loaded.as_deref(), Some(dummy_png.as_slice()));
        assert_eq!(db.get_image_data(999).unwrap(), None);
    }

    #[test]
    fn test_deduplication() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("dedup.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

        let first = db.insert("Duplicate content").unwrap();
        assert!(first.is_some());

        let second = db.insert("Duplicate content").unwrap();
        assert_eq!(second, None, "Consecutive identical insert must be skipped");

        let items = db.get_recent(10, None).unwrap();
        assert_eq!(items.len(), 1);

        // Alternating deduplication: A -> B -> A promotes A to the top
        let id_a1 = db.insert("Alpha").unwrap().unwrap();
        let _id_b = db.insert("Beta").unwrap().unwrap();
        let id_a2 = db.insert("Alpha").unwrap().unwrap();
        assert_ne!(id_a1, id_a2, "Re-copied item should receive new highest id");

        let items_alt = db.get_recent(10, None).unwrap();
        // Should only have "Alpha", "Beta", and "Duplicate content" (3 items total, no duplicate Alpha)
        assert_eq!(items_alt.len(), 3);
        assert_eq!(items_alt[0].content, "Alpha");
        assert_eq!(items_alt[1].content, "Beta");
        assert_eq!(items_alt[2].content, "Duplicate content");
    }

    #[test]
    fn test_history_auto_pruning() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("prune.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

        // Each "Item N" is 6 bytes; 18 bytes fits exactly 3 items
        db.set_max_db_bytes(18);
        assert_eq!(db.max_db_bytes(), 18);

        db.insert("Item 1").unwrap();
        db.insert("Item 2").unwrap();
        db.insert("Item 3").unwrap();
        db.insert("Item 4").unwrap();
        db.insert("Item 5").unwrap();

        let items = db.get_recent(10, None).unwrap();
        assert_eq!(items.len(), 3, "Database must prune beyond max_db_bytes");
        assert_eq!(items[0].content, "Item 5");
        assert_eq!(items[1].content, "Item 4");
        assert_eq!(items[2].content, "Item 3");

        // Explicit manual prune to 12 bytes (2 items)
        let purged = db.prune_by_size(12).unwrap();
        assert_eq!(purged, 1);
        let items_pruned = db.get_recent(10, None).unwrap();
        assert_eq!(items_pruned.len(), 2);
        assert_eq!(items_pruned[0].content, "Item 5");
        assert_eq!(items_pruned[1].content, "Item 4");

        // Even if a single newest entry exceeds the budget, it is always preserved
        let purged_tiny = db.prune_by_size(1).unwrap();
        assert_eq!(purged_tiny, 1);
        let items_newest = db.get_recent(10, None).unwrap();
        assert_eq!(items_newest.len(), 1);
        assert_eq!(items_newest[0].content, "Item 5");

        // Vacuum database test
        db.vacuum().unwrap();
    }

    #[test]
    fn test_pinned_secrets_preserved_on_prune_and_unpinned_pruned() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("pinned_secrets_prune.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

        // Each "Regular N" is 9 bytes; 18 bytes fits 2 regular items (and evicts older unpinned secret)
        db.set_max_db_bytes(18);

        // Insert a pinned secret and an unpinned secret
        let pinned_secret_id = db.insert_secret("PinnedSecret123").unwrap().unwrap();
        assert!(db.toggle_item_pin(pinned_secret_id).unwrap());
        let unpinned_secret_id = db.insert_secret("EphemeralSecret456").unwrap().unwrap();

        // Insert 2 regular text items: unpinned secret ages out, pinned secret stays
        db.insert("Regular 1").unwrap();
        db.insert("Regular 2").unwrap();

        let items = db.get_recent(10, None).unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].content, "Regular 2");
        assert_eq!(items[1].content, "Regular 1");
        assert_eq!(items[2].id, pinned_secret_id);
        assert_eq!(items[2].kind, ItemKind::Secret);
        assert!(items[2].is_pinned);
        assert!(!items.iter().any(|i| i.id == unpinned_secret_id));

        // Explicit manual prune to 9 bytes: Regular 1 pruned, pinned secret kept
        let purged = db.prune_by_size(9).unwrap();
        assert_eq!(purged, 1);
        let items_after = db.get_recent(10, None).unwrap();
        assert_eq!(items_after.len(), 2);
        assert_eq!(items_after[0].content, "Regular 2");
        assert_eq!(items_after[1].id, pinned_secret_id);

        // Unpinning allows prune_by_size to delete the secret
        assert!(!db.toggle_item_pin(pinned_secret_id).unwrap());
        db.prune_by_size(9).unwrap();
        let items_unpinned = db.get_recent(10, None).unwrap();
        assert_eq!(items_unpinned.len(), 1);
        assert_eq!(items_unpinned[0].content, "Regular 2");
    }

    #[test]
    fn test_search_filter() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("search.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

        db.insert("cargo build --release").unwrap();
        db.insert("git commit -m 'feat: add tests'").unwrap();
        db.insert("cargo clippy --all-targets").unwrap();
        let dummy_png = vec![1, 2, 3];
        db.insert_image(1920, 1080, &dummy_png).unwrap();

        let cargo_items = db.get_recent(10, Some("cargo")).unwrap();
        assert_eq!(cargo_items.len(), 2);

        let git_items = db.get_recent(10, Some("git")).unwrap();
        assert_eq!(git_items.len(), 1);
        assert_eq!(git_items[0].content, "git commit -m 'feat: add tests'");

        let image_items = db.get_recent(10, Some("Image")).unwrap();
        assert_eq!(image_items.len(), 1);
        assert_eq!(image_items[0].kind, ItemKind::Image);

        let empty_search = db.get_recent(10, Some("   ")).unwrap();
        assert_eq!(empty_search.len(), 4);
    }

    #[test]
    fn test_delete_and_clear() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("delete.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

        let id1 = db.insert("First").unwrap().unwrap();
        let id2 = db.insert("Second").unwrap().unwrap();

        db.delete(id1).unwrap();
        let items = db.get_recent(10, None).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, id2);

        db.clear().unwrap();
        let items_after_clear = db.get_recent(10, None).unwrap();
        assert!(items_after_clear.is_empty());
    }

    #[test]
    fn test_invalid_key_fails_to_open() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("crypto_gate.db");

        // 1. Create with correct key
        {
            let db = Database::open(&db_path, &test_hex_key(1)).unwrap();
            db.insert("Secret message").unwrap();
        }

        // 2. Open with wrong key - must fail verification
        let wrong_key = test_hex_key(2);
        let result = Database::open(&db_path, &wrong_key);
        assert!(result.is_err(), "Opening with wrong key must fail");
    }

    #[test]
    fn test_is_valid_url() {
        assert!(is_valid_url("https://github.com/rust-lang/rust"));
        assert!(is_valid_url("http://localhost:8080/dashboard"));
        assert!(is_valid_url("  https://docs.rs/eframe/latest  \n"));
        assert!(!is_valid_url("not a url"));
        assert!(!is_valid_url("ftp://files.example.com"));
        assert!(!is_valid_url("https://"));
        assert!(!is_valid_url("Hello https://github.com world"));
    }

    #[test]
    fn test_insert_url_and_domain_extraction() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("url_test.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

        let id = db
            .insert("https://github.com/BrunoO/clipboard")
            .unwrap()
            .unwrap();
        assert_eq!(id, 1);

        let items = db.get_recent(10, None).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, ItemKind::Url);
        assert_eq!(items[0].url_host().as_deref(), Some("github.com"));

        // Deduplication for URLs
        let dup = db.insert("https://github.com/BrunoO/clipboard").unwrap();
        assert_eq!(dup, None);
    }

    #[test]
    fn test_insert_code_and_detection() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("code_test.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

        let rust_code = "pub fn add(x: i32, y: i32) -> i32 {\n    x + y\n}";
        let id = db.insert(rust_code).unwrap().unwrap();
        assert_eq!(id, 1);

        let items = db.get_recent(10, None).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, ItemKind::Code);
        assert_eq!(
            items[0].code_language(),
            Some(crate::code::CodeLanguage::Rust)
        );

        // Deduplication for code
        let dup = db.insert(rust_code).unwrap();
        assert_eq!(dup, None);
    }

    #[test]
    fn test_insert_color_and_detection() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("color_test.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

        let hex_color = "#FF5733";
        let id = db.insert(hex_color).unwrap().unwrap();
        assert_eq!(id, 1);

        let items = db.get_recent(10, None).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, ItemKind::Color);
        let parsed = items[0].parsed_color().expect("Should parse color");
        assert_eq!(parsed.r, 255);
        assert_eq!(parsed.g, 87);
        assert_eq!(parsed.b, 51);
        assert_eq!(parsed.to_hex(), "#FF5733");

        // Deduplication for colors
        let dup = db.insert(hex_color).unwrap();
        assert_eq!(dup, None);
    }

    #[test]
    fn test_settings_persistence() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("settings_test.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

        assert_eq!(db.get_setting("hotkey").unwrap(), None);

        db.set_setting("hotkey", "CtrlShiftV").unwrap();
        assert_eq!(
            db.get_setting("hotkey").unwrap(),
            Some("CtrlShiftV".to_string())
        );

        // Test overwrite / upsert
        db.set_setting("hotkey", "AltSpace").unwrap();
        assert_eq!(
            db.get_setting("hotkey").unwrap(),
            Some("AltSpace".to_string())
        );
    }

    #[test]
    fn test_insert_secret_and_toggle_secret() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("secret_test.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

        let secret = format!("fixture-{:08x}", 0x005E_C3E7);
        let id = db
            .insert_secret(&secret)
            .unwrap()
            .expect("Should insert secret");
        let items = db.get_recent(10, None).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, ItemKind::Secret);

        // Consecutive duplicate secret is ignored
        assert_eq!(db.insert_secret(&secret).unwrap(), None);

        // Unmarking secret restores auto-detected kind (text)
        db.set_item_secret(id, false).unwrap();
        let items = db.get_recent(10, None).unwrap();
        assert_eq!(items[0].kind, ItemKind::Text);

        // Marking back as secret
        db.set_item_secret(id, true).unwrap();
        let items = db.get_recent(10, None).unwrap();
        assert_eq!(items[0].kind, ItemKind::Secret);
    }

    #[test]
    fn test_auto_detect_secrets_on_insert() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("auto_detect_secret_test.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

        let token = format!("ghp_{}", "a1".repeat(20));
        db.insert(&token).unwrap().expect("Should insert token");
        let items = db.get_recent(10, None).unwrap();
        assert_eq!(items[0].kind, ItemKind::Secret);

        // When disabled, a newly inserted token is not classified as secret
        db.set_auto_detect_secrets(false);
        let token2 = format!("{}-proj-{}", "sk", "fixture".repeat(5));
        db.insert(&token2).unwrap().expect("Should insert token2");
        let items = db.get_recent(10, None).unwrap();
        assert_ne!(items[0].kind, ItemKind::Secret);
    }

    #[test]
    fn test_secure_delete_and_wal_truncate_on_clear() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("secure_delete_test.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

        let secure_delete: i64 = db
            .lock_conn()
            .query_row("PRAGMA secure_delete;", [], |row| row.get(0))
            .unwrap();
        assert_eq!(secure_delete, 1, "PRAGMA secure_delete must be ON");

        db.insert_secret(&format!("fixture-{:08x}", 0x0000_C1EA))
            .unwrap();
        db.clear().unwrap();

        let wal_path = dir.path().join("secure_delete_test.db-wal");
        if let Ok(meta) = std::fs::metadata(&wal_path) {
            assert_eq!(
                meta.len(),
                0,
                "WAL file must be truncated to 0 bytes after clear()"
            );
        }
    }

    #[test]
    fn test_clear_reports_delete_failure() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("clear_delete_failure.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();
        db.insert("fixture entry").unwrap();

        db.lock_conn()
            .pragma_update(None, "query_only", "ON")
            .unwrap();

        assert!(matches!(db.clear(), Err(ClearError::Delete(_))));
    }

    #[test]
    fn test_clear_reports_compaction_failure_after_deleting_rows() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("clear_compaction_failure.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();
        db.insert("fixture entry").unwrap();

        // An open transaction on the same connection makes VACUUM fail after
        // the DELETE succeeds, exercising the compaction error path.
        db.lock_conn().execute_batch("BEGIN").unwrap();
        let result = db.clear();
        db.lock_conn().execute_batch("ROLLBACK").unwrap();

        assert!(matches!(
            result,
            Err(ClearError::Compaction {
                vacuum: Some(_),
                ..
            })
        ));
    }

    #[test]
    fn test_search_escapes_wildcards_and_excludes_secrets() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("search_security_test.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

        db.insert("100% pure rust").unwrap();
        db.insert("snake_case_name").unwrap();
        db.insert("plain hello world").unwrap();
        let marker = format!("{}-{}", "top", "secret");
        db.insert_secret(&format!("my-{marker}-password-999"))
            .unwrap();

        // '%' must match literally, not act as a wildcard matching all rows
        let pct_hits = db.get_recent(10, Some("%")).unwrap();
        assert_eq!(pct_hits.len(), 1);
        assert_eq!(pct_hits[0].content, "100% pure rust");

        // '_' must match literally, not act as a single-char wildcard
        let underscore_hits = db.get_recent(10, Some("_")).unwrap();
        assert_eq!(underscore_hits.len(), 1);
        assert_eq!(underscore_hits[0].content, "snake_case_name");

        // Masked secrets must not be probeable via search
        let secret_hits = db.get_recent(10, Some(marker.as_str())).unwrap();
        assert!(secret_hits.is_empty());

        // Unfiltered query still returns the secret (so it appears in History/Vault views)
        let all = db.get_recent(10, None).unwrap();
        assert_eq!(all.len(), 4);
    }

    #[test]
    fn test_prune_in_tx_failure_rolls_back_insert() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("prune_failure_rollback.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();
        // Each "initial entry N" is 15 bytes; 30 bytes fits exactly 2 baseline entries
        db.set_max_db_bytes(30);

        // Populate two baseline entries
        let id1 = db
            .insert("initial entry 1")
            .unwrap()
            .expect("insert initial 1");
        let id2 = db
            .insert("initial entry 2")
            .unwrap()
            .expect("insert initial 2");

        // Install a trigger that aborts any DELETE when clipboard_history exceeds 2 rows,
        // cleanly isolating the prune DELETE from deduplication DELETEs.
        db.lock_conn()
            .execute_batch(
                "CREATE TRIGGER abort_prune BEFORE DELETE ON clipboard_history
                 WHEN (SELECT count(*) FROM clipboard_history) > 2
                 BEGIN
                     SELECT RAISE(ABORT, 'forced prune failure');
                 END;",
            )
            .unwrap();

        // 1. insert() path: prune fails, returning Err and rolling back insert
        let insert_res = db.insert("entry 3 - should fail");
        assert!(
            insert_res.is_err(),
            "insert must return Err when prune fails"
        );

        let items = db.get_recent(10, None).unwrap();
        assert_eq!(
            items.len(),
            2,
            "Transaction must rollback, leaving exactly 2 items"
        );
        assert_eq!(items[0].id, id2);
        assert_eq!(items[1].id, id1);

        // 2. insert_secret() path: prune fails, returning Err and rolling back secret insert.
        db.set_max_db_bytes(25);
        let secret_res = db.insert_secret("secret 3 - should fail");
        assert!(
            secret_res.is_err(),
            "insert_secret must return Err when prune fails"
        );

        let items_after_secret = db.get_recent(10, None).unwrap();
        assert_eq!(
            items_after_secret.len(),
            2,
            "Transaction must rollback secret insert"
        );
        assert_eq!(items_after_secret[0].id, id2);
        assert_eq!(items_after_secret[1].id, id1);

        // 3. insert_image() path: prune fails, returning Err and rolling back image insert
        let image_res = db.insert_image(10, 10, &[0x89, b'P', b'N', b'G']);
        assert!(
            image_res.is_err(),
            "insert_image must return Err when prune fails"
        );

        let items_after_image = db.get_recent(10, None).unwrap();
        assert_eq!(
            items_after_image.len(),
            2,
            "Transaction must rollback image insert"
        );
        assert_eq!(items_after_image[0].id, id2);
        assert_eq!(items_after_image[1].id, id1);
    }

    #[test]
    fn test_is_duplicate_column_error_classifier() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("dup_column_classifier.db");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch("CREATE TABLE t (col1 TEXT);").unwrap();

        // Adding col1 again produces an actual duplicate column error
        let dup_err = conn
            .execute("ALTER TABLE t ADD COLUMN col1 TEXT", [])
            .unwrap_err();
        assert!(
            is_duplicate_column_error(&dup_err),
            "Expected duplicate column error to be classified as true"
        );

        // A syntax error or missing table error must NOT be classified as duplicate column error
        let syntax_err = conn.execute("INVALID SQL STATEMENT", []).unwrap_err();
        assert!(
            !is_duplicate_column_error(&syntax_err),
            "Syntax error must not be classified as duplicate column error"
        );

        let missing_table_err = conn
            .execute("ALTER TABLE nonexistent ADD COLUMN col1 TEXT", [])
            .unwrap_err();
        assert!(
            !is_duplicate_column_error(&missing_table_err),
            "Missing table error must not be classified as duplicate column error"
        );
    }

    #[test]
    fn test_schema_migration_unexpected_error_aborts_open() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("migration_failure.db");
        let key = test_hex_key(1);

        // Pre-create an encrypted database where clipboard_history already has the maximum
        // number of columns allowed by SQLite (2000).
        // During Database::open, the migration statement attempting to ALTER TABLE fails because
        // the table exceeds SQLite's column limit. Since this is not a duplicate column error,
        // it exercises the unexpected migration failure abort path.
        {
            let conn = Connection::open(&db_path).unwrap();
            conn.pragma_update(None, "key", &key).unwrap();
            let mut cols = String::with_capacity(2000 * 8);
            for i in 0..1998 {
                use std::fmt::Write as _;
                let _ = write!(cols, ", c{i} INT");
            }
            conn.execute_batch(&format!(
                "CREATE TABLE clipboard_history (id INTEGER PRIMARY KEY, kind TEXT{cols});"
            ))
            .unwrap();
        }

        let open_res = Database::open(&db_path, &key);
        assert!(
            open_res.is_err(),
            "Database::open must fail when schema migration encounters an unexpected error"
        );

        let err = open_res.err().unwrap();
        assert!(matches!(err, DbOpenError::Migration { .. }));
        assert!(std::error::Error::source(&err).is_some());
        let err_msg = err.to_string();
        assert!(
            err_msg.contains(
                "Schema migration failed for `ALTER TABLE clipboard_history ADD COLUMN kind TEXT NOT NULL DEFAULT 'text'`"
            ),
            "Error message must provide migration context with failing SQL statement, got: {err_msg}"
        );
    }

    #[test]
    fn test_database_apply_settings() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("apply_settings.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

        let settings = crate::settings::AppSettings {
            max_db_size_mb: 250,
            ignore_concealed: false,
            auto_detect_secrets: false,
            ..Default::default()
        };

        db.apply_settings(&settings);

        assert_eq!(db.max_db_bytes(), 250 * 1024 * 1024);
        assert!(!db.ignore_concealed());
        assert!(!db.auto_detect_secrets());
    }

    #[test]
    fn test_clipboard_item_precomputed_embedded_colors() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("embedded_colors.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

        db.insert("Theme palette: primary #ff5733 and secondary rgb(0, 128, 255)")
            .unwrap();
        let items = db.get_recent(10, None).unwrap();
        assert_eq!(items.len(), 1);
        let embedded = items[0].embedded_colors();
        assert_eq!(embedded.len(), 2);
        assert_eq!(embedded[0].to_hex(), "#FF5733");
    }

    #[test]
    fn test_schema_migration_adds_annotation_columns() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("annotation_migration.db");
        let key = test_hex_key(1);

        {
            let conn = Connection::open(&db_path).unwrap();
            conn.pragma_update(None, "key", &key).unwrap();
            conn.execute_batch(
                "CREATE TABLE clipboard_history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    kind TEXT NOT NULL DEFAULT 'text',
                    content TEXT NOT NULL,
                    image_data BLOB,
                    width INTEGER,
                    height INTEGER,
                    created_at TEXT NOT NULL
                );
                CREATE TABLE app_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                INSERT INTO clipboard_history (kind, content, created_at) VALUES ('text', 'old', '2026-01-01 00:00:00');",
            )
            .unwrap();
        }

        let db = Database::open(&db_path, &key).unwrap();
        let items = db.get_recent(10, None).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].label, None);
        assert_eq!(items[0].notes, None);
        assert!(!items[0].is_pinned);
    }

    #[test]
    fn test_schema_migration_renames_legacy_in_vault_column() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("legacy_in_vault_migration.db");
        let key = test_hex_key(1);

        {
            let conn = Connection::open(&db_path).unwrap();
            conn.pragma_update(None, "key", &key).unwrap();
            conn.execute_batch(
                "CREATE TABLE clipboard_history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    kind TEXT NOT NULL DEFAULT 'text',
                    content TEXT NOT NULL,
                    image_data BLOB,
                    width INTEGER,
                    height INTEGER,
                    created_at TEXT NOT NULL,
                    label TEXT,
                    notes TEXT,
                    in_vault INTEGER NOT NULL DEFAULT 0
                );
                CREATE TABLE app_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                INSERT INTO clipboard_history (kind, content, created_at, label, in_vault)
                VALUES ('text', 'saved snippet', '2026-01-01 00:00:00', 'Snippet', 1);",
            )
            .unwrap();
        }

        let db = Database::open(&db_path, &key).unwrap();
        let items = db.get_recent(10, None).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].label.as_deref(), Some("Snippet"));
        assert!(items[0].is_pinned);
    }

    #[test]
    fn test_set_item_annotation_and_search() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("annotation_search.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

        let id = db.insert("plain content").unwrap().unwrap();
        db.set_item_annotation(id, Some("GitHub PAT"), Some("user: dev@company.com"))
            .unwrap();

        let items = db.get_recent(10, Some("github")).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].label.as_deref(), Some("GitHub PAT"));
        assert_eq!(items[0].notes.as_deref(), Some("user: dev@company.com"));

        let notes_match = db.get_recent(10, Some("dev@company")).unwrap();
        assert_eq!(notes_match.len(), 1);
    }

    #[test]
    fn test_secret_search_matches_only_annotations() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("secret_annotation_search.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

        let secret = "super-secret-token-value";
        let id = db.insert_secret(secret).unwrap().unwrap();
        db.set_item_annotation(id, Some("AWS Root"), Some("prod account"))
            .unwrap();

        let by_label = db.get_recent(10, Some("aws")).unwrap();
        assert_eq!(by_label.len(), 1);
        assert_eq!(by_label[0].id, id);

        let by_notes = db.get_recent(10, Some("prod")).unwrap();
        assert_eq!(by_notes.len(), 1);

        let by_content = db.get_recent(10, Some("super-secret-token")).unwrap();
        assert!(
            by_content.is_empty(),
            "secret content must not be searchable"
        );
    }

    #[test]
    fn test_pinned_items_exempt_from_prune_and_clear() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("pinned_prune_clear.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

        db.set_max_db_bytes(12);
        let pinned_id = db.insert("Pinned item").unwrap().unwrap();
        assert!(db.toggle_item_pin(pinned_id).unwrap());

        db.insert("Item 2").unwrap();
        db.insert("Item 3").unwrap();
        db.insert("Item 4").unwrap();

        let items = db.get_recent(10, None).unwrap();
        assert!(items.iter().any(|i| i.id == pinned_id));
        assert!(items.iter().filter(|i| !i.is_pinned).count() <= 2);

        db.clear().unwrap();
        let after_clear = db.get_recent(10, None).unwrap();
        assert_eq!(after_clear.len(), 1);
        assert_eq!(after_clear[0].id, pinned_id);
        assert!(after_clear[0].is_pinned);
    }

    #[test]
    fn test_import_pinned_commands_adds_promotes_and_preserves_annotations() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("import_pinned_commands.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();
        let existing_id = db.insert("cargo test").unwrap().unwrap();
        db.set_item_annotation(existing_id, Some("Run tests"), Some("Before a release"))
            .unwrap();

        let commands = ["cargo test", "cargo build", "cargo test"];
        let summary = db.import_pinned_commands(&commands).unwrap();
        assert_eq!(
            summary,
            PinnedImportSummary {
                added: 1,
                promoted: 1,
                already_pinned: 0,
                duplicate_inputs: 1,
            }
        );

        let items = db.get_recent(10, None).unwrap();
        let imported = items
            .iter()
            .find(|item| item.content == "cargo test")
            .unwrap();
        assert_eq!(imported.id, existing_id);
        assert!(imported.is_pinned);
        assert_eq!(imported.label.as_deref(), Some("Run tests"));
        assert_eq!(imported.notes.as_deref(), Some("Before a release"));
        assert_eq!(
            items
                .iter()
                .filter(|item| item.content == "cargo test")
                .count(),
            1
        );
        assert!(
            items
                .iter()
                .find(|item| item.content == "cargo build")
                .unwrap()
                .is_pinned
        );
    }

    #[test]
    fn test_import_pinned_commands_keeps_existing_pins_and_clear_protection() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("import_pinned_preserve.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();
        let existing_id = db.insert("git status").unwrap().unwrap();
        assert!(db.toggle_item_pin(existing_id).unwrap());

        let summary = db.import_pinned_commands(&["git status"]).unwrap();
        assert_eq!(summary.already_pinned, 1);
        assert_eq!(summary.added, 0);
        assert_eq!(summary.promoted, 0);

        db.clear().unwrap();
        let items = db.get_recent(10, None).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, existing_id);
        assert!(items[0].is_pinned);
    }

    #[test]
    fn test_import_pinned_commands_rolls_back_the_whole_batch_on_failure() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("import_pinned_atomic.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();
        {
            let conn = db.lock_conn();
            conn.execute_batch(
                "CREATE TRIGGER fail_selected_history_import
                 BEFORE INSERT ON clipboard_history
                 WHEN NEW.content = 'reject this command'
                 BEGIN
                     SELECT RAISE(ABORT, 'test import failure');
                 END;",
            )
            .unwrap();
        }

        let result = db.import_pinned_commands(&["keep this command", "reject this command"]);
        assert!(result.is_err());
        assert!(db.get_recent(10, None).unwrap().is_empty());
    }

    #[test]
    fn test_import_pinned_commands_rejects_oversized_batches_and_commands() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("import_pinned_limits.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();
        let too_many = vec!["command"; crate::shell_history::MAX_IMPORT_COMMANDS + 1];
        assert!(matches!(
            db.import_pinned_commands(&too_many),
            Err(PinnedImportError::TooManyCommands)
        ));

        let too_large = "x".repeat(crate::shell_history::MAX_COMMAND_BYTES + 1);
        assert!(matches!(
            db.import_pinned_commands(&[too_large.as_str()]),
            Err(PinnedImportError::CommandTooLarge)
        ));
    }

    #[test]
    fn test_set_item_secret_does_not_mutate_pin_state() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("secret_pin_decoupled.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

        let unpinned_id = db.insert("plain text").unwrap().unwrap();
        db.set_item_secret(unpinned_id, true).unwrap();
        let item = db.get_recent(10, None).unwrap().remove(0);
        assert_eq!(item.kind, ItemKind::Secret);
        assert!(!item.is_pinned, "marking as secret must not auto-pin");

        db.set_item_secret(unpinned_id, false).unwrap();
        let item = db.get_recent(10, None).unwrap().remove(0);
        assert_eq!(item.kind, ItemKind::Text);
        assert!(!item.is_pinned);

        assert!(db.toggle_item_pin(unpinned_id).unwrap());
        db.set_item_secret(unpinned_id, true).unwrap();
        let item = db.get_recent(10, None).unwrap().remove(0);
        assert_eq!(item.kind, ItemKind::Secret);
        assert!(item.is_pinned, "marking as secret must preserve pin state");

        db.set_item_secret(unpinned_id, false).unwrap();
        let item = db.get_recent(10, None).unwrap().remove(0);
        assert_eq!(item.kind, ItemKind::Text);
        assert!(
            item.is_pinned,
            "unmarking as secret must preserve pin state"
        );
    }

    #[test]
    fn test_insert_manual_secret() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("manual_secret.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

        let id = db
            .insert_manual_secret("s3cret", Some("VPN"), Some("user: admin"), true)
            .unwrap();
        let items = db.get_recent(10, None).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, id);
        assert_eq!(items[0].kind, ItemKind::Secret);
        assert_eq!(items[0].label.as_deref(), Some("VPN"));
        assert_eq!(items[0].notes.as_deref(), Some("user: admin"));
        assert!(items[0].is_pinned);
    }

    #[test]
    fn test_recopy_pinned_annotated_text_preserves_metadata() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("recopy_text.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

        let id = db.insert("keep me").unwrap().unwrap();
        db.set_item_annotation(id, Some("Label"), Some("Notes"))
            .unwrap();
        assert!(db.toggle_item_pin(id).unwrap());

        db.insert("other").unwrap();
        let new_id = db.insert("keep me").unwrap().unwrap();
        assert_ne!(id, new_id);

        let items = db.get_recent(10, None).unwrap();
        let item = items.iter().find(|i| i.content == "keep me").unwrap();
        assert_eq!(item.id, new_id);
        assert_eq!(item.label.as_deref(), Some("Label"));
        assert_eq!(item.notes.as_deref(), Some("Notes"));
        assert!(item.is_pinned);
    }

    #[test]
    fn test_recopy_pinned_annotated_secret_preserves_metadata() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("recopy_secret.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

        let id = db.insert_secret("api-key").unwrap().unwrap();
        db.set_item_annotation(id, Some("API"), Some("prod"))
            .unwrap();
        assert!(db.toggle_item_pin(id).unwrap());

        db.insert("noise").unwrap();
        let new_id = db.insert_secret("api-key").unwrap().unwrap();
        assert_ne!(id, new_id);

        let items = db.get_recent(10, None).unwrap();
        let item = items
            .iter()
            .find(|i| i.kind == ItemKind::Secret && i.content == "api-key")
            .unwrap();
        assert_eq!(item.id, new_id);
        assert_eq!(item.label.as_deref(), Some("API"));
        assert_eq!(item.notes.as_deref(), Some("prod"));
        assert!(item.is_pinned);
    }

    #[test]
    fn test_recopy_pinned_annotated_image_preserves_metadata() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("recopy_image.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

        let png = vec![1_u8, 2, 3, 4];
        let id = db.insert_image(2, 2, &png).unwrap().unwrap();
        db.set_item_annotation(id, Some("Shot"), Some("before"))
            .unwrap();
        assert!(db.toggle_item_pin(id).unwrap());

        db.insert("noise").unwrap();
        let new_id = db.insert_image(2, 2, &png).unwrap().unwrap();
        assert_ne!(id, new_id);

        let items = db.get_recent(10, None).unwrap();
        let item = items.iter().find(|i| i.kind == ItemKind::Image).unwrap();
        assert_eq!(item.id, new_id);
        assert_eq!(item.label.as_deref(), Some("Shot"));
        assert_eq!(item.notes.as_deref(), Some("before"));
        assert!(item.is_pinned);
    }

    #[test]
    fn test_insert_manual_secret_merges_older_duplicate_metadata() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("manual_merge.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

        let id = db.insert_secret("dup-secret").unwrap().unwrap();
        db.set_item_annotation(id, Some("Old"), Some("keep"))
            .unwrap();
        assert!(db.toggle_item_pin(id).unwrap());
        db.insert("noise").unwrap();

        let new_id = db
            .insert_manual_secret("dup-secret", Some("New"), None, false)
            .unwrap();
        assert_ne!(id, new_id);

        let items = db.get_recent(10, None).unwrap();
        let item = items
            .iter()
            .find(|i| i.kind == ItemKind::Secret && i.content == "dup-secret")
            .unwrap();
        assert_eq!(item.id, new_id);
        assert_eq!(item.label.as_deref(), Some("New"));
        assert_eq!(item.notes.as_deref(), Some("keep"));
        assert!(item.is_pinned);
    }

    #[test]
    fn test_export_backup_creates_encrypted_restoreable_copy() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("source.db");
        let backup_path = dir.path().join("backup.db");
        let key = test_hex_key(42);
        let db = Database::open(&db_path, &key).unwrap();

        db.insert("hello").unwrap();
        db.insert_secret("top-secret").unwrap();
        db.export_backup(&backup_path, &key).unwrap();

        let backup_db = Database::open(&backup_path, &key).unwrap();
        let items = backup_db.get_recent(10, None).unwrap();
        assert_eq!(items.len(), 2);
        assert!(items.iter().any(|i| i.content == "hello"));
        assert!(items
            .iter()
            .any(|i| i.kind == ItemKind::Secret && i.content == "top-secret"));

        let wrong_key = test_hex_key(43);
        assert!(Database::open(&backup_path, &wrong_key).is_err());
    }

    #[test]
    fn test_validate_backup_file() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("source.db");
        let backup_path = dir.path().join("backup.db");
        let key = test_hex_key(42);
        let db = Database::open(&db_path, &key).unwrap();
        db.insert("hello").unwrap();
        db.export_backup(&backup_path, &key).unwrap();

        Database::validate_backup_file(&backup_path, &key).unwrap();

        let wrong_key = test_hex_key(99);
        assert!(Database::validate_backup_file(&backup_path, &wrong_key).is_err());

        let not_a_db = dir.path().join("notadb.db");
        std::fs::write(&not_a_db, b"not a database").unwrap();
        assert!(Database::validate_backup_file(&not_a_db, &key).is_err());
    }

    #[test]
    fn test_unified_skip_capture_target_text_and_image() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("skip_capture_test.db");
        let db = Database::open(&db_path, &test_hex_key(77)).unwrap();

        // Text skip matches once and does not match image or different text
        db.skip_next_capture(SkipCaptureTarget::Text(zeroize::Zeroizing::new(
            "secret-payload".to_string(),
        )));
        assert!(!db.take_if_skipped(&SkipCaptureCandidate::Text("other")));
        assert!(!db.take_if_skipped(&SkipCaptureCandidate::Image(12345)));
        assert!(db.take_if_skipped(&SkipCaptureCandidate::Text("secret-payload")));
        // Consumed after match
        assert!(!db.take_if_skipped(&SkipCaptureCandidate::Text("secret-payload")));

        // Image skip matches once and overwrites any previous pending text skip
        db.skip_next_capture(SkipCaptureTarget::Text(zeroize::Zeroizing::new(
            "stale".to_string(),
        )));
        db.skip_next_capture(SkipCaptureTarget::Image(987_654_321));
        assert!(!db.take_if_skipped(&SkipCaptureCandidate::Text("stale")));
        assert!(!db.take_if_skipped(&SkipCaptureCandidate::Image(111)));
        assert!(db.take_if_skipped(&SkipCaptureCandidate::Image(987_654_321)));
        assert!(!db.take_if_skipped(&SkipCaptureCandidate::Image(987_654_321)));

        // clear_skip_capture clears any pending target
        db.skip_next_capture(SkipCaptureTarget::Image(42));
        db.clear_skip_capture();
        assert!(!db.take_if_skipped(&SkipCaptureCandidate::Image(42)));
    }

    #[test]
    fn test_insert_files_dedup_backup_and_no_secret_toggle() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("files_test.db");
        let backup_path = dir.path().join("files_backup.db");
        let key = test_hex_key(88);
        let db = Database::open(&db_path, &key).unwrap();

        let urls = vec![
            "file:///Users/alice/report.pdf".to_string(),
            "file:///Users/alice/docs/".to_string(),
            "file:///Users/alice/report.pdf".to_string(),
        ];
        let serialized = crate::files::serialize_file_urls(&urls).unwrap();

        // Invalid payload is rejected
        assert_eq!(db.insert_files("not-json").unwrap(), None);

        // First insert succeeds
        let id1 = db.insert_files(&serialized).unwrap().expect("inserted");
        // Consecutive duplicate is skipped
        assert_eq!(db.insert_files(&serialized).unwrap(), None);

        // Annotate, pin, and verify set_item_secret cannot reclassify Files as Secret
        db.set_item_annotation(id1, Some("Release Bundle"), Some("v1"))
            .unwrap();
        db.toggle_item_pin(id1).unwrap();
        db.set_item_secret(id1, true).unwrap();

        let items = db.get_recent(10, None).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, ItemKind::Files);
        assert!(items[0].is_pinned);
        assert_eq!(items[0].label.as_deref(), Some("Release Bundle"));

        // Intervening text item followed by re-copying the same file list promotes & preserves metadata
        db.insert("ordinary text").unwrap();
        let id2 = db.insert_files(&serialized).unwrap().expect("promoted");
        assert!(id2 > id1);

        // Backup and reopen preserves ItemKind::Files, order, and duplicates
        db.export_backup(&backup_path, &key).unwrap();
        let restored = Database::open(&backup_path, &key).unwrap();
        let restored_items = restored.get_recent(10, None).unwrap();
        assert_eq!(restored_items[0].kind, ItemKind::Files);
        assert!(restored_items[0].is_pinned);
        assert_eq!(restored_items[0].label.as_deref(), Some("Release Bundle"));
        let refs = restored_items[0].file_refs();
        assert_eq!(refs.len(), 3);
        assert_eq!(refs[0].display_name, "report.pdf");
        assert!(!refs[0].is_dir_hint);
        assert_eq!(refs[1].display_name, "docs");
        assert!(refs[1].is_dir_hint);
        assert_eq!(refs[2].url, refs[0].url);
    }

    #[test]
    fn test_files_search_matches_decoded_filenames_and_ignores_hidden_paths() {
        let dir = tempdir().unwrap();
        let db = Database::open(&dir.path().join("files_search.db"), &test_hex_key(89)).unwrap();

        let urls = vec!["file:///Users/alice/Private/My%20Report%20caf%C3%A9.pdf".to_string()];
        let serialized = crate::files::serialize_file_urls(&urls).unwrap();
        let id = db.insert_files(&serialized).unwrap().expect("inserted");
        db.set_item_annotation(id, Some("Q4 Deck"), Some("finance"))
            .unwrap();

        // Decoded spaces and Unicode filenames match
        assert_eq!(db.get_recent(10, Some("My Report")).unwrap().len(), 1);
        assert_eq!(db.get_recent(10, Some("café")).unwrap().len(), 1);
        // Annotations still match
        assert_eq!(db.get_recent(10, Some("Q4 Deck")).unwrap().len(), 1);
        assert_eq!(db.get_recent(10, Some("finance")).unwrap().len(), 1);
        // JSON boilerplate and hidden parent directory names do NOT match
        assert!(db.get_recent(10, Some("files")).unwrap().is_empty());
        assert!(db.get_recent(10, Some("Users")).unwrap().is_empty());
        assert!(db.get_recent(10, Some("alice")).unwrap().is_empty());
        assert!(db.get_recent(10, Some("Private")).unwrap().is_empty());
    }

    #[test]
    fn test_insert_with_excel_persists_and_roundtrips_backup() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("excel_test.db");
        let backup_path = dir.path().join("excel_backup.db");
        let key = test_hex_key(91);
        let db = Database::open(&db_path, &key).unwrap();

        db.insert_with_excel("100\n200\n300", true).unwrap();
        db.insert("plain text").unwrap();

        let items = db.get_recent(10, None).unwrap();
        assert_eq!(items.len(), 2);
        assert!(!items[0].is_excel);
        assert!(items[1].is_excel);

        db.export_backup(&backup_path, &key).unwrap();
        let restored = Database::open(&backup_path, &key).unwrap();
        let restored_items = restored.get_recent(10, None).unwrap();
        assert!(!restored_items[0].is_excel);
        assert!(restored_items[1].is_excel);
    }
}
