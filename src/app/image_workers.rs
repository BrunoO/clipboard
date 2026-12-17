//! Bounded background workers for on-device image OCR and QR scanning.

use super::image_index;
use super::workbench::OcrDestination;
use super::{ClipboardApp, FilterCounts, OcrResultMsg, QrResultMsg, QrScanStatus};
use crate::icons;
use crate::media;
use eframe::egui;
use std::sync::mpsc::Sender;

const MAX_QR_SCAN_RESULTS: usize = 64;

struct OcrJob {
    id: i64,
    destination: OcrDestination,
    png_bytes: Vec<u8>,
    ctx: egui::Context,
}

/// Single bounded background worker for on-device image OCR, lazily started on first use
/// and deterministically joined on application shutdown.
pub(super) struct OcrWorker {
    job_tx: Option<crossbeam_channel::Sender<OcrJob>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

struct QrJob {
    id: i64,
    png_bytes: Vec<u8>,
    ctx: egui::Context,
}

/// Bounded, lazily started background worker for explicit QR scans.
pub(super) struct QrWorker {
    job_tx: Option<crossbeam_channel::Sender<QrJob>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl QrWorker {
    const QUEUE_CAPACITY: usize = 2;

    fn spawn(result_tx: Sender<QrResultMsg>) -> std::io::Result<Self> {
        let (job_tx, job_rx) = crossbeam_channel::bounded::<QrJob>(Self::QUEUE_CAPACITY);
        let handle = std::thread::Builder::new()
            .name("clipboard-qr-worker".to_string())
            .spawn(move || {
                while let Ok(job) = job_rx.recv() {
                    let result = media::decode_qr_codes_from_png(&job.png_bytes)
                        .map_err(|error| error.to_string());
                    let _ = result_tx.send((job.id, result));
                    job.ctx.request_repaint();
                }
            })?;
        Ok(Self {
            job_tx: Some(job_tx),
            handle: Some(handle),
        })
    }

    fn enqueue(&self, job: QrJob) -> Result<(), crossbeam_channel::TrySendError<QrJob>> {
        match &self.job_tx {
            Some(tx) => tx.try_send(job),
            None => Err(crossbeam_channel::TrySendError::Disconnected(job)),
        }
    }

    fn shutdown(&mut self) {
        self.job_tx.take();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl OcrWorker {
    const QUEUE_CAPACITY: usize = 4;

    fn spawn(result_tx: Sender<OcrResultMsg>) -> std::io::Result<Self> {
        let (job_tx, job_rx) = crossbeam_channel::bounded::<OcrJob>(Self::QUEUE_CAPACITY);
        let handle = std::thread::Builder::new()
            .name("clipboard-ocr-worker".to_string())
            .spawn(move || {
                while let Ok(job) = job_rx.recv() {
                    let res = crate::platform::extract_text_from_png(&job.png_bytes)
                        .map(|text| (job.id, text))
                        .map_err(|err| (job.id, err));
                    let _ = result_tx.send((job.destination, res));
                    job.ctx.request_repaint();
                }
            })?;
        Ok(Self {
            job_tx: Some(job_tx),
            handle: Some(handle),
        })
    }

    fn enqueue(&self, job: OcrJob) -> Result<(), crossbeam_channel::TrySendError<OcrJob>> {
        match &self.job_tx {
            Some(tx) => tx.try_send(job),
            None => Err(crossbeam_channel::TrySendError::Disconnected(job)),
        }
    }

    fn shutdown(&mut self) {
        self.job_tx.take();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl ClipboardApp {
    pub(super) fn start_image_ocr(&mut self, id: i64, ctx: &egui::Context) {
        self.start_image_ocr_to(id, OcrDestination::Clipboard, ctx);
    }

    pub(super) fn start_image_ocr_to(
        &mut self,
        id: i64,
        destination: OcrDestination,
        ctx: &egui::Context,
    ) {
        if !crate::platform::supports_image_ocr() {
            self.show_warning_toast(&format!(
                "{} {}",
                icons::WARNING,
                crate::i18n::current().toasts.ocr_unsupported
            ));
            return;
        }

        let Some(png_bytes) = self.load_image_bytes_or_toast(id) else {
            return;
        };

        if self.ocr_worker.is_none() {
            match OcrWorker::spawn(self.services.ocr_tx.clone()) {
                Ok(worker) => self.ocr_worker = Some(worker),
                Err(e) => {
                    crate::logging::log_message(
                        "ERROR",
                        &format!("Failed to spawn OCR worker: {e}"),
                    );
                    self.show_error_toast(&format!(
                        "{} {}",
                        icons::WARNING,
                        crate::i18n::fmt1(&crate::i18n::current().toasts.failed_start_ocr, &e)
                    ));
                    return;
                }
            }
        }

        let job = OcrJob {
            id,
            destination,
            png_bytes,
            ctx: ctx.clone(),
        };
        if let Some(worker) = &self.ocr_worker {
            match worker.enqueue(job) {
                Ok(()) => {
                    if matches!(destination, OcrDestination::Clipboard) {
                        self.show_toast(&format!(
                            "{} {}",
                            icons::ARROWS_CLOCKWISE,
                            crate::i18n::current().toasts.ocr_extracting
                        ));
                    }
                }
                Err(crossbeam_channel::TrySendError::Full(_)) => {
                    self.show_warning_toast(&format!(
                        "{} {}",
                        icons::WARNING,
                        crate::i18n::current().toasts.ocr_busy
                    ));
                }
                Err(crossbeam_channel::TrySendError::Disconnected(_)) => {
                    self.ocr_worker = None;
                    self.show_error_toast(&format!(
                        "{} {}",
                        icons::WARNING,
                        crate::i18n::current().toasts.ocr_stopped
                    ));
                }
            }
        }
    }

    pub(super) fn start_qr_scan(&mut self, id: i64, ctx: &egui::Context) {
        if matches!(self.qr_scan_results.get(&id), Some(QrScanStatus::Scanning)) {
            return;
        }

        let png_bytes = match self.db.get_image_data(id) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => {
                self.show_warning_toast(&format!(
                    "{} {}",
                    icons::WARNING,
                    crate::i18n::current().toasts.image_missing
                ));
                return;
            }
            Err(error) => {
                self.show_error_toast(&format!(
                    "{} {}",
                    icons::WARNING,
                    crate::i18n::fmt1(&crate::i18n::current().toasts.failed_load_image, &error)
                ));
                return;
            }
        };

        if self.qr_worker.is_none() {
            match QrWorker::spawn(self.services.qr_tx.clone()) {
                Ok(worker) => self.qr_worker = Some(worker),
                Err(error) => {
                    crate::logging::log_message(
                        "ERROR",
                        &format!("Failed to spawn QR scan worker: {error}"),
                    );
                    self.show_error_toast(&format!(
                        "{} {}",
                        icons::WARNING,
                        crate::i18n::current().toasts.failed_start_qr
                    ));
                    return;
                }
            }
        }

        if self.qr_scan_results.len() >= MAX_QR_SCAN_RESULTS {
            if let Some(oldest_completed_id) =
                self.qr_scan_results.iter().find_map(|(&item_id, state)| {
                    (!matches!(state, QrScanStatus::Scanning)).then_some(item_id)
                })
            {
                self.qr_scan_results.remove(&oldest_completed_id);
            }
        }
        self.qr_scan_results.insert(id, QrScanStatus::Scanning);

        let job = QrJob {
            id,
            png_bytes,
            ctx: ctx.clone(),
        };
        if let Some(worker) = &self.qr_worker {
            match worker.enqueue(job) {
                Ok(()) => self.show_toast(&format!(
                    "{} {}",
                    icons::ARROWS_CLOCKWISE,
                    crate::i18n::current().toasts.qr_scanning
                )),
                Err(crossbeam_channel::TrySendError::Full(_)) => {
                    self.qr_scan_results.insert(id, QrScanStatus::Failed);
                    self.show_warning_toast(&format!(
                        "{} {}",
                        icons::WARNING,
                        crate::i18n::current().toasts.qr_busy
                    ));
                }
                Err(crossbeam_channel::TrySendError::Disconnected(_)) => {
                    self.qr_worker = None;
                    self.qr_scan_results.insert(id, QrScanStatus::Failed);
                    self.show_error_toast(&format!(
                        "{} {}",
                        icons::WARNING,
                        crate::i18n::current().toasts.qr_stopped
                    ));
                }
            }
        }
    }

    pub(super) fn handle_qr_results(&mut self) {
        while let Ok((id, result)) = self.services.qr_rx.try_recv() {
            if !self.qr_scan_results.contains_key(&id) {
                continue;
            }
            match result {
                Ok(payloads) => {
                    let payloads = image_index::prepare_qr_payloads(payloads);
                    let count = payloads.len();
                    let mut updated_loaded_item = false;
                    if let Err(error) = self.db.set_image_index(
                        id,
                        None,
                        &payloads,
                        crate::db::INDEX_STATE_QR_SETTLED,
                        crate::db::IMAGE_INDEX_VERSION,
                    ) {
                        crate::logging::log_message(
                            "WARN",
                            &format!("Failed to persist QR payloads for image {id}: {error}"),
                        );
                    } else if let Some(item) = self.items.iter_mut().find(|item| item.id == id) {
                        item.qr_payloads.clone_from(&payloads);
                        updated_loaded_item = true;
                    }
                    if updated_loaded_item && !self.search_query.trim().is_empty() {
                        self.filter_counts =
                            FilterCounts::from_items_matching(&self.items, &self.search_query);
                        self.rebuild_filtered_indices();
                    }
                    self.qr_scan_results
                        .insert(id, QrScanStatus::Complete(payloads));
                    let t = &crate::i18n::current().toasts;
                    if count == 0 {
                        self.show_toast(&format!("{} {}", icons::INFO, t.no_qr_found));
                    } else if count == 1 {
                        self.show_toast(&format!("{} {}", icons::CHECK, t.qr_found_one));
                    } else {
                        self.show_toast(&format!(
                            "{} {}",
                            icons::CHECK,
                            crate::i18n::fmt1(&t.qr_found_other, count)
                        ));
                    }
                }
                Err(error) => {
                    crate::logging::log_message(
                        "WARN",
                        &format!("QR scan failed for image {id}: {error}"),
                    );
                    self.qr_scan_results.insert(id, QrScanStatus::Failed);
                    self.show_warning_toast(&format!(
                        "{} {}",
                        icons::WARNING,
                        crate::i18n::current().toasts.qr_scan_failed
                    ));
                }
            }
        }
    }

    pub(super) fn handle_ocr_results(&mut self, ctx: &egui::Context) {
        while let Ok((destination, res)) = self.services.ocr_rx.try_recv() {
            match destination {
                OcrDestination::Clipboard => match res {
                    Ok((_id, text)) => {
                        let trimmed = text.trim();
                        if trimmed.is_empty() {
                            self.show_toast(&format!(
                                "{} {}",
                                icons::INFO,
                                crate::i18n::current().toasts.no_text_detected
                            ));
                        } else {
                            let char_count = trimmed.chars().count();
                            let line_count = trimmed.lines().count();
                            let is_secret = crate::secret::is_likely_secret(trimmed);
                            let toast = format!(
                                "{} {}",
                                icons::CHECK,
                                crate::i18n::fmt2(
                                    &crate::i18n::current().toasts.extracted_chars,
                                    char_count,
                                    line_count
                                )
                            );
                            let dismiss = self.settings.hide_on_copy;
                            self.copy_transformed_to_clipboard(
                                trimmed, &toast, is_secret, dismiss, ctx,
                            );
                        }
                    }
                    Err((_id, err)) => {
                        self.show_warning_toast(&format!(
                            "{} {}",
                            icons::WARNING,
                            crate::i18n::fmt1(&crate::i18n::current().toasts.ocr_failed, &err)
                        ));
                    }
                },
                OcrDestination::Workbench { session_id } => {
                    let mapped = res.map(|(_id, text)| text).map_err(|(_id, err)| err);
                    if self.workbench.complete_ocr(session_id, mapped) {
                        self.show_toast(&format!(
                            "{} {}",
                            icons::CHECK,
                            crate::i18n::current().toasts.ocr_extracted_workbench
                        ));
                    }
                }
            }
        }
    }

    /// Stops and joins the lazily started OCR and QR workers.
    pub(super) fn shutdown_image_workers(&mut self) {
        if let Some(worker) = self.ocr_worker.as_mut() {
            worker.shutdown();
        }
        if let Some(worker) = self.qr_worker.as_mut() {
            worker.shutdown();
        }
    }
}
