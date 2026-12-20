use crate::db::{Database, SkipCaptureCandidate};
use crate::media;
use arboard::Clipboard;
use eframe::egui;
use std::sync::mpsc::{Sender, SyncSender};
use std::thread;
use std::time::Duration;
use zeroize::Zeroizing;

const POLL_INTERVAL: Duration = Duration::from_millis(200);
pub(crate) const MAX_TEXT_LENGTH: usize = 500_000; // Limit to ~500 KB to avoid accidental huge pastes

/// Starts the background thread that monitors the OS clipboard for text and image changes.
///
/// Whenever new text or an image is copied:
/// 1. It checks if the content matches the last seen value.
/// 2. Saves it into the encrypted database.
/// 3. Sends a notification on `notify_tx`.
/// 4. Signals egui (`ctx.request_repaint()`) to update the GUI immediately.
pub(crate) fn start_clipboard_monitor(
    db: Database,
    ctx: egui::Context,
    notify_tx: SyncSender<()>,
) -> (Option<thread::JoinHandle<()>>, Sender<()>) {
    let (shutdown_tx, shutdown_rx) = std::sync::mpsc::channel::<()>();

    let handle = thread::Builder::new()
        .name("clipboard-monitor".to_string())
        .spawn(move || {
            let Some(mut clipboard) = init_clipboard_with_retry(&shutdown_rx) else {
                return;
            };

            let mut state = MonitorState::default();

            println!("👀 Clipboard monitor active (polling every 200ms for text & images)...");

            loop {
                // Wait for POLL_INTERVAL, waking immediately if a shutdown signal arrives
                match shutdown_rx.recv_timeout(POLL_INTERVAL) {
                    Ok(()) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                        println!("👀 Clipboard monitor shutting down...");
                        break;
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                }

                // Yield briefly after our own clipboard writes so OS/RDP clipboard
                // redirectors can read the new payload without lock contention.
                if crate::platform::in_self_clipboard_write_settle_window() {
                    continue;
                }

                // Fast path: when the OS exposes a monotonic clipboard change counter
                // (macOS NSPasteboard.changeCount, Windows GetClipboardSequenceNumber),
                // skip all clipboard reads/allocations/hashing when nothing has changed.
                let change_token = crate::platform::clipboard_change_token();
                if change_token.is_some() && state.change_token == change_token {
                    continue;
                }

                // Skip processing if marked as concealed/transient by password managers
                // (while optionally allowing Remote Desktop clients that attach OS exclusion markers).
                if db.ignore_concealed() {
                    match crate::platform::check_clipboard_concealed(db.allow_rdp_concealed()) {
                        crate::platform::ConcealedCheck::NotConcealed => {}
                        crate::platform::ConcealedCheck::Skip { reason } => {
                            crate::logging::log_message(
                                "INFO",
                                &format!(
                                    "Monitor skipped clipboard seq={change_token:?}: concealed marker active ({reason})"
                                ),
                            );
                            state.latch_token(change_token);
                            continue;
                        }
                        crate::platform::ConcealedCheck::AllowRdp { reason } => {
                            crate::logging::log_message(
                                "INFO",
                                &format!(
                                    "Monitor allowed concealed clipboard seq={change_token:?} from RDP client ({reason})"
                                ),
                            );
                        }
                    }
                }

                match poll_clipboard_files(&db, &notify_tx, &ctx, &mut state) {
                    PollOutcome::Handled => {
                        state.latch_token(change_token);
                        continue;
                    }
                    PollOutcome::Occupied => {
                        state.record_occupied(change_token, "files");
                        continue;
                    }
                    PollOutcome::NotAvailable => {}
                }

                match poll_clipboard_text(&mut clipboard, &db, &notify_tx, &ctx, &mut state) {
                    PollOutcome::Handled => {
                        state.latch_token(change_token);
                        continue;
                    }
                    PollOutcome::Occupied => {
                        state.record_occupied(change_token, "text");
                        continue;
                    }
                    PollOutcome::NotAvailable => {}
                }

                match poll_clipboard_image(&mut clipboard, &db, &notify_tx, &ctx, &mut state) {
                    PollOutcome::Handled => {
                        state.latch_token(change_token);
                    }
                    PollOutcome::NotAvailable => {
                        crate::platform::log_clipboard_unhandled_diagnostics(change_token);
                        state.latch_token(change_token);
                    }
                    PollOutcome::Occupied => {
                        state.record_occupied(change_token, "image");
                    }
                }
            }
        })
        .ok();

    (handle, shutdown_tx)
}

/// Maximum consecutive `Occupied` / delayed-render retry ticks for the same OS clipboard
/// change token (~1.6s at 200ms poll interval) before giving up on that token.
const MAX_OCCUPIED_RETRIES: u8 = 8;

#[derive(Default)]
struct MonitorState {
    /// Zeroized on replacement/drop so captured plaintext does not linger in memory.
    last_copied_text: Option<Zeroizing<String>>,
    last_copied_image_hash: Option<u64>,
    last_copied_files: Option<String>,
    last_captured_id: Option<i64>,
    change_token: Option<u64>,
    occupied_token: Option<u64>,
    occupied_retries: u8,
}

impl MonitorState {
    const fn latch_token(&mut self, token: Option<u64>) {
        self.change_token = token;
        self.occupied_token = None;
        self.occupied_retries = 0;
    }

    fn record_occupied(&mut self, token: Option<u64>, kind: &str) {
        let Some(tok) = token else {
            return;
        };
        if self.occupied_token == Some(tok) {
            self.occupied_retries = self.occupied_retries.saturating_add(1);
        } else {
            self.occupied_token = Some(tok);
            self.occupied_retries = 1;
        }
        if self.occupied_retries == 1 {
            crate::logging::log_message(
                "INFO",
                &format!(
                    "Monitor deferring clipboard seq={tok} ({kind} occupied/delayed); will retry"
                ),
            );
        }
        if self.occupied_retries >= MAX_OCCUPIED_RETRIES {
            crate::logging::log_message(
                "WARN",
                &format!(
                    "Clipboard seq={tok} ({kind}) remained busy/unreadable after {MAX_OCCUPIED_RETRIES} retries; skipping"
                ),
            );
            crate::platform::log_clipboard_unhandled_diagnostics(Some(tok));
            self.latch_token(Some(tok));
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PollOutcome {
    Handled,
    NotAvailable,
    Occupied,
}

/// Detects the source application for a new capture, honoring the record toggle.
///
/// Best-effort: returns `None` when the toggle is off or the OS cannot tell, and never
/// fails the capture. The value is persisted (encrypted) but never logged.
fn capture_source_app(db: &Database) -> Option<crate::platform::SourceApp> {
    if db.record_source_app() {
        crate::platform::clipboard_source_app()
    } else {
        None
    }
}

/// On Windows the clipboard can be briefly unavailable (e.g. at session logon
/// with auto-start, while disconnected from an RDP session, or during session
/// switches). Retry instead of silently disabling clipboard capture.
fn init_clipboard_with_retry(shutdown_rx: &std::sync::mpsc::Receiver<()>) -> Option<Clipboard> {
    loop {
        match Clipboard::new() {
            Ok(cb) => return Some(cb),
            Err(e) => {
                eprintln!(
                    "⚠️ Failed to initialize clipboard monitor: {}",
                    crate::logging::sanitized_error(&e)
                );
                match shutdown_rx.recv_timeout(Duration::from_secs(2)) {
                    Ok(()) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                        println!("👀 Clipboard monitor shutting down...");
                        return None;
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                }
            }
        }
    }
}

/// Records a consecutive byte-for-byte duplicate when the OS clipboard change counter
/// confirmed a fresh copy event (macOS `changeCount` / Windows `GetClipboardSequenceNumber`).
/// Platforms without a change counter (`state.change_token.is_none()`) skip this so idle
/// polls do not falsely flag unchanged clipboard contents.
fn record_consecutive_duplicate(
    db: &Database,
    state: &MonitorState,
    notify_tx: &SyncSender<()>,
    ctx: &egui::Context,
) {
    if state.change_token.is_none() {
        return;
    }
    let target_id = state
        .last_captured_id
        .or_else(|| db.latest_item_id().ok().flatten());
    if let Some(id) = target_id {
        db.record_duplicate_copy(id);
        let _ = notify_tx.try_send(());
        ctx.request_repaint();
    }
}

fn poll_clipboard_files(
    db: &Database,
    notify_tx: &SyncSender<()>,
    ctx: &egui::Context,
    state: &mut MonitorState,
) -> PollOutcome {
    let read = crate::platform::read_clipboard_files();
    handle_clipboard_files_read(read, db, notify_tx, ctx, state)
}

fn handle_clipboard_files_read(
    read: crate::platform::ClipboardFilesRead,
    db: &Database,
    notify_tx: &SyncSender<()>,
    ctx: &egui::Context,
    state: &mut MonitorState,
) -> PollOutcome {
    let urls = match read {
        crate::platform::ClipboardFilesRead::NotAvailable => return PollOutcome::NotAvailable,
        crate::platform::ClipboardFilesRead::Occupied => return PollOutcome::Occupied,
        crate::platform::ClipboardFilesRead::Rejected => {
            // Do not fall through and capture rejected/oversized file-list payloads as text.
            return PollOutcome::Handled;
        }
        crate::platform::ClipboardFilesRead::Files(urls) => urls,
    };

    let Ok(serialized) = crate::files::serialize_file_urls(&urls) else {
        return PollOutcome::Handled;
    };

    if state.last_copied_files.as_deref() == Some(serialized.as_str()) {
        if !db.take_if_skipped(&SkipCaptureCandidate::Files(&serialized)) {
            record_consecutive_duplicate(db, state, notify_tx, ctx);
        }
        return PollOutcome::Handled;
    }

    state.last_copied_files = Some(serialized.clone());
    state.last_copied_text = None;
    state.last_copied_image_hash = None;

    if db.take_if_skipped(&SkipCaptureCandidate::Files(&serialized)) {
        return PollOutcome::Handled;
    }

    match db.insert_files_source(&serialized, capture_source_app(db).as_ref()) {
        Ok(Some(id)) => {
            state.last_captured_id = Some(id);
            log_captured_files(id, urls.len());
            // Coalesced wakeup: Full/Disconnected means a refresh or shutdown is already pending.
            let _ = notify_tx.try_send(());
            ctx.request_repaint();
        }
        Ok(None) => {
            state.last_captured_id = db.latest_item_id().ok().flatten();
        }
        Err(e) => {
            eprintln!(
                "⚠️ Failed to save file references to database: {}",
                crate::logging::sanitized_error(&e)
            );
        }
    }
    PollOutcome::Handled
}

fn poll_clipboard_text(
    clipboard: &mut Clipboard,
    db: &Database,
    notify_tx: &SyncSender<()>,
    ctx: &egui::Context,
    state: &mut MonitorState,
) -> PollOutcome {
    let (text, formats) = match crate::platform::read_clipboard_text(clipboard) {
        crate::platform::ClipboardTextRead::Text { text, formats } => (text, formats),
        crate::platform::ClipboardTextRead::Occupied => return PollOutcome::Occupied,
        crate::platform::ClipboardTextRead::NotAvailable => return PollOutcome::NotAvailable,
    };
    if text.trim().is_empty() {
        crate::logging::log_message(
            "INFO",
            &format!(
                "Monitor ignored whitespace-only clipboard text (bytes={})",
                text.len()
            ),
        );
        return PollOutcome::NotAvailable;
    }
    if text.len() > MAX_TEXT_LENGTH {
        crate::logging::log_message(
            "INFO",
            &format!(
                "Monitor skipped oversized clipboard text (bytes={}, max={MAX_TEXT_LENGTH})",
                text.len()
            ),
        );
        return PollOutcome::Handled;
    }
    if state
        .last_copied_text
        .as_ref()
        .is_some_and(|last| last.as_str() == text)
    {
        if !db.take_if_skipped(&SkipCaptureCandidate::Text(&text)) {
            record_consecutive_duplicate(db, state, notify_tx, ctx);
        }
        return PollOutcome::Handled;
    }

    if db.take_if_skipped(&SkipCaptureCandidate::Text(&text)) {
        return PollOutcome::Handled;
    }

    let is_excel = crate::platform::is_clipboard_excel();
    let source = capture_source_app(db);
    let formats = crate::platform::sanitize_formats(formats);
    match db.insert_with_excel_source(&text, is_excel, source.as_ref(), Some(&formats)) {
        Ok(Some(id)) => {
            state.last_captured_id = Some(id);
            log_captured_text(id, &text);
            // Best-effort coalesced wakeup; a full or closed channel needs no action.
            let _ = notify_tx.try_send(());
            ctx.request_repaint();
        }
        Ok(None) => {
            state.last_captured_id = db.latest_item_id().ok().flatten();
        }
        Err(e) => {
            crate::logging::log_message(
                "WARN",
                &format!("Failed to save clipboard text to database: {e}"),
            );
        }
    }

    // Move text into state instead of cloning - text is no longer borrowed after DB insert
    state.last_copied_text = Some(Zeroizing::new(text));
    state.last_copied_image_hash = None;
    state.last_copied_files = None;
    PollOutcome::Handled
}

fn poll_clipboard_image(
    clipboard: &mut Clipboard,
    db: &Database,
    notify_tx: &SyncSender<()>,
    ctx: &egui::Context,
    state: &mut MonitorState,
) -> PollOutcome {
    let img = match clipboard.get_image() {
        Ok(img) => img,
        Err(arboard::Error::ClipboardOccupied) => return PollOutcome::Occupied,
        Err(_) => return PollOutcome::NotAvailable,
    };
    let width = img.width;
    let height = img.height;
    let expected_len = width.saturating_mul(height).saturating_mul(4);
    if width == 0
        || height == 0
        || width.saturating_mul(height) > media::MAX_IMAGE_PIXELS
        || img.bytes.len() != expected_len
    {
        return PollOutcome::NotAvailable;
    }

    let fingerprint = media::image_fingerprint(width, height, &img.bytes);
    if state.last_copied_image_hash == Some(fingerprint) {
        if !db.take_if_skipped(&SkipCaptureCandidate::Image(fingerprint)) {
            record_consecutive_duplicate(db, state, notify_tx, ctx);
        }
        return PollOutcome::Handled;
    }
    state.last_copied_image_hash = Some(fingerprint);
    state.last_copied_text = None;
    state.last_copied_files = None;

    if db.take_if_skipped(&SkipCaptureCandidate::Image(fingerprint)) {
        return PollOutcome::Handled;
    }

    let png_bytes = match media::rgba_to_png(width, height, &img.bytes) {
        Ok(bytes) => bytes,
        Err(e) => {
            eprintln!(
                "⚠️ Failed to encode clipboard image to PNG: {}",
                crate::logging::sanitized_error(&e)
            );
            return PollOutcome::Handled;
        }
    };

    let width_u32 = u32::try_from(width).unwrap_or(0);
    let height_u32 = u32::try_from(height).unwrap_or(0);
    let source = capture_source_app(db);
    match db.insert_image_source(width_u32, height_u32, &png_bytes, source.as_ref()) {
        Ok(Some(id)) => {
            state.last_captured_id = Some(id);
            #[cfg(debug_assertions)]
            println!("🖼️ Captured new image clipboard entry [id: {id}] ({width}x{height})");
            // Best-effort coalesced wakeup; a full or closed channel needs no action.
            let _ = notify_tx.try_send(());
            ctx.request_repaint();
        }
        Ok(None) => {
            state.last_captured_id = db.latest_item_id().ok().flatten();
        }
        Err(e) => {
            eprintln!(
                "⚠️ Failed to save image to database: {}",
                crate::logging::sanitized_error(&e)
            );
        }
    }
    PollOutcome::Handled
}

#[cfg(debug_assertions)]
fn log_captured_files(id: i64, count: usize) {
    println!("📁 Captured new file-list clipboard entry [id: {id}] ({count} refs; paths withheld)");
}

#[cfg(not(debug_assertions))]
const fn log_captured_files(_id: i64, _count: usize) {}

#[cfg(debug_assertions)]
fn log_captured_text(id: i64, text: &str) {
    let classification = if crate::secret::is_likely_secret(text) {
        "secret-like"
    } else {
        "text"
    };
    println!(
        "📋 Captured new {classification} clipboard entry [id: {id}] ({} chars, {} bytes; preview withheld)",
        text.chars().count(),
        text.len()
    );
}

#[cfg(not(debug_assertions))]
const fn log_captured_text(_id: i64, _text: &str) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{ItemKind, SkipCaptureTarget};
    use crate::platform::ClipboardFilesRead;

    #[test]
    fn files_read_captures_deduplicates_skips_and_blocks_rejected_fallthrough() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = Database::open(&dir.path().join("test.db"), "test-key").expect("open db");
        let ctx = egui::Context::default();
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        let mut state = MonitorState::default();

        // Rejected file lists must return Handled so the monitor does not fall through to text.
        assert_eq!(
            handle_clipboard_files_read(ClipboardFilesRead::Rejected, &db, &tx, &ctx, &mut state),
            PollOutcome::Handled
        );
        assert!(db.get_recent(10, None).unwrap().is_empty());

        // Valid file list is captured once and notifies UI.
        let urls = vec![
            "file:///Users/alice/report.pdf".to_string(),
            "file:///Users/alice/notes/".to_string(),
        ];
        assert_eq!(
            handle_clipboard_files_read(
                ClipboardFilesRead::Files(urls.clone()),
                &db,
                &tx,
                &ctx,
                &mut state,
            ),
            PollOutcome::Handled
        );
        assert!(rx.try_recv().is_ok());

        let items = db.get_recent(10, None).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, ItemKind::Files);

        // Identical consecutive read is deduplicated without another UI wakeup.
        assert_eq!(
            handle_clipboard_files_read(
                ClipboardFilesRead::Files(urls),
                &db,
                &tx,
                &ctx,
                &mut state,
            ),
            PollOutcome::Handled
        );
        assert!(rx.try_recv().is_err());

        // Skip-capture target suppresses re-capturing a replayed file list.
        let replay_urls = vec!["file:///Users/alice/replayed.txt".to_string()];
        let serialized = crate::files::serialize_file_urls(&replay_urls).unwrap();
        db.skip_next_capture(SkipCaptureTarget::Files(serialized));
        assert_eq!(
            handle_clipboard_files_read(
                ClipboardFilesRead::Files(replay_urls),
                &db,
                &tx,
                &ctx,
                &mut state,
            ),
            PollOutcome::Handled
        );
        assert_eq!(db.get_recent(10, None).unwrap().len(), 1);
    }

    #[test]
    fn duplicate_copy_notice_tracks_os_recopies_promotions_and_skips_self_copies() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("dup.db"), "test_key_dup").unwrap();
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let ctx = egui::Context::default();
        let mut state = MonitorState::default();

        // Capture initial file list and latch an OS change token (macOS/Windows path).
        let urls = vec!["file:///Users/alice/spec.md".to_string()];
        assert_eq!(
            handle_clipboard_files_read(
                ClipboardFilesRead::Files(urls.clone()),
                &db,
                &tx,
                &ctx,
                &mut state,
            ),
            PollOutcome::Handled
        );
        assert!(rx.try_recv().is_ok());
        assert_eq!(db.last_duplicate_copy(), None);
        let first_id = db.latest_item_id().unwrap().unwrap();
        state.latch_token(Some(10));

        // Self-copy (armed via skip_next_capture) must NOT trigger an Identical badge.
        let serialized = crate::files::serialize_file_urls(&urls).unwrap();
        db.skip_next_capture(SkipCaptureTarget::Files(serialized));
        assert_eq!(
            handle_clipboard_files_read(
                ClipboardFilesRead::Files(urls.clone()),
                &db,
                &tx,
                &ctx,
                &mut state,
            ),
            PollOutcome::Handled
        );
        assert_eq!(db.last_duplicate_copy(), None);
        assert!(rx.try_recv().is_err());

        // Real external re-copy with identical content sets repeat_count = 1, then 2.
        assert_eq!(
            handle_clipboard_files_read(
                ClipboardFilesRead::Files(urls.clone()),
                &db,
                &tx,
                &ctx,
                &mut state,
            ),
            PollOutcome::Handled
        );
        assert!(rx.try_recv().is_ok());
        let notice = db.last_duplicate_copy().unwrap();
        assert_eq!(notice.item_id, first_id);
        assert_eq!(notice.repeat_count, 1);

        assert_eq!(
            handle_clipboard_files_read(
                ClipboardFilesRead::Files(urls),
                &db,
                &tx,
                &ctx,
                &mut state,
            ),
            PollOutcome::Handled
        );
        assert!(rx.try_recv().is_ok());
        let notice2 = db.last_duplicate_copy().unwrap();
        assert_eq!(notice2.item_id, first_id);
        assert_eq!(notice2.repeat_count, 2);

        // Capturing a brand-new distinct text clears the Identical badge.
        let alpha_id = db.insert("alpha").unwrap().unwrap();
        assert_eq!(db.last_duplicate_copy(), None);
        let _beta_id = db.insert("beta").unwrap().unwrap();
        assert_eq!(db.last_duplicate_copy(), None);

        // Promoting an older text ("alpha") sets the Identical badge on the promoted row.
        let promoted_id = db.insert("alpha").unwrap().unwrap();
        assert_ne!(promoted_id, alpha_id);
        let promoted_notice = db.last_duplicate_copy().unwrap();
        assert_eq!(promoted_notice.item_id, promoted_id);
        assert_eq!(promoted_notice.repeat_count, 1);
    }
}
