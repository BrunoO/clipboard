//! 2-step modal UI and named background worker for importing a Ditto (`Ditto.db`) database.

use super::{format_byte_size, ClipboardApp};
use crate::ditto_import::{
    import_ditto_db, scan_ditto_db, DittoImportError, DittoImportOptions, DittoImportProgress,
    DittoImportScope, DittoImportSummary, DittoScanSummary,
};
use crate::icons;
use crossbeam_channel::{Receiver, TryRecvError};
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Instant;

enum DittoWorkerEvent {
    ScanComplete(Box<Result<(PathBuf, DittoScanSummary, u64), DittoImportError>>),
    ImportProgress(DittoImportProgress),
    ImportComplete(Result<DittoImportSummary, DittoImportError>),
}

#[derive(Default)]
enum DittoImportPhase {
    #[default]
    Idle,
    Scanning {
        file_name: String,
    },
    Ready {
        path: PathBuf,
        file_name: String,
        scan: Box<DittoScanSummary>,
        current_unpinned_bytes: u64,
    },
    Importing {
        file_name: String,
        progress: DittoImportProgress,
    },
    Done {
        summary: DittoImportSummary,
    },
}

#[derive(Default)]
pub(crate) struct DittoImportState {
    pub(crate) open: bool,
    phase: DittoImportPhase,
    options: DittoImportOptions,
    error: Option<String>,
    worker_rx: Option<Receiver<DittoWorkerEvent>>,
    worker_handle: Option<JoinHandle<()>>,
    cancel_flag: Option<Arc<AtomicBool>>,
}

impl std::fmt::Debug for DittoImportState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let phase_name = match &self.phase {
            DittoImportPhase::Idle => "Idle",
            DittoImportPhase::Scanning { .. } => "Scanning",
            DittoImportPhase::Ready { .. } => "Ready",
            DittoImportPhase::Importing { .. } => "Importing",
            DittoImportPhase::Done { .. } => "Done",
        };
        f.debug_struct("DittoImportState")
            .field("open", &self.open)
            .field("phase", &phase_name)
            .field("options", &self.options)
            .field("has_error", &self.error.is_some())
            .field("has_worker", &self.worker_handle.is_some())
            .finish_non_exhaustive()
    }
}

impl DittoImportState {
    pub(crate) const fn is_busy(&self) -> bool {
        matches!(
            self.phase,
            DittoImportPhase::Scanning { .. } | DittoImportPhase::Importing { .. }
        )
    }

    pub(crate) fn join_worker(&mut self) {
        if let Some(cancel) = self.cancel_flag.take() {
            cancel.store(true, Ordering::Release);
        }
        self.worker_rx = None;
        if let Some(handle) = self.worker_handle.take() {
            let _ = handle.join();
        }
    }

    fn reset_for_open(&mut self) {
        self.join_worker();
        self.open = true;
        self.phase = DittoImportPhase::Idle;
        self.options = DittoImportOptions::default();
        self.error = None;
    }

    fn close(&mut self) {
        if self.is_busy() {
            return;
        }
        self.join_worker();
        self.open = false;
        self.phase = DittoImportPhase::Idle;
        self.error = None;
    }
}

fn display_file_name(path: &Path) -> String {
    path.file_name()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or("Ditto.db")
        .to_string()
}

fn scope_label(scope: DittoImportScope) -> &'static str {
    let di = &crate::i18n::current().ditto_import;
    match scope {
        DittoImportScope::StickyAndGrouped => &di.scope_sticky_grouped,
        DittoImportScope::Last500 => &di.scope_last_500,
        DittoImportScope::Last2000 => &di.scope_last_2000,
        DittoImportScope::All => &di.scope_all,
    }
}

enum ModalAction {
    Browse,
    StartImport,
    Close,
}

impl ClipboardApp {
    pub(super) fn open_ditto_import(&mut self, ctx: &egui::Context) {
        self.dialogs.ditto_import.reset_for_open();
        self.browse_ditto_database(ctx);
    }

    fn browse_ditto_database(&mut self, ctx: &egui::Context) {
        let di = &crate::i18n::current().ditto_import;
        let mut dialog = rfd::FileDialog::new()
            .set_title(di.file_dialog_title.clone())
            .add_filter(di.file_dialog_filter.clone(), &["db", "sqlite", "sqlite3"]);
        if let Some(default_dir) = crate::platform::ditto_default_dir() {
            dialog = dialog.set_directory(default_dir);
        }

        let picked = dialog.pick_file();
        // Native file dialogs blur the main window; reset the focus grace window so
        // `hide_on_blur` does not immediately hide the app after picking Ditto.db.
        self.window_state.last_show_instant = Some(Instant::now());

        let Some(path) = picked else {
            if matches!(self.dialogs.ditto_import.phase, DittoImportPhase::Idle) {
                self.dialogs.ditto_import.open = false;
            }
            return;
        };

        self.start_ditto_scan(path, ctx);
    }

    fn start_ditto_scan(&mut self, path: PathBuf, ctx: &egui::Context) {
        self.dialogs.ditto_import.join_worker();
        let file_name = display_file_name(&path);
        self.dialogs.ditto_import.error = None;
        self.dialogs.ditto_import.phase = DittoImportPhase::Scanning { file_name };

        let (tx, rx) = crossbeam_channel::unbounded();
        let db = self.db.clone();
        let repaint_ctx = ctx.clone();

        match std::thread::Builder::new()
            .name("clipboard-ditto-scan".to_string())
            .spawn(move || {
                let outcome = scan_ditto_db(&path).map(|summary| {
                    let current_unpinned = db.unpinned_bytes_total().unwrap_or(0);
                    (path, summary, current_unpinned)
                });
                let _ = tx.send(DittoWorkerEvent::ScanComplete(Box::new(outcome)));
                repaint_ctx.request_repaint();
            }) {
            Ok(handle) => {
                self.dialogs.ditto_import.worker_rx = Some(rx);
                self.dialogs.ditto_import.worker_handle = Some(handle);
            }
            Err(err) => {
                self.dialogs.ditto_import.phase = DittoImportPhase::Idle;
                self.dialogs.ditto_import.error = Some(err.to_string());
            }
        }
    }

    fn start_ditto_import(&mut self, ctx: &egui::Context) {
        let DittoImportPhase::Ready {
            path, file_name, ..
        } = &self.dialogs.ditto_import.phase
        else {
            return;
        };
        let path = path.clone();
        let file_name = file_name.clone();
        let options = self.dialogs.ditto_import.options;

        self.dialogs.ditto_import.join_worker();
        self.dialogs.ditto_import.error = None;
        self.dialogs.ditto_import.phase = DittoImportPhase::Importing {
            file_name,
            progress: DittoImportProgress::default(),
        };

        let (tx, rx) = crossbeam_channel::unbounded();
        let db = self.db.clone();
        let repaint_ctx = ctx.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);

        match std::thread::Builder::new()
            .name("clipboard-ditto-import".to_string())
            .spawn(move || {
                let outcome = import_ditto_db(&path, &db, options, &worker_cancel, |progress| {
                    let _ = tx.send(DittoWorkerEvent::ImportProgress(progress));
                    repaint_ctx.request_repaint();
                });
                let _ = tx.send(DittoWorkerEvent::ImportComplete(outcome));
                repaint_ctx.request_repaint();
            }) {
            Ok(handle) => {
                self.dialogs.ditto_import.worker_rx = Some(rx);
                self.dialogs.ditto_import.worker_handle = Some(handle);
                self.dialogs.ditto_import.cancel_flag = Some(cancel);
            }
            Err(err) => {
                self.dialogs.ditto_import.phase = DittoImportPhase::Idle;
                self.dialogs.ditto_import.error = Some(err.to_string());
            }
        }
    }

    pub(super) fn handle_ditto_import_events(&mut self, ctx: &egui::Context) {
        let mut disconnected = false;
        let mut finished_summary: Option<DittoImportSummary> = None;

        while let Some(rx) = self.dialogs.ditto_import.worker_rx.as_ref() {
            match rx.try_recv() {
                Ok(DittoWorkerEvent::ScanComplete(result)) => {
                    disconnected = true;
                    match *result {
                        Ok((path, scan, current_unpinned_bytes)) => {
                            let file_name = display_file_name(&path);
                            self.dialogs.ditto_import.error = None;
                            self.dialogs.ditto_import.phase = DittoImportPhase::Ready {
                                path,
                                file_name,
                                scan: Box::new(scan),
                                current_unpinned_bytes,
                            };
                        }
                        Err(err) => {
                            self.dialogs.ditto_import.phase = DittoImportPhase::Idle;
                            self.dialogs.ditto_import.error = Some(err.to_string());
                        }
                    }
                    break;
                }
                Ok(DittoWorkerEvent::ImportProgress(progress)) => {
                    if let DittoImportPhase::Importing {
                        progress: current, ..
                    } = &mut self.dialogs.ditto_import.phase
                    {
                        *current = progress;
                    }
                }
                Ok(DittoWorkerEvent::ImportComplete(result)) => {
                    disconnected = true;
                    match result {
                        Ok(summary) => {
                            self.dialogs.ditto_import.error = None;
                            self.dialogs.ditto_import.phase = DittoImportPhase::Done { summary };
                            finished_summary = Some(summary);
                        }
                        Err(err) => {
                            self.dialogs.ditto_import.phase = DittoImportPhase::Idle;
                            self.dialogs.ditto_import.error = Some(err.to_string());
                        }
                    }
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }

        if disconnected {
            self.dialogs.ditto_import.join_worker();
        }

        if let Some(summary) = finished_summary {
            self.refresh_items();
            if summary.imported_images > 0 {
                self.wake_image_indexer(ctx);
            }
        }
    }

    pub(super) fn render_ditto_import_modal(&mut self, ctx: &egui::Context, is_dark: bool) {
        if !self.dialogs.ditto_import.open {
            return;
        }

        let is_busy = self.dialogs.ditto_import.is_busy();
        if !is_busy && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.dialogs.ditto_import.close();
            return;
        }

        let clicked_outside = Self::render_modal_backdrop(ctx, "ditto_import_backdrop");
        if clicked_outside && !is_busy {
            self.dialogs.ditto_import.close();
            return;
        }

        let di = &crate::i18n::current().ditto_import;
        let max_db_bytes = self.settings.max_db_bytes();
        let mut action: Option<ModalAction> = None;

        egui::Window::new(&di.modal_title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .order(egui::Order::Foreground)
            .fixed_size(egui::vec2(480.0, 0.0))
            .show(ctx, |ui| {
                ui.add_space(4.0);
                if let Some(error) = &self.dialogs.ditto_import.error {
                    render_banner(ui, crate::theme::error_color(is_dark), error);
                    ui.add_space(8.0);
                }

                match &self.dialogs.ditto_import.phase {
                    DittoImportPhase::Idle => {
                        action = render_idle_body(ui, is_dark);
                    }
                    DittoImportPhase::Scanning { file_name } => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(crate::i18n::fmt1(&di.scanning_label, file_name));
                        });
                        ui.add_space(8.0);
                    }
                    DittoImportPhase::Ready {
                        file_name,
                        scan,
                        current_unpinned_bytes,
                        ..
                    } => {
                        let scan_clone = scan.as_ref().clone();
                        let file_name_clone = file_name.clone();
                        let current_unpinned = *current_unpinned_bytes;
                        action = render_ready_body(
                            ui,
                            is_dark,
                            &file_name_clone,
                            &scan_clone,
                            current_unpinned,
                            max_db_bytes,
                            &mut self.dialogs.ditto_import.options,
                        );
                    }
                    DittoImportPhase::Importing {
                        file_name,
                        progress,
                    } => {
                        render_importing_body(ui, file_name, *progress);
                    }
                    DittoImportPhase::Done { summary } => {
                        action = render_done_body(ui, is_dark, *summary);
                    }
                }
            });

        match action {
            Some(ModalAction::Browse) => self.browse_ditto_database(ctx),
            Some(ModalAction::StartImport) => self.start_ditto_import(ctx),
            Some(ModalAction::Close) => self.dialogs.ditto_import.close(),
            None => {}
        }
    }
}

fn render_idle_body(ui: &mut egui::Ui, is_dark: bool) -> Option<ModalAction> {
    let di = &crate::i18n::current().ditto_import;
    let mut action = None;
    ui.label(
        egui::RichText::new(&di.idle_description).color(crate::theme::text_secondary(is_dark)),
    );
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        if ui
            .button(icons::button_label_job(
                ui,
                icons::FOLDER,
                &di.choose_file_btn,
            ))
            .clicked()
        {
            action = Some(ModalAction::Browse);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .button(&crate::i18n::current().dialogs.cancel_esc)
                .clicked()
            {
                action = Some(ModalAction::Close);
            }
        });
    });
    action
}

fn render_importing_body(ui: &mut egui::Ui, file_name: &str, progress: DittoImportProgress) {
    let di = &crate::i18n::current().ditto_import;
    ui.label(crate::i18n::fmt1(&di.importing_label, file_name));
    ui.add_space(6.0);
    let fraction = if progress.total == 0 {
        0.0
    } else {
        let processed = u32::try_from(progress.processed).unwrap_or(u32::MAX);
        let total = u32::try_from(progress.total).unwrap_or(u32::MAX).max(1);
        f32::from(u16::try_from((u64::from(processed) * 1000) / u64::from(total)).unwrap_or(1000))
            / 1000.0
    };
    ui.add(
        egui::ProgressBar::new(fraction)
            .text(crate::i18n::fmt2(
                &di.progress_fmt,
                progress.processed,
                progress.total,
            ))
            .animate(true),
    );
    ui.add_space(8.0);
}

fn render_banner(ui: &mut egui::Ui, accent: egui::Color32, text: &str) {
    let fill = egui::Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 26);
    egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(1.0, accent))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new(text).color(accent).size(12.0));
        });
}

fn render_ready_body(
    ui: &mut egui::Ui,
    is_dark: bool,
    file_name: &str,
    scan: &DittoScanSummary,
    current_unpinned_bytes: u64,
    max_db_bytes: u64,
    options: &mut DittoImportOptions,
) -> Option<ModalAction> {
    let di = &crate::i18n::current().ditto_import;
    let mut action = None;

    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(format!("{} {file_name}", icons::DATABASE))
                .strong()
                .color(crate::theme::text_primary(is_dark)),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button(&di.change_file_btn).clicked() {
                action = Some(ModalAction::Browse);
            }
        });
    });

    ui.add_space(4.0);
    let summary_text = crate::i18n::fmt3(
        &di.scan_summary_fmt,
        scan.text_clips,
        scan.sticky_clips,
        scan.group_count,
    );
    let images_text = crate::i18n::fmt1(&di.scan_images_fmt, scan.image_clips);
    ui.label(
        egui::RichText::new(format!("{summary_text} · {images_text}"))
            .size(12.0)
            .color(crate::theme::text_secondary(is_dark)),
    );

    ui.add_space(8.0);
    ui.separator();
    ui.add_space(8.0);

    ui.label(
        egui::RichText::new(&di.scope_heading)
            .strong()
            .size(12.0)
            .color(crate::theme::text_primary(is_dark)),
    );
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        for scope in DittoImportScope::ALL_VARIANTS {
            ui.selectable_value(&mut options.scope, scope, scope_label(scope));
        }
    });

    ui.add_space(8.0);
    ui.checkbox(&mut options.include_text, &di.opt_include_text);
    ui.checkbox(&mut options.include_images, &di.opt_include_images);
    ui.checkbox(&mut options.pin_sticky, &di.opt_pin_sticky);
    ui.checkbox(&mut options.preserve_metadata, &di.opt_preserve_metadata);

    let est = scan.estimate_for(options.scope);
    let selected_count = est.selected_clip_count(*options);
    let est_unpinned = est.estimated_unpinned_bytes(*options);

    if max_db_bytes > 0 && current_unpinned_bytes.saturating_add(est_unpinned) > max_db_bytes {
        ui.add_space(8.0);
        let warning = crate::i18n::fmt2(
            &di.budget_warning_fmt,
            format_byte_size(est_unpinned),
            format_byte_size(max_db_bytes),
        );
        render_banner(ui, crate::theme::warning_color(is_dark), &warning);
    }

    ui.add_space(10.0);
    ui.horizontal(|ui| {
        let can_import = (options.include_text || options.include_images) && selected_count > 0;
        let import_label = crate::i18n::fmt1(&di.import_btn_fmt, selected_count);
        if ui
            .add_enabled(
                can_import,
                egui::Button::new(icons::button_label_job(ui, icons::DATABASE, &import_label)),
            )
            .clicked()
        {
            action = Some(ModalAction::StartImport);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .button(&crate::i18n::current().dialogs.cancel_esc)
                .clicked()
            {
                action = Some(ModalAction::Close);
            }
        });
    });

    action
}

fn render_done_body(
    ui: &mut egui::Ui,
    is_dark: bool,
    summary: DittoImportSummary,
) -> Option<ModalAction> {
    let di = &crate::i18n::current().ditto_import;
    let mut action = None;

    ui.label(
        egui::RichText::new(&di.done_heading)
            .strong()
            .color(crate::theme::success_color(is_dark)),
    );
    ui.add_space(6.0);

    let mut stats = vec![
        crate::i18n::fmt1(&di.stat_imported_fmt, summary.total_imported()),
        crate::i18n::fmt1(&di.stat_duplicates_fmt, summary.duplicates_skipped),
        crate::i18n::fmt1(&di.stat_secrets_fmt, summary.secrets_masked),
    ];
    if summary.skipped_oversized_or_corrupt > 0 {
        stats.push(crate::i18n::fmt1(
            &di.stat_skipped_fmt,
            summary.skipped_oversized_or_corrupt,
        ));
    }
    ui.label(egui::RichText::new(stats.join(" · ")).color(crate::theme::text_primary(is_dark)));

    ui.add_space(8.0);
    render_banner(
        ui,
        crate::theme::text_secondary(is_dark),
        &di.plaintext_reminder,
    );

    ui.add_space(10.0);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if ui.button(&di.done_close_btn).clicked() {
            action = Some(ModalAction::Close);
        }
    });

    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_busy_close_and_reset_transitions() {
        let mut state = DittoImportState::default();
        assert!(!state.is_busy());
        assert!(format!("{state:?}").contains("Idle"));

        state.open = true;
        state.phase = DittoImportPhase::Scanning {
            file_name: "Ditto.db".to_owned(),
        };
        assert!(state.is_busy());
        assert!(format!("{state:?}").contains("Scanning"));

        // close() must refuse while busy
        state.close();
        assert!(state.open);
        assert!(state.is_busy());

        state.phase = DittoImportPhase::Importing {
            file_name: "Ditto.db".to_owned(),
            progress: DittoImportProgress::default(),
        };
        assert!(state.is_busy());
        assert!(format!("{state:?}").contains("Importing"));

        // Done is not busy, so close() resets to Idle and closes modal
        state.phase = DittoImportPhase::Done {
            summary: DittoImportSummary::default(),
        };
        assert!(!state.is_busy());
        state.close();
        assert!(!state.open);
        assert!(matches!(state.phase, DittoImportPhase::Idle));

        // reset_for_open opens and clears error/options
        state.error = Some("boom".to_owned());
        state.options.include_text = false;
        state.reset_for_open();
        assert!(state.open);
        assert!(state.error.is_none());
        assert!(state.options.include_text);
    }

    #[test]
    fn join_worker_sets_cancel_flag_and_clears_handle() {
        let flag = Arc::new(AtomicBool::new(false));
        let worker_flag = Arc::clone(&flag);
        let handle = std::thread::Builder::new()
            .name("test-ditto-cancel".to_owned())
            .spawn(move || {
                while !worker_flag.load(Ordering::Acquire) {
                    std::thread::yield_now();
                }
            })
            .expect("spawn");

        let mut state = DittoImportState {
            cancel_flag: Some(Arc::clone(&flag)),
            worker_handle: Some(handle),
            ..DittoImportState::default()
        };
        state.join_worker();

        assert!(flag.load(Ordering::Acquire));
        assert!(state.cancel_flag.is_none());
        assert!(state.worker_handle.is_none());
        assert!(state.worker_rx.is_none());
    }

    #[test]
    fn display_file_name_and_scope_labels() {
        assert_eq!(
            display_file_name(Path::new("/tmp/MyDitto.db")),
            "MyDitto.db"
        );
        assert_eq!(display_file_name(Path::new("")), "Ditto.db");
        for scope in DittoImportScope::ALL_VARIANTS {
            assert_ne!(scope_label(scope), "");
        }
    }
}
