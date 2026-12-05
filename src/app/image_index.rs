//! Silent, low-priority background indexer for derived image text (QR payloads and OCR).
//!
//! The worker owns a [`Database`] clone so it can select candidates, load PNG bytes, and
//! persist results without touching the UI thread or the clipboard monitor. It is driven by
//! a coalesced wake channel (bounded to one pending wake) and writes only to `kind = 'image'`
//! rows.

use crate::db::{
    Database, ImageIndexRow, IMAGE_INDEX_VERSION, INDEX_STATE_OCR_SETTLED, INDEX_STATE_QR_SETTLED,
};
use crate::media;
use eframe::egui;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// Default backfill window: only the newest N images are indexed automatically.
pub(super) const DEFAULT_BACKFILL_LIMIT: u32 = 2_000;

/// Combined per-row budget for derived text (`ocr_text` + serialized QR JSON).
const MAX_DERIVED_BYTES_PER_ROW: usize = 4 * 1024;

/// Global cap on derived text stored in the vault. The indexer stops claiming new images
/// once this is reached; it never prunes to make room.
const MAX_DERIVED_VAULT_BYTES: u64 = 32 * 1024 * 1024;

/// Number of images processed per wake before the worker yields.
const BATCH_BUDGET: usize = 8;
/// Low-priority throttle between images.
const INTER_ITEM_DELAY: Duration = Duration::from_millis(400);
/// Backoff after an analysis/DB failure, before retrying.
const FAILURE_BACKOFF: Duration = Duration::from_secs(2);

/// Immutable snapshot of the indexing configuration for one batch.
#[derive(Debug, Clone, Copy)]
pub(super) struct IndexConfig {
    pub(super) version: i64,
    pub(super) qr_enabled: bool,
    pub(super) ocr_enabled: bool,
    /// `0` means “index all images”; a positive value limits the backfill window.
    pub(super) backfill_limit: u32,
}

impl IndexConfig {
    const fn any_enabled(self) -> bool {
        self.qr_enabled || self.ocr_enabled
    }
}

/// Result of analyzing one image, carrying the merged values so the UI does not need a
/// second DB read to update the loaded item.
#[derive(Debug, Default)]
struct ImageAnalysis {
    ocr_text: Option<String>,
    qr_payloads: Vec<String>,
    settled_bits: i64,
    had_failure: bool,
}

/// Message sent from the worker back to the UI thread.
pub(super) enum IndexResultMsg {
    Updated {
        id: i64,
        ocr_text: Option<String>,
        qr_payloads: Vec<String>,
        settled_bits: i64,
    },
    Failed {
        #[allow(dead_code, reason = "diagnostic id only; failures stay silent in v1")]
        id: i64,
    },
}

/// Bounded, coalesced-wake background worker for image indexing.
pub(super) struct ImageIndexWorker {
    wake_tx: Option<crossbeam_channel::Sender<()>>,
    stop_tx: Option<crossbeam_channel::Sender<()>>,
    result_rx: Receiver<IndexResultMsg>,
    config: Arc<Mutex<IndexConfig>>,
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl ImageIndexWorker {
    pub(super) fn spawn(db: Database, ctx: egui::Context) -> std::io::Result<Self> {
        let (result_tx, result_rx) = std::sync::mpsc::channel();
        let (wake_tx, wake_rx) = crossbeam_channel::bounded(1);
        let (stop_tx, stop_rx) = crossbeam_channel::bounded(1);
        let config = Arc::new(Mutex::new(IndexConfig {
            version: IMAGE_INDEX_VERSION,
            qr_enabled: true,
            ocr_enabled: false,
            backfill_limit: DEFAULT_BACKFILL_LIMIT,
        }));
        let worker_config = Arc::clone(&config);
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let self_wake_tx = wake_tx.clone();
        let handle = std::thread::Builder::new()
            .name("clipboard-image-indexer".to_string())
            .spawn(move || {
                while !worker_stop.load(Ordering::Acquire) && wake_rx.recv().is_ok() {
                    if worker_stop.load(Ordering::Acquire) {
                        break;
                    }
                    let batch_config =
                        *worker_config.lock().unwrap_or_else(PoisonError::into_inner);
                    if let Some(delay) = run_batch(
                        &db,
                        &result_tx,
                        &ctx,
                        &batch_config,
                        &worker_stop,
                        &stop_rx,
                        MAX_DERIVED_VAULT_BYTES,
                    ) {
                        if !delay.is_zero() {
                            // Interruptible wait: wakes immediately when `shutdown()` drops `stop_tx`.
                            let _ = stop_rx.recv_timeout(delay);
                        }
                        // Continue draining the backfill without waiting for another
                        // external trigger, unless shutdown was requested.
                        if !worker_stop.load(Ordering::Acquire) {
                            let _ = self_wake_tx.try_send(());
                        }
                    }
                }
            })?;
        Ok(Self {
            wake_tx: Some(wake_tx),
            stop_tx: Some(stop_tx),
            result_rx,
            config,
            stop,
            handle: Some(handle),
        })
    }

    /// Updates the configuration applied to the next batch without restarting the thread.
    pub(super) fn update_config(&self, config: IndexConfig) {
        *self.config.lock().unwrap_or_else(PoisonError::into_inner) = config;
    }

    /// Requests one coalesced processing wake-up.
    pub(super) fn wake(&self) {
        if let Some(tx) = &self.wake_tx {
            let _ = tx.try_send(());
        }
    }

    /// Drains one pending result without blocking.
    pub(super) fn try_recv(&self) -> Option<IndexResultMsg> {
        self.result_rx.try_recv().ok()
    }

    pub(super) fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Release);
        // Drop `stop_tx` first so any in-progress backoff/throttle wait wakes immediately.
        drop(self.stop_tx.take());
        if let Some(tx) = self.wake_tx.take() {
            // Unblock a worker waiting on `recv()`; a pending wake also works.
            let _ = tx.try_send(());
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }

    #[cfg(test)]
    pub(super) fn from_result_rx_for_test(result_rx: Receiver<IndexResultMsg>) -> Self {
        Self {
            wake_tx: None,
            stop_tx: None,
            result_rx,
            config: Arc::new(Mutex::new(IndexConfig {
                version: IMAGE_INDEX_VERSION,
                qr_enabled: true,
                ocr_enabled: false,
                backfill_limit: DEFAULT_BACKFILL_LIMIT,
            })),
            stop: Arc::new(AtomicBool::new(false)),
            handle: None,
        }
    }
}

/// Drains candidates until the batch budget, the derived-byte budget, or a failure.
///
/// Returns `Some(delay)` when the worker should wake itself again after `delay`
/// (`Duration::ZERO` means there is more queued work). Returns `None` when idle.
fn run_batch(
    db: &Database,
    result_tx: &Sender<IndexResultMsg>,
    ctx: &egui::Context,
    config: &IndexConfig,
    stop: &AtomicBool,
    stop_rx: &crossbeam_channel::Receiver<()>,
    max_derived_bytes: u64,
) -> Option<Duration> {
    if !config.any_enabled() {
        return None;
    }
    if db
        .derived_bytes_total()
        .is_ok_and(|total| total >= max_derived_bytes)
    {
        return None;
    }

    let mut attempted = HashSet::new();
    let mut processed = 0usize;
    let mut hit_failure = false;

    while processed < BATCH_BUDGET && !stop.load(Ordering::Acquire) {
        let id = match db.next_image_to_index(
            config.version,
            config.qr_enabled,
            config.ocr_enabled,
            config.backfill_limit,
        ) {
            Ok(Some(id)) => id,
            Ok(None) => break,
            Err(_) => return Some(FAILURE_BACKOFF),
        };
        if !attempted.insert(id) {
            // The failed engine is still pending; retry only on the next wake.
            break;
        }
        processed += 1;

        let Ok(row) = db.get_image_index_row(id) else {
            return Some(FAILURE_BACKOFF);
        };
        let Some(row) = row else {
            continue;
        };

        let Ok(Some(png_bytes)) = db.get_image_data(id) else {
            let _ = db.record_index_failure(id, config.version);
            let _ = result_tx.send(IndexResultMsg::Failed { id });
            hit_failure = true;
            break;
        };

        let Ok(analysis) = analyze_image(&png_bytes, config, &row) else {
            let _ = db.record_index_failure(id, config.version);
            let _ = result_tx.send(IndexResultMsg::Failed { id });
            hit_failure = true;
            break;
        };

        let write = if analysis.had_failure {
            db.set_image_index_after_failure(
                id,
                analysis.ocr_text.as_deref(),
                &analysis.qr_payloads,
                analysis.settled_bits,
                config.version,
            )
        } else {
            db.set_image_index(
                id,
                analysis.ocr_text.as_deref(),
                &analysis.qr_payloads,
                analysis.settled_bits,
                config.version,
            )
        };
        if write.is_err() {
            // Transient DB failure: leave the row pending and back off.
            return Some(FAILURE_BACKOFF);
        }
        let _ = result_tx.send(IndexResultMsg::Updated {
            id,
            ocr_text: analysis.ocr_text,
            qr_payloads: analysis.qr_payloads,
            settled_bits: analysis.settled_bits,
        });
        ctx.request_repaint();
        if analysis.had_failure {
            hit_failure = true;
            break;
        }

        let _ = stop_rx.recv_timeout(INTER_ITEM_DELAY);
    }

    if stop.load(Ordering::Acquire) {
        None
    } else if hit_failure {
        Some(FAILURE_BACKOFF)
    } else if processed >= BATCH_BUDGET {
        Some(Duration::ZERO)
    } else {
        None
    }
}

/// Runs only the engines that are enabled and not yet settled for `config.version`, merging
/// carried values for engines that are skipped. Returns `Err(())` when every attempted engine
/// failed, so the caller records one failure without persisting empty results.
fn analyze_image(
    png_bytes: &[u8],
    config: &IndexConfig,
    row: &ImageIndexRow,
) -> Result<ImageAnalysis, ()> {
    let same_version = row.index_version == config.version;
    let mut state = if same_version { row.index_state } else { 0 };
    let mut ocr_text = row.ocr_text.clone();
    let mut qr_payloads = row.qr_payloads.clone();
    let mut attempted = 0u8;
    let mut failed = 0u8;

    if config.qr_enabled && (state & INDEX_STATE_QR_SETTLED) == 0 {
        attempted += 1;
        match media::decode_qr_codes_from_png(png_bytes) {
            Ok(payloads) => {
                qr_payloads = normalize_qr_payloads(payloads);
                state |= INDEX_STATE_QR_SETTLED;
            }
            Err(_) => failed += 1,
        }
    }

    if config.ocr_enabled
        && crate::platform::supports_image_ocr()
        && (state & INDEX_STATE_OCR_SETTLED) == 0
    {
        attempted += 1;
        match crate::platform::extract_text_from_png(png_bytes) {
            Ok(text) => {
                ocr_text = normalize_ocr_text(&text);
                state |= INDEX_STATE_OCR_SETTLED;
            }
            Err(_) => failed += 1,
        }
    }

    if attempted > 0 && failed == attempted {
        return Err(());
    }

    apply_derived_cap(&mut ocr_text, &mut qr_payloads);
    Ok(ImageAnalysis {
        ocr_text,
        qr_payloads,
        settled_bits: state,
        had_failure: failed > 0,
    })
}

fn normalize_ocr_text(text: &str) -> Option<String> {
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// Normalizes and caps foreground QR payloads with the same per-row budget used by
/// background indexing.
pub(super) fn prepare_qr_payloads(payloads: Vec<String>) -> Vec<String> {
    let mut normalized = normalize_qr_payloads(payloads);
    let mut no_ocr = None;
    apply_derived_cap(&mut no_ocr, &mut normalized);
    normalized
}

fn normalize_qr_payloads(payloads: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    payloads
        .into_iter()
        .map(|payload| payload.trim().to_string())
        .filter(|payload| !payload.is_empty())
        .filter(|payload| seen.insert(payload.clone()))
        .collect()
}

/// Enforces the combined per-row byte budget. QR payloads are preserved first (links and
/// tickets), then OCR text is truncated on a UTF-8 boundary to fill the remaining budget.
fn apply_derived_cap(ocr_text: &mut Option<String>, qr_payloads: &mut Vec<String>) {
    while serialized_qr_len(qr_payloads) > MAX_DERIVED_BYTES_PER_ROW {
        if qr_payloads.len() > 1 {
            qr_payloads.pop();
        } else if let Some(payload) = qr_payloads.first_mut() {
            let mut chars = payload.chars();
            chars.next_back();
            *payload = chars.as_str().to_string();
            if payload.is_empty() {
                qr_payloads.clear();
            }
        } else {
            break;
        }
    }

    let remaining = MAX_DERIVED_BYTES_PER_ROW.saturating_sub(serialized_qr_len(qr_payloads));
    if let Some(text) = ocr_text.take() {
        *ocr_text = truncate_to_bytes(&text, remaining);
    }
}

fn serialized_qr_len(payloads: &[String]) -> usize {
    serde_json::to_string(payloads).map_or(usize::MAX, |json| json.len())
}

fn truncate_to_bytes(text: &str, max_bytes: usize) -> Option<String> {
    if text.is_empty() || max_bytes == 0 {
        return None;
    }
    if text.len() <= max_bytes {
        return Some(text.to_string());
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    let trimmed = text[..end].trim_end();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(state: i64, version: i64, ocr: Option<&str>, qr: &[&str]) -> ImageIndexRow {
        ImageIndexRow {
            ocr_text: ocr.map(str::to_string),
            qr_payloads: qr.iter().map(|s| (*s).to_string()).collect(),
            index_state: state,
            index_version: version,
        }
    }

    fn config(qr_enabled: bool, ocr_enabled: bool) -> IndexConfig {
        IndexConfig {
            version: IMAGE_INDEX_VERSION,
            qr_enabled,
            ocr_enabled,
            backfill_limit: DEFAULT_BACKFILL_LIMIT,
        }
    }

    #[test]
    fn test_apply_derived_cap_preserves_qr_and_truncates_ocr() {
        let mut qr = vec!["https://example.com/ticket".to_string()];
        let mut ocr = Some("x".repeat(MAX_DERIVED_BYTES_PER_ROW));
        apply_derived_cap(&mut ocr, &mut qr);

        assert_eq!(qr, vec!["https://example.com/ticket".to_string()]);
        let total = serialized_qr_len(&qr) + ocr.as_ref().map_or(0, String::len);
        assert!(total <= MAX_DERIVED_BYTES_PER_ROW);
        assert!(ocr.is_some());
    }

    #[test]
    fn test_apply_derived_cap_keeps_valid_utf8() {
        let mut qr = Vec::new();
        // Multi-byte characters: truncation must not split a code point.
        let mut ocr = Some("é".repeat(MAX_DERIVED_BYTES_PER_ROW));
        apply_derived_cap(&mut ocr, &mut qr);
        let text = ocr.expect("text should survive");
        assert!(text.len() <= MAX_DERIVED_BYTES_PER_ROW);
        assert!(text.chars().all(|c| c == 'é'));
    }

    #[test]
    fn test_apply_derived_cap_drops_oversized_qr_payloads() {
        let mut qr = vec!["first".to_string(), "y".repeat(MAX_DERIVED_BYTES_PER_ROW)];
        let mut ocr = Some("ocr".to_string());
        apply_derived_cap(&mut ocr, &mut qr);
        assert_eq!(qr, vec!["first".to_string()]);
        assert!(serialized_qr_len(&qr) <= MAX_DERIVED_BYTES_PER_ROW);
    }

    #[test]
    fn test_analyze_image_settles_qr_even_when_nothing_found() {
        // 1x1 transparent PNG.
        let png = crate::media::rgba_to_png(1, 1, &[0, 0, 0, 0]).unwrap();
        let analysis = analyze_image(&png, &config(true, false), &row(0, 0, None, &[]))
            .expect("QR analysis should succeed");
        assert_eq!(analysis.qr_payloads, Vec::<String>::new());
        assert_eq!(
            analysis.settled_bits & INDEX_STATE_QR_SETTLED,
            INDEX_STATE_QR_SETTLED
        );
        assert!(!analysis.had_failure);
    }

    #[test]
    fn test_analyze_image_skips_settled_engines_and_carries_values() {
        let png = crate::media::rgba_to_png(1, 1, &[0, 0, 0, 0]).unwrap();
        let existing = row(
            INDEX_STATE_QR_SETTLED,
            IMAGE_INDEX_VERSION,
            None,
            &["carried"],
        );
        let analysis =
            analyze_image(&png, &config(true, false), &existing).expect("nothing left to run");
        assert_eq!(analysis.qr_payloads, vec!["carried".to_string()]);
        assert_eq!(analysis.settled_bits, INDEX_STATE_QR_SETTLED);
        assert!(!analysis.had_failure);
    }

    #[test]
    fn test_worker_shutdown_joins_when_idle() {
        let dir = tempfile::tempdir().unwrap();
        let key = "0123456789abcdef".repeat(4);
        let db = Database::open(&dir.path().join("worker_shutdown.db"), &key).unwrap();
        let mut worker = ImageIndexWorker::spawn(db, egui::Context::default()).unwrap();
        worker.shutdown();
    }

    #[test]
    fn test_run_batch_stops_when_derived_bytes_budget_reached() {
        let dir = tempfile::tempdir().unwrap();
        let key = "0123456789abcdef".repeat(4);
        let db = Database::open(&dir.path().join("worker_budget.db"), &key).unwrap();

        let png_a = crate::media::rgba_to_png(1, 1, &[0, 0, 0, 255]).unwrap();
        let png_b = crate::media::rgba_to_png(1, 1, &[255, 255, 255, 255]).unwrap();
        let seeded = db.insert_image(1, 1, &png_a).unwrap().unwrap();
        let pending = db.insert_image(1, 1, &png_b).unwrap().unwrap();
        let large_ocr = "x".repeat(64);
        db.set_image_index(
            seeded,
            Some(&large_ocr),
            &[],
            INDEX_STATE_OCR_SETTLED | INDEX_STATE_QR_SETTLED,
            IMAGE_INDEX_VERSION,
        )
        .unwrap();
        assert!(db.derived_bytes_total().unwrap() >= 64);

        let (result_tx, result_rx) = std::sync::mpsc::channel();
        let (_stop_tx, stop_rx) = crossbeam_channel::bounded(1);
        let stop = AtomicBool::new(false);
        let cfg = config(true, false);

        // At or over the budget: run_batch returns idle and leaves `pending` untouched.
        let delay = run_batch(
            &db,
            &result_tx,
            &egui::Context::default(),
            &cfg,
            &stop,
            &stop_rx,
            64,
        );
        assert!(delay.is_none());
        assert!(result_rx.try_recv().is_err());
        assert_eq!(
            db.next_image_to_index(IMAGE_INDEX_VERSION, true, false, 0)
                .unwrap(),
            Some(pending)
        );

        // With headroom above current derived bytes: `pending` is processed normally.
        let delay = run_batch(
            &db,
            &result_tx,
            &egui::Context::default(),
            &cfg,
            &stop,
            &stop_rx,
            1024,
        );
        assert!(delay.is_none());
        match result_rx.try_recv().expect("expected Updated message") {
            IndexResultMsg::Updated { id, .. } => assert_eq!(id, pending),
            IndexResultMsg::Failed { .. } => panic!("unexpected Failed message"),
        }
        assert_eq!(
            db.next_image_to_index(IMAGE_INDEX_VERSION, true, false, 0)
                .unwrap(),
            None
        );
    }
}
