mod card_menu;
mod card_view;
mod changelog;
mod chrome_view;
mod dialogs;
mod ditto_import_view;
mod generator_view;
mod history_view;
mod image_index;
mod keyboard;
mod paste_stack;
mod search_highlight;
mod settings_view;
mod shell_history_import;
mod window_state;
mod workbench;
mod workbench_find;
mod workbench_view;

pub(crate) use dialogs::DialogState;
use history_view::ItemAction;
pub(super) use keyboard::active_modifier_labels;
use keyboard::{
    format_recorded_hotkey, read_history_nav_input, HistoryNavAction, HistoryNavInput, NavStep,
};
pub(crate) use paste_stack::{FormCellStep, PasteStackState, PastedReconciliation, StackMode};
pub(crate) use window_state::{
    should_hide_on_blur, should_reopen_on_focus, BlurPolicy, BlurWindowState, FocusActivationState,
    WindowFocusState,
};
use workbench::{OcrDestination, WorkbenchState};

use crate::db::{ClipboardItem, Database, ItemKind};
use crate::hotkey::HotkeyService;
use crate::icons;
use crate::media;
use crate::platform;
use crate::settings::AppSettings;
use crate::tray::{TrayAction, TrayService};
use arboard::Clipboard;
use eframe::egui;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

const MAX_CACHED_TEXTURES: usize = 24;
const QUICK_START_GUIDE: &str = include_str!("../../docs/QUICK_START.md");
const QUICK_START_GUIDE_LABEL: &str = "Quick Start Guide";
const QUICK_START_GUIDE_FR: &str = include_str!("../../docs/locales/fr/QUICK_START.md");
const QUICK_START_GUIDE_LABEL_FR: &str = "Guide de démarrage";
const RHAI_SCRIPT_PROMPT: &str = include_str!("../../docs/RHAI_SCRIPT_PROMPT.md");
const RHAI_SCRIPT_PROMPT_LABEL: &str = "Rhai Script Generation Prompt";
const KEYBOARD_SHORTCUTS: &str = include_str!("../../docs/KEYBOARD_SHORTCUTS.md");
const KEYBOARD_SHORTCUTS_LABEL: &str = "Keyboard Shortcuts";
const KEYBOARD_SHORTCUTS_FR: &str = include_str!("../../docs/locales/fr/KEYBOARD_SHORTCUTS.md");
const KEYBOARD_SHORTCUTS_LABEL_FR: &str = "Raccourcis clavier";

const fn starter_quick_start(locale: crate::i18n::ResolvedLocale) -> (&'static str, &'static str) {
    match locale {
        crate::i18n::ResolvedLocale::En => (QUICK_START_GUIDE, QUICK_START_GUIDE_LABEL),
        crate::i18n::ResolvedLocale::Fr => (QUICK_START_GUIDE_FR, QUICK_START_GUIDE_LABEL_FR),
    }
}

const fn starter_keyboard_shortcuts(
    locale: crate::i18n::ResolvedLocale,
) -> (&'static str, &'static str) {
    match locale {
        crate::i18n::ResolvedLocale::En => (KEYBOARD_SHORTCUTS, KEYBOARD_SHORTCUTS_LABEL),
        crate::i18n::ResolvedLocale::Fr => (KEYBOARD_SHORTCUTS_FR, KEYBOARD_SHORTCUTS_LABEL_FR),
    }
}

/// Bound-capped LRU texture cache for clipboard image previews.
/// Drops `egui::TextureHandle` references when capacity is exceeded or items are purged,
/// immediately freeing underlying GPU VRAM. Failed loads are remembered so a broken
/// blob is not retried on every frame.
#[derive(Default)]
pub(crate) struct ImageTextureCache {
    textures: HashMap<i64, egui::TextureHandle>,
    access_order: VecDeque<i64>,
    failed_ids: HashSet<i64>,
}

impl ImageTextureCache {
    #[must_use]
    pub(crate) fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub(crate) fn is_cached(&self, id: i64) -> bool {
        self.textures.contains_key(&id) || self.failed_ids.contains(&id)
    }

    pub(crate) fn get_or_load(
        &mut self,
        id: i64,
        db: &Database,
        ctx: &egui::Context,
    ) -> Option<&egui::TextureHandle> {
        if self.textures.contains_key(&id) {
            if let Some(pos) = self.access_order.iter().position(|&x| x == id) {
                self.access_order.remove(pos);
            }
            self.access_order.push_back(id);
            return self.textures.get(&id);
        }
        if self.failed_ids.contains(&id) {
            return None;
        }

        let Ok(Some(png_bytes)) = db.get_image_data(id) else {
            self.failed_ids.insert(id);
            return None;
        };
        let Ok((w, h, rgba)) = media::png_to_rgba(&png_bytes) else {
            self.failed_ids.insert(id);
            return None;
        };
        let max_texture_side = ctx.input(|i| i.max_texture_side).clamp(256, 2048);
        let (w, h, rgba) = media::downscale_rgba_for_texture(w, h, rgba, max_texture_side);
        let color_image = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
        let handle = ctx.load_texture(
            format!("clip_img_{id}"),
            color_image,
            egui::TextureOptions::LINEAR,
        );

        while self.textures.len() >= MAX_CACHED_TEXTURES {
            if let Some(oldest_id) = self.access_order.pop_front() {
                self.textures.remove(&oldest_id);
            } else {
                break;
            }
        }

        self.access_order.push_back(id);
        self.failed_ids.remove(&id);
        self.textures.insert(id, handle);
        self.textures.get(&id)
    }

    pub(crate) fn remove(&mut self, id: i64) {
        self.textures.remove(&id);
        self.failed_ids.remove(&id);
        if let Some(pos) = self.access_order.iter().position(|&x| x == id) {
            self.access_order.remove(pos);
        }
    }

    pub(crate) fn clear(&mut self) {
        self.textures.clear();
        self.access_order.clear();
        self.failed_ids.clear();
    }

    pub(crate) fn retain_active(&mut self, active_ids: &HashSet<i64>) {
        self.textures.retain(|id, _| active_ids.contains(id));
        self.access_order.retain(|id| active_ids.contains(id));
        self.failed_ids.retain(|id| active_ids.contains(id));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ContentFilter {
    #[default]
    All,
    Text,
    Links,
    Code,
    Colors,
    Files,
    Pinned,
    Image,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ActiveView {
    #[default]
    History,
    Generator,
    Workbench,
    Settings,
}

#[derive(Debug, Clone, Copy, Default)]
struct FilterCounts {
    all: usize,
    text: usize,
    links: usize,
    code: usize,
    colors: usize,
    files: usize,
    pinned: usize,
    images: usize,
}

impl FilterCounts {
    fn from_items(items: &[ClipboardItem]) -> Self {
        Self::from_items_matching(items, "")
    }

    fn from_items_matching(items: &[ClipboardItem], search_query: &str) -> Self {
        let query_lower = search_query.trim().to_lowercase();
        let mut counts = Self::default();
        for item in items {
            if !query_lower.is_empty() && !item_matches_search_query(item, &query_lower) {
                continue;
            }
            counts.all += 1;
            match item.kind {
                ItemKind::Text => counts.text += 1,
                ItemKind::Url => counts.links += 1,
                ItemKind::Code => counts.code += 1,
                ItemKind::Color => counts.colors += 1,
                ItemKind::Files => counts.files += 1,
                ItemKind::Secret => {}
                ItemKind::Image => counts.images += 1,
            }
            if item.is_pinned {
                counts.pinned += 1;
            }
            if item.kind != ItemKind::Color && !item.embedded_colors().is_empty() {
                counts.colors += 1;
            }
        }
        counts
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToastSeverity {
    Success,
    Warning,
    Error,
}

struct Toast {
    message: String,
    severity: ToastSeverity,
    shown_at: Instant,
}

pub(crate) type OcrResultMsg = (OcrDestination, Result<(i64, String), (i64, String)>);
pub(crate) type QrResultMsg = (i64, Result<Vec<String>, String>);

#[derive(Debug, Clone)]
pub(super) enum QrScanStatus {
    Scanning,
    Complete(Vec<String>),
    Failed,
}

/// Holds inter-thread communication channels and background services.
pub(crate) struct AppServices {
    pub(crate) notify_rx: Receiver<()>,
    pub(crate) hotkey_rx: Receiver<()>,
    pub(crate) paste_next_rx: crossbeam_channel::Receiver<()>,
    pub(crate) quick_transform_rx: Receiver<()>,
    pub(crate) hotkey_service: Option<HotkeyService>,
    pub(crate) tray_rx: Receiver<TrayAction>,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub(crate) tray_service: Option<TrayService>,
    pub(crate) monitor_shutdown_tx: Sender<()>,
    pub(crate) monitor_handle: Option<std::thread::JoinHandle<()>>,
    pub(crate) ocr_rx: Receiver<OcrResultMsg>,
    pub(crate) ocr_tx: Sender<OcrResultMsg>,
    pub(crate) qr_rx: Receiver<QrResultMsg>,
    pub(crate) qr_tx: Sender<QrResultMsg>,
}

impl AppServices {
    /// Shuts down all background workers and joins threads.
    pub(crate) fn shutdown(&mut self) {
        if let Some(hotkey) = self.hotkey_service.as_mut() {
            hotkey.shutdown();
        }
        let _ = self.monitor_shutdown_tx.send(());
        if let Some(handle) = self.monitor_handle.take() {
            let _ = handle.join();
        }
    }
}

/// Reserved `PasteNextJob::seq` sentinel used by Quick Transform so its outcomes never
/// collide with Paste Stack sequence numbers (`1..`).
const QUICK_TRANSFORM_PASTE_SEQ: u64 = u64::MAX;

/// Ephemeral dialog and modal interaction state.
pub(super) const HISTORY_VISIBLE_BATCH_STEP: usize = 50;
/// Internal upper bound on rows loaded into RAM for UI search/browse (pruning is governed by `max_db_size_mb`).
const MAX_LOADED_HISTORY_ROWS: usize = 25_000;
const MAX_QR_SCAN_RESULTS: usize = 64;

/// Computes the total on-disk footprint of the `SQLCipher` database and its WAL/SHM sidecars.
pub(super) fn db_disk_size_bytes(data_dir: &std::path::Path) -> u64 {
    [
        "clipboard_history.db",
        "clipboard_history.db-wal",
        "clipboard_history.db-shm",
    ]
    .iter()
    .map(|name| std::fs::metadata(data_dir.join(name)).map_or(0, |m| m.len()))
    .sum()
}

/// Formats a byte count into a compact human-readable size label (B, KB, MB, GB).
pub(super) fn format_byte_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * KB;
    const GB: u64 = 1024 * MB;

    if bytes >= GB {
        let whole = bytes / GB;
        let tenths = (bytes % GB) * 10 / GB;
        format!("{whole}.{tenths} GB")
    } else if bytes >= MB {
        let whole = bytes / MB;
        let tenths = (bytes % MB) * 10 / MB;
        format!("{whole}.{tenths} MB")
    } else if bytes >= KB {
        let whole = bytes / KB;
        let tenths = (bytes % KB) * 10 / KB;
        format!("{whole}.{tenths} KB")
    } else {
        format!("{bytes} B")
    }
}

struct OcrJob {
    id: i64,
    destination: OcrDestination,
    png_bytes: Vec<u8>,
    ctx: egui::Context,
}

/// Single bounded background worker for on-device image OCR, lazily started on first use
/// and deterministically joined on application shutdown.
struct OcrWorker {
    job_tx: Option<crossbeam_channel::Sender<OcrJob>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

struct QrJob {
    id: i64,
    png_bytes: Vec<u8>,
    ctx: egui::Context,
}

/// Bounded, lazily started background worker for explicit QR scans.
struct QrWorker {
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

/// Cached per-item code/table metadata so rendering cards avoids re-running language
/// detection (e.g. `serde_json` parsing), tabular parsing, and full line counts every frame.
#[derive(Debug, Clone, Copy)]
pub(super) struct CodeCardMeta {
    pub(super) lang: Option<crate::code::CodeLanguage>,
    pub(super) line_count: usize,
    pub(super) table_dims: Option<(usize, usize)>,
    pub(super) hidden_char_count: usize,
}

pub(crate) struct ClipboardApp {
    db: Database,
    key_storage_mode: crate::crypto::KeyStorageMode,
    search_query: String,
    content_filter: ContentFilter,
    items: Vec<ClipboardItem>,
    filter_counts: FilterCounts,
    filtered_indices: std::sync::Arc<[usize]>,
    newest_stackable_item_id: Option<i64>,
    code_meta_cache: HashMap<i64, CodeCardMeta>,
    ocr_worker: Option<OcrWorker>,
    qr_worker: Option<QrWorker>,
    image_index_worker: Option<image_index::ImageIndexWorker>,
    qr_scan_results: HashMap<i64, QrScanStatus>,
    workbench: WorkbenchState,
    clipboard_writer: Option<Clipboard>,
    toast: Option<Toast>,
    pending_toast: Option<(String, ToastSeverity)>,
    last_query_cached: String,
    services: AppServices,
    texture_cache: ImageTextureCache,
    window_state: WindowFocusState,
    selected_index: usize,
    focus_search_input: bool,
    settings: AppSettings,
    active_view: ActiveView,
    password_gen: crate::password::PasswordGeneratorState,
    revealed_secrets: HashSet<i64>,
    pending_clipboard_clear: Option<(zeroize::Zeroizing<String>, Instant)>,
    dialogs: DialogState,
    scroll_to_selected: bool,
    current_is_dark: Option<bool>,
    title_bar_dark_mode: Option<bool>,
    is_quitting: bool,
    pub(crate) copied_item_pulse: Option<(i64, Instant)>,
    pub(crate) paste_stack: PasteStackState,
    data_dir: std::path::PathBuf,
    script_registry: crate::script::ScriptRegistry,
}

fn initialize_starter_items(db: &Database, settings: &mut AppSettings) {
    initialize_starter_items_for_locale(db, settings, crate::i18n::active_locale());
}

fn initialize_starter_items_for_locale(
    db: &Database,
    settings: &mut AppSettings,
    locale: crate::i18n::ResolvedLocale,
) {
    let (quick_start_content, quick_start_label) = starter_quick_start(locale);
    let (shortcuts_content, shortcuts_label) = starter_keyboard_shortcuts(locale);
    let mut settings_changed = false;
    if !settings.quick_start_guide_initialized {
        match db.seed_pinned_texts_if_empty(&[
            (shortcuts_content, shortcuts_label),
            (RHAI_SCRIPT_PROMPT, RHAI_SCRIPT_PROMPT_LABEL),
            (quick_start_content, quick_start_label),
        ]) {
            Ok(_) => {
                settings.quick_start_guide_initialized = true;
                settings_changed = true;
            }
            Err(error) => {
                crate::logging::log_message(
                    "WARN",
                    &format!("Failed to initialize the starter items: {error}"),
                );
                return;
            }
        }
    }

    if !settings.rhai_script_prompt_initialized {
        match db.seed_pinned_text_if_parent_exists(
            RHAI_SCRIPT_PROMPT,
            RHAI_SCRIPT_PROMPT_LABEL,
            quick_start_label,
        ) {
            Ok(_) => {
                settings.rhai_script_prompt_initialized = true;
                settings_changed = true;
            }
            Err(error) => {
                crate::logging::log_message(
                    "WARN",
                    &format!("Failed to initialize the Rhai script prompt: {error}"),
                );
                return;
            }
        }
    }

    if !settings.keyboard_shortcuts_initialized {
        match db.seed_pinned_text_if_parent_exists(
            shortcuts_content,
            shortcuts_label,
            quick_start_label,
        ) {
            Ok(_) => {
                settings.keyboard_shortcuts_initialized = true;
                settings_changed = true;
            }
            Err(error) => {
                crate::logging::log_message(
                    "WARN",
                    &format!("Failed to initialize the keyboard shortcuts card: {error}"),
                );
                return;
            }
        }
    }

    if settings_changed {
        if let Err(error) = settings.save(db) {
            crate::logging::log_message(
                "WARN",
                &format!("Failed to save starter-item initialization state: {error}"),
            );
        }
    }
}

/// Startup configuration passed from `main` when creating [`ClipboardApp`].
pub(crate) struct StartupOptions {
    pub(crate) startup_error: Option<String>,
    pub(crate) start_hidden: bool,
}

fn build_startup_toast(
    startup_error: Option<String>,
    hotkey_available: bool,
    toggle_hotkey: &str,
) -> Option<Toast> {
    startup_error.map_or_else(
        || {
            (!hotkey_available && !toggle_hotkey.is_empty()).then(|| Toast {
                message: format!(
                    "{} {}",
                    icons::WARNING,
                    crate::i18n::fmt1(
                        &crate::i18n::current().toasts.hotkey_unavailable,
                        toggle_hotkey
                    )
                ),
                severity: ToastSeverity::Warning,
                shown_at: Instant::now(),
            })
        },
        |message| {
            Some(Toast {
                message: format!("{} {message}", icons::WARNING),
                severity: ToastSeverity::Error,
                shown_at: Instant::now(),
            })
        },
    )
}

impl ClipboardApp {
    #[allow(clippy::too_many_lines)]
    pub(crate) fn new(
        cc: &eframe::CreationContext<'_>,
        db: Database,
        key_storage_mode: crate::crypto::KeyStorageMode,
        services: AppServices,
        mut settings: AppSettings,
        data_dir: std::path::PathBuf,
        startup: StartupOptions,
    ) -> Self {
        let StartupOptions {
            startup_error,
            start_hidden,
        } = startup;
        if start_hidden {
            crate::logging::log_message("INFO", "Started hidden via --autostart");
        }
        db.apply_settings(&settings);
        crate::i18n::set_active_locale(settings.language.resolve());
        initialize_starter_items(&db, &mut settings);

        let mut startup_toast = build_startup_toast(
            startup_error,
            services.hotkey_service.is_some(),
            &settings.toggle_hotkey,
        );
        let initial_items = match db.get_recent(MAX_LOADED_HISTORY_ROWS, None) {
            Ok(items) => items,
            Err(e) => {
                eprintln!("⚠️ Failed to load clipboard history: {e}");
                startup_toast = Some(Toast {
                    message: format!(
                        "{} {}",
                        icons::WARNING,
                        crate::i18n::fmt1(
                            &crate::i18n::current().toasts.failed_load_history_detail,
                            &e
                        )
                    ),
                    severity: ToastSeverity::Error,
                    shown_at: Instant::now(),
                });
                Vec::new()
            }
        };
        let clipboard_writer = match Clipboard::new() {
            Ok(cb) => Some(cb),
            Err(e) => {
                eprintln!("⚠️ Clipboard writer unavailable: {e}");
                None
            }
        };

        let password_gen = crate::password::PasswordGeneratorState::from_preferences(
            settings.password_config.clone(),
            settings.generator_skip_history,
            settings.generator_reveal_value,
        );
        let filter_counts = FilterCounts::from_items(&initial_items);
        let filtered_indices = compute_filtered_indices(&initial_items, ContentFilter::All, "");
        let newest_stackable_item_id = initial_items
            .iter()
            .find(|i| i.kind != ItemKind::Files)
            .map(|i| i.id);
        let initial_ids: Vec<i64> = initial_items.iter().map(|i| i.id).collect();
        let mut paste_stack = PasteStackState::default();
        paste_stack.reset_to_newest(&initial_ids);
        let script_registry = crate::script::ScriptRegistry::load_from_data_dir(&data_dir);
        let (toast, pending_toast) = if start_hidden {
            (None, startup_toast.map(|t| (t.message, t.severity)))
        } else {
            (startup_toast, None)
        };
        let mut app = Self {
            db,
            key_storage_mode,
            search_query: String::new(),
            content_filter: ContentFilter::All,
            items: initial_items,
            filter_counts,
            filtered_indices,
            newest_stackable_item_id,
            code_meta_cache: HashMap::new(),
            ocr_worker: None,
            qr_worker: None,
            image_index_worker: None,
            qr_scan_results: HashMap::new(),
            workbench: WorkbenchState::default(),
            clipboard_writer,
            toast,
            pending_toast,
            last_query_cached: String::new(),
            services,
            texture_cache: ImageTextureCache::new(),
            window_state: WindowFocusState::for_startup(start_hidden),
            selected_index: 0,
            focus_search_input: !start_hidden,
            settings,
            active_view: ActiveView::History,
            password_gen,
            revealed_secrets: HashSet::new(),
            pending_clipboard_clear: None,
            dialogs: DialogState {
                db_size_bytes: db_disk_size_bytes(&data_dir),
                ..DialogState::default()
            },
            scroll_to_selected: false,
            current_is_dark: None,
            title_bar_dark_mode: None,
            is_quitting: false,
            copied_item_pulse: None,
            paste_stack,
            data_dir,
            script_registry,
        };
        app.wake_image_indexer(&cc.egui_ctx);
        app
    }

    fn is_dark(&self, ctx: &egui::Context) -> bool {
        self.settings.theme.resolve(ctx)
    }

    fn index_config(&self) -> image_index::IndexConfig {
        image_index::IndexConfig {
            version: crate::db::IMAGE_INDEX_VERSION,
            qr_enabled: self.settings.index_images_qr,
            ocr_enabled: self.settings.index_images_ocr && crate::platform::supports_image_ocr(),
            backfill_limit: if self.settings.index_all_images {
                0
            } else {
                image_index::DEFAULT_BACKFILL_LIMIT
            },
        }
    }

    /// Spawns the image indexer on first use, then publishes the current settings and
    /// requests a coalesced wake. Disabling both engines still updates the live config so
    /// a running worker stops claiming new images.
    fn wake_image_indexer(&mut self, ctx: &egui::Context) {
        let config = self.index_config();
        if self.image_index_worker.is_none() {
            if !config.qr_enabled && !config.ocr_enabled {
                return;
            }
            match image_index::ImageIndexWorker::spawn(self.db.clone(), ctx.clone()) {
                Ok(worker) => self.image_index_worker = Some(worker),
                Err(error) => {
                    crate::logging::log_message(
                        "ERROR",
                        &format!("Failed to spawn the image index worker: {error}"),
                    );
                    return;
                }
            }
        }
        let Some(worker) = &self.image_index_worker else {
            return;
        };
        worker.update_config(config);
        if !config.qr_enabled && !config.ocr_enabled {
            // Let a worker that is between batches observe the disabled configuration.
            worker.wake();
            return;
        }
        let pending = self
            .db
            .has_pending_image_index(
                config.version,
                config.qr_enabled,
                config.ocr_enabled,
                config.backfill_limit,
            )
            .unwrap_or(true);
        if pending {
            worker.wake();
        }
    }

    /// Applies completed background analysis to the loaded items without a full refresh.
    fn handle_index_results(&mut self) {
        let mut changed = false;
        while let Some(worker) = self.image_index_worker.as_ref() {
            let Some(message) = worker.try_recv() else {
                break;
            };
            if let image_index::IndexResultMsg::Updated {
                id,
                ocr_text,
                qr_payloads,
                settled_bits,
            } = message
            {
                let Some(item) = self.items.iter_mut().find(|item| item.id == id) else {
                    continue;
                };
                if settled_bits & crate::db::INDEX_STATE_OCR_SETTLED != 0 {
                    item.ocr_looks_secret = ocr_text
                        .as_deref()
                        .is_some_and(crate::secret::is_likely_secret);
                    item.ocr_text = ocr_text;
                    changed = true;
                }
                if settled_bits & crate::db::INDEX_STATE_QR_SETTLED != 0 {
                    item.qr_payloads = qr_payloads;
                    changed = true;
                }
            }
        }
        if changed && !self.search_query.trim().is_empty() {
            self.filter_counts = FilterCounts::from_items_matching(&self.items, &self.search_query);
            self.rebuild_filtered_indices();
        }
    }

    fn reindex_image(&mut self, id: i64, ctx: &egui::Context) {
        if let Err(error) = self.db.reset_image_index(id) {
            self.report_db_write_failure("queue the image for re-indexing", &error);
            return;
        }
        self.refresh_items();
        self.wake_image_indexer(ctx);
        self.show_toast(&format!(
            "{} {}",
            icons::MAGNIFYING_GLASS,
            crate::i18n::current().toasts.image_reindex_queued
        ));
    }

    fn forget_image_text(&mut self, id: i64) {
        if let Err(error) = self.db.forget_image_text(id) {
            self.report_db_write_failure("forget the extracted image text", &error);
            return;
        }
        self.qr_scan_results.remove(&id);
        self.refresh_items();
        self.show_toast(&format!(
            "{} {}",
            icons::TRASH,
            crate::i18n::current().toasts.image_text_removed
        ));
    }

    fn refresh_items(&mut self) {
        match self.db.get_recent(MAX_LOADED_HISTORY_ROWS, None) {
            Ok(items) => {
                self.items = items;
                self.newest_stackable_item_id = self
                    .items
                    .iter()
                    .find(|i| i.kind != ItemKind::Files)
                    .map(|i| i.id);
                self.filter_counts =
                    FilterCounts::from_items_matching(&self.items, &self.search_query);
                self.rebuild_filtered_indices();
                let active_ids: HashSet<i64> = self.items.iter().map(|it| it.id).collect();
                self.texture_cache.retain_active(&active_ids);
                self.code_meta_cache.retain(|id, _| active_ids.contains(id));
                self.qr_scan_results.retain(|id, _| active_ids.contains(id));
                self.dialogs.db_size_bytes = db_disk_size_bytes(&self.data_dir);
            }
            Err(error) => {
                crate::logging::log_message(
                    "ERROR",
                    &format!("Failed to load clipboard history: {error}"),
                );
                self.show_error_toast(&format!(
                    "{} {}",
                    icons::WARNING,
                    crate::i18n::current().toasts.failed_load_history
                ));
            }
        }
    }

    /// Fast-path refresh when the background monitor inserts new items: fetches only rows
    /// with `id > max_id` and prepends them in O(1) whenever no dedup/pruning removed older rows.
    /// Falls back to a full `refresh_items()` whenever the row count diverges.
    fn refresh_items_incremental(&mut self) {
        const INCREMENTAL_BATCH_CAP: usize = 64;

        let Some(max_id) = self.items.first().map(|item| item.id) else {
            self.refresh_items();
            return;
        };

        let Ok(new_items) = self.db.get_since_id(max_id, INCREMENTAL_BATCH_CAP) else {
            self.refresh_items();
            return;
        };
        if new_items.is_empty() || new_items.len() >= INCREMENTAL_BATCH_CAP {
            self.refresh_items();
            return;
        }

        let Ok(db_total) = self.db.count_items() else {
            self.refresh_items();
            return;
        };
        // `self.items` is intentionally truncated to the newest `MAX_LOADED_HISTORY_ROWS`, so
        // once the table grows past that cap the raw row count can never match. Compare the
        // expected *loaded window* instead; otherwise every clipboard copy would force a full
        // 25k-row `SQLCipher` decrypt while the app is idle or being summoned.
        let (expected_loaded, merged_loaded) =
            incremental_loaded_window(db_total, self.items.len(), new_items.len());
        if merged_loaded != expected_loaded {
            // A deduplication promotion, deletion, or storage-budget prune altered older rows.
            self.refresh_items();
            return;
        }

        self.items.splice(0..0, new_items);
        if self.items.len() > MAX_LOADED_HISTORY_ROWS {
            self.items.truncate(MAX_LOADED_HISTORY_ROWS);
        }
        self.newest_stackable_item_id = self
            .items
            .iter()
            .find(|i| i.kind != ItemKind::Files)
            .map(|i| i.id);
        self.filter_counts = FilterCounts::from_items_matching(&self.items, &self.search_query);
        self.rebuild_filtered_indices();
        self.dialogs.db_size_bytes = db_disk_size_bytes(&self.data_dir);
    }

    fn show_toast(&mut self, message: &str) {
        self.show_toast_severity(message, ToastSeverity::Success);
    }

    fn show_warning_toast(&mut self, message: &str) {
        self.show_toast_severity(message, ToastSeverity::Warning);
    }

    fn show_error_toast(&mut self, message: &str) {
        self.show_toast_severity(message, ToastSeverity::Error);
    }

    fn report_db_write_failure(&mut self, operation: &str, error: &dyn std::error::Error) {
        crate::logging::log_message("ERROR", &format!("Failed to {operation}: {error}"));
        let message = crate::i18n::current().toasts.db_write_failure(operation);
        self.show_error_toast(&format!("{} {message}", icons::WARNING));
    }

    fn persist_settings(&mut self) -> bool {
        if let Err(error) = self.settings.save(&self.db) {
            crate::logging::log_message("ERROR", &format!("Failed to save settings: {error}"));
            self.show_error_toast(&format!(
                "{} {}",
                icons::WARNING,
                crate::i18n::current().toasts.failed_save_settings
            ));
            false
        } else {
            true
        }
    }

    fn show_toast_severity(&mut self, message: &str, severity: ToastSeverity) {
        self.toast = Some(Toast {
            message: message.to_string(),
            severity,
            shown_at: Instant::now(),
        });
    }

    fn export_encrypted_backup(&mut self) {
        let timestamp = jiff::ZonedDateTime::now()
            .strftime("%Y%m%d-%H%M%S")
            .to_string();
        let file_name = format!("cipherclipboard-backup-{timestamp}.db");
        let default_dir = dirs::download_dir().unwrap_or_else(|| self.data_dir.clone());

        let dest = rfd::FileDialog::new()
            .set_directory(&default_dir)
            .set_file_name(&file_name)
            .add_filter(
                crate::i18n::current().toasts.backup_file_filter.clone(),
                &["db"],
            )
            .set_title(
                crate::i18n::current()
                    .toasts
                    .export_backup_dialog_title
                    .clone(),
            )
            .save_file();
        // Native file dialogs blur the main window; reset the focus grace window so
        // `hide_on_blur` does not immediately hide the app and swallow the feedback toast.
        self.window_state.last_show_instant = Some(Instant::now());
        let Some(dest) = dest else {
            return;
        };

        let (encryption_key, _) =
            match crate::crypto::get_or_create_encryption_key(&self.data_dir, true) {
                Ok(key) => key,
                Err(error) => {
                    crate::logging::log_message(
                        "ERROR",
                        &format!("Backup export failed to load encryption key: {error}"),
                    );
                    self.show_error_toast(&format!(
                        "{} {}",
                        icons::WARNING,
                        crate::i18n::fmt1(
                            &crate::i18n::current().toasts.backup_export_failed,
                            &error
                        )
                    ));
                    return;
                }
            };

        match self.db.export_backup(&dest, &encryption_key) {
            Ok(()) => {
                crate::logging::log_message(
                    "INFO",
                    &format!("Encrypted backup exported to {}", dest.display()),
                );
                self.show_toast(&format!(
                    "{} {}",
                    icons::CHECK,
                    crate::i18n::fmt1(
                        &crate::i18n::current().toasts.backup_exported,
                        dest.display()
                    )
                ));
            }
            Err(error) => {
                crate::logging::log_message("ERROR", &format!("Backup export failed: {error}"));
                self.show_error_toast(&format!(
                    "{} {}",
                    icons::WARNING,
                    crate::i18n::fmt1(&crate::i18n::current().toasts.backup_export_failed, &error)
                ));
            }
        }
    }

    fn stage_restore_backup(&mut self) {
        let default_dir = dirs::download_dir().unwrap_or_else(|| self.data_dir.clone());
        let path = rfd::FileDialog::new()
            .set_directory(&default_dir)
            .add_filter(
                crate::i18n::current().toasts.backup_file_filter.clone(),
                &["db"],
            )
            .set_title(
                crate::i18n::current()
                    .toasts
                    .restore_backup_dialog_title
                    .clone(),
            )
            .pick_file();
        // Reset the focus grace window after the native dialog closes so `hide_on_blur`
        // does not immediately hide the app and swallow the confirmation toast.
        self.window_state.last_show_instant = Some(Instant::now());
        let Some(path) = path else {
            return;
        };

        let (encryption_key, _) =
            match crate::crypto::get_or_create_encryption_key(&self.data_dir, true) {
                Ok(key) => key,
                Err(error) => {
                    crate::logging::log_message(
                        "ERROR",
                        &format!("Restore validation failed to load encryption key: {error}"),
                    );
                    self.show_error_toast(&format!("{} {error}", icons::WARNING));
                    return;
                }
            };

        if let Err(error) = crate::db::Database::validate_backup_file(&path, &encryption_key) {
            self.show_error_toast(&format!("{} {error}", icons::WARNING));
            return;
        }
        drop(encryption_key);

        let staged_db = self.data_dir.join("pending_restore.db");
        let marker = self.data_dir.join("pending_restore.marker");
        if let Err(e) = std::fs::copy(&path, &staged_db) {
            self.show_error_toast(&format!(
                "{} {}",
                icons::WARNING,
                crate::i18n::fmt1(&crate::i18n::current().toasts.restore_failed_stage, &e)
            ));
            return;
        }
        if crate::platform::fs_security::set_restricted_permissions(&staged_db) {
            let _ = std::fs::remove_file(&staged_db);
            self.show_error_toast(&format!(
                "{} {}",
                icons::WARNING,
                crate::i18n::current().toasts.restore_failed_permissions
            ));
            return;
        }
        if let Err(e) = std::fs::write(&marker, b"pending") {
            let _ = std::fs::remove_file(&staged_db);
            self.show_error_toast(&format!(
                "{} {}",
                icons::WARNING,
                crate::i18n::fmt1(&crate::i18n::current().toasts.restore_failed_mark, &e)
            ));
            return;
        }

        crate::logging::log_message(
            "INFO",
            &format!("Staged backup restore from {}", path.display()),
        );
        self.show_warning_toast(&format!(
            "{} {}",
            icons::WARNING,
            crate::i18n::current().toasts.restore_staged
        ));
    }

    fn keyring_explanation_copy(
        mode: crate::crypto::KeyStorageMode,
    ) -> (&'static str, &'static str, &'static str, &'static str) {
        let dlg = &crate::i18n::current().dialogs;
        match mode {
            crate::crypto::KeyStorageMode::OsKeyring => (
                icons::SHIELD_CHECK,
                &dlg.keyring_os_title,
                &dlg.keyring_os_heading,
                &dlg.keyring_os_body,
            ),
            crate::crypto::KeyStorageMode::LocalFileFallback => (
                icons::WARNING,
                &dlg.keyring_fallback_title,
                &dlg.keyring_fallback_heading,
                &dlg.keyring_fallback_body,
            ),
            crate::crypto::KeyStorageMode::LocalFileFallbackDegraded => (
                icons::WARNING,
                &dlg.keyring_degraded_title,
                &dlg.keyring_degraded_heading,
                &dlg.keyring_degraded_body,
            ),
        }
    }

    fn show_window(&mut self, ctx: &egui::Context) {
        #[cfg(debug_assertions)]
        crate::logging::log_message("INFO", "show_window called");
        self.window_state.is_visible = true;
        self.window_state.has_been_focused = false;
        self.window_state.was_inactive_since_hidden = false;
        self.window_state.last_show_instant = Some(Instant::now());
        self.selected_index = 0;
        self.dialogs.show_clear_confirm_dialog = false;
        self.scroll_to_selected = true;
        // Restore at the OS level first (important on Windows, where a minimized
        // window may otherwise stay minimized even after Visible(true)).
        crate::platform::order_front_main_window();
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        // Only refresh from SQLite if the background monitor or search query actually changed
        // since the last pass, avoiding a redundant full DB query + re-classification on summon.
        self.handle_monitor_updates(ctx);
        if let Some((msg, severity)) = self.pending_toast.take() {
            self.show_toast_severity(&msg, severity);
        }
        self.focus_search_input = true;
        ctx.request_repaint();
    }

    fn hide_window(&mut self, ctx: &egui::Context, restore_focus: bool, auto_paste: bool) {
        self.window_state.is_visible = false;
        self.window_state.has_been_focused = false;
        self.window_state.was_inactive_since_hidden = false;
        self.window_state.last_hide_instant = Some(Instant::now());
        self.dialogs.show_clear_confirm_dialog = false;
        self.revealed_secrets.clear();

        let has_live_tray = self
            .services
            .tray_service
            .as_ref()
            .is_some_and(TrayService::is_live);
        #[cfg(debug_assertions)]
        crate::logging::log_message(
            "INFO",
            &format!(
                "hide_window called (minimize_to_taskbar={}, has_live_tray={has_live_tray})",
                self.settings.minimize_to_taskbar
            ),
        );
        platform::hide_window_viewport(ctx, has_live_tray, self.settings.minimize_to_taskbar);

        let mut auto_paste = auto_paste;
        if auto_paste {
            if let Some(warning) = platform::auto_paste_blocked_warning() {
                auto_paste = false;
                self.pending_toast = Some((warning.to_string(), ToastSeverity::Warning));
            }
        }

        if restore_focus || auto_paste {
            platform::restore_focus_and_paste(
                restore_focus,
                auto_paste,
                self.settings.auto_paste_delay_ms,
            );
        }
    }

    fn schedule_secret_clipboard_clear(&mut self, secret: &str) {
        if self.settings.auto_clear_secret_secs > 0 {
            let deadline =
                Instant::now() + Duration::from_secs(self.settings.auto_clear_secret_secs);
            self.pending_clipboard_clear =
                Some((zeroize::Zeroizing::new(secret.to_string()), deadline));
        }
    }

    fn clear_pending_secret_from_clipboard(&mut self) {
        let Some((expected_secret, _)) = self.pending_clipboard_clear.take() else {
            return;
        };
        if let Some(cb) = &mut self.clipboard_writer {
            if let crate::platform::ClipboardTextRead::Text(current) =
                crate::platform::read_clipboard_text(cb)
            {
                if current == *expected_secret {
                    let _ = crate::platform::clear_clipboard(cb);
                }
            }
        }
    }

    fn handle_clipboard_auto_clear(&mut self) {
        let Some((_, deadline)) = &self.pending_clipboard_clear else {
            return;
        };
        if !clipboard_clear_is_due(Instant::now(), *deadline) {
            return;
        }
        self.clear_pending_secret_from_clipboard();
    }

    fn ensure_clipboard_writer(&mut self) -> Option<&mut Clipboard> {
        if self.clipboard_writer.is_none() {
            match Clipboard::new() {
                Ok(cb) => self.clipboard_writer = Some(cb),
                Err(e) => {
                    eprintln!("⚠️ Failed to initialize clipboard writer: {e}");
                }
            }
        }
        self.clipboard_writer.as_mut()
    }

    fn finish_copy(&mut self, ctx: &egui::Context, toast: &str, dismiss: bool) {
        self.show_toast(toast);
        if dismiss {
            self.hide_window(ctx, self.settings.restore_focus, self.settings.auto_paste);
        }
    }

    fn copy_text_to_clipboard(&mut self, content: &str, ctx: &egui::Context) {
        let msg = format!(
            "{} {}",
            icons::CHECK,
            crate::i18n::current().toasts.copied_text
        );
        let _ = self.copy_text_with_options(content, &msg, self.settings.hide_on_copy, ctx);
    }

    fn copy_text_with_options(
        &mut self,
        content: &str,
        toast: &str,
        dismiss: bool,
        ctx: &egui::Context,
    ) -> bool {
        let Some(cb) = self.ensure_clipboard_writer() else {
            self.show_warning_toast(&format!(
                "{} {}",
                icons::WARNING,
                crate::i18n::current().toasts.clipboard_unavailable
            ));
            return false;
        };
        if let Err(e) = crate::platform::write_clipboard_text(cb, content) {
            crate::logging::log_message("WARN", &format!("Failed to write text to clipboard: {e}"));
            self.show_error_toast(&format!(
                "{} {}",
                icons::WARNING,
                crate::i18n::current().toasts.failed_copy_text
            ));
            false
        } else {
            self.finish_copy(ctx, toast, dismiss);
            true
        }
    }

    pub(super) fn copy_plain_text(&mut self, text: &str, toast: &str) {
        // Avoid queuing a second, deferred egui clipboard write after the
        // platform writer publishes this text with its native owner window.
        let Some(cb) = self.ensure_clipboard_writer() else {
            self.show_warning_toast(&format!(
                "{} {}",
                icons::WARNING,
                crate::i18n::current().toasts.clipboard_unavailable
            ));
            return;
        };
        if let Err(e) = crate::platform::write_clipboard_text(cb, text) {
            crate::logging::log_message("WARN", &format!("Failed to write text to clipboard: {e}"));
            self.show_error_toast(&format!(
                "{} {}",
                icons::WARNING,
                crate::i18n::current().toasts.failed_copy_generic
            ));
        } else {
            self.show_toast(toast);
        }
    }

    fn copy_secret_to_clipboard(&mut self, secret: &str, ctx: &egui::Context) {
        let msg = if self.settings.auto_clear_secret_secs > 0 {
            format!(
                "{} {}",
                icons::LOCK,
                crate::i18n::fmt1(
                    &crate::i18n::current().toasts.copied_secret_autoclear,
                    self.settings.auto_clear_secret_secs
                )
            )
        } else {
            format!(
                "{} {}",
                icons::LOCK,
                crate::i18n::current().toasts.copied_secret
            )
        };
        let _ = self.copy_secret_with_options(secret, &msg, self.settings.hide_on_copy, ctx);
    }

    fn copy_secret_with_options(
        &mut self,
        secret: &str,
        toast: &str,
        dismiss: bool,
        ctx: &egui::Context,
    ) -> bool {
        self.db
            .skip_next_capture(crate::db::SkipCaptureTarget::Text(zeroize::Zeroizing::new(
                secret.to_string(),
            )));
        let Some(cb) = self.ensure_clipboard_writer() else {
            self.db.clear_skip_capture();
            self.show_warning_toast(&format!(
                "{} {}",
                icons::WARNING,
                crate::i18n::current().toasts.clipboard_unavailable
            ));
            return false;
        };
        if let Err(e) = crate::platform::write_clipboard_text(cb, secret) {
            self.db.clear_skip_capture();
            crate::logging::log_message(
                "WARN",
                &format!("Failed to write secret to clipboard: {e}"),
            );
            self.show_error_toast(&format!(
                "{} {}",
                icons::WARNING,
                crate::i18n::current().toasts.failed_copy_secret
            ));
            false
        } else {
            crate::platform::mark_clipboard_concealed();
            self.schedule_secret_clipboard_clear(secret);
            self.finish_copy(ctx, toast, dismiss);
            true
        }
    }

    pub(super) fn copy_transformed_to_clipboard(
        &mut self,
        content: &str,
        toast: &str,
        is_secret: bool,
        dismiss: bool,
        ctx: &egui::Context,
    ) -> bool {
        if is_secret {
            self.copy_secret_with_options(content, toast, dismiss, ctx)
        } else {
            self.copy_text_with_options(content, toast, dismiss, ctx)
        }
    }

    fn copy_generated_password(&mut self, ctx: &egui::Context, dismiss: bool) {
        let secret = self.password_gen.current_value.clone();
        if secret.is_empty() {
            return;
        }
        // Prevent the background monitor from redundantly re-capturing this copy 200ms later.
        self.db
            .skip_next_capture(crate::db::SkipCaptureTarget::Text(secret.clone()));

        let Some(cb) = self.ensure_clipboard_writer() else {
            self.db.clear_skip_capture();
            self.show_warning_toast(&format!(
                "{} {}",
                icons::WARNING,
                crate::i18n::current().toasts.clipboard_unavailable
            ));
            return;
        };
        if let Err(e) = crate::platform::write_clipboard_text(cb, secret.as_str()) {
            self.db.clear_skip_capture();
            crate::logging::log_message(
                "WARN",
                &format!("Failed to write generated password to clipboard: {e}"),
            );
            self.show_error_toast(&format!(
                "{} {}",
                icons::WARNING,
                crate::i18n::current().toasts.failed_copy_password
            ));
            return;
        }
        crate::platform::mark_clipboard_concealed();
        self.schedule_secret_clipboard_clear(&secret);
        if self.password_gen.skip_history {
            let msg = format!(
                "{} {}",
                icons::CHECK,
                crate::i18n::current().toasts.copied_password_not_saved
            );
            self.finish_copy(ctx, &msg, dismiss);
        } else if self.db.insert_secret(&secret).is_ok() {
            self.refresh_items();
            let msg = format!(
                "{} {}",
                icons::LOCK,
                crate::i18n::current().toasts.copied_password_saved
            );
            self.finish_copy(ctx, &msg, dismiss);
        } else {
            crate::logging::log_message("ERROR", "Failed to save generated password to database");
            self.show_error_toast(&crate::i18n::current().toasts.failed_save_password);
        }
    }

    fn copy_image_to_clipboard(&mut self, png_bytes: &[u8], ctx: &egui::Context) {
        match media::png_to_rgba(png_bytes) {
            Ok((width, height, rgba)) => {
                let msg = format!(
                    "{} {}",
                    icons::CHECK,
                    crate::i18n::current().toasts.copied_image
                );
                self.copy_rgba_to_clipboard_with_png(
                    width,
                    height,
                    &rgba,
                    Some(png_bytes),
                    &msg,
                    ctx,
                );
            }
            Err(e) => {
                crate::logging::log_message(
                    "WARN",
                    &format!("Failed to decode PNG image for clipboard copy: {e}"),
                );
                self.show_error_toast(&format!(
                    "{} {}",
                    icons::WARNING,
                    crate::i18n::current().toasts.failed_decode_image
                ));
            }
        }
    }

    fn copy_rgba_to_clipboard(
        &mut self,
        width: usize,
        height: usize,
        rgba: &[u8],
        toast: &str,
        ctx: &egui::Context,
    ) {
        self.copy_rgba_to_clipboard_with_png(width, height, rgba, None, toast, ctx);
    }

    fn copy_rgba_to_clipboard_with_png(
        &mut self,
        width: usize,
        height: usize,
        rgba: &[u8],
        png_bytes: Option<&[u8]>,
        toast: &str,
        ctx: &egui::Context,
    ) {
        let Some(cb) = self.ensure_clipboard_writer() else {
            self.show_warning_toast(&format!(
                "{} {}",
                icons::WARNING,
                crate::i18n::current().toasts.clipboard_unavailable
            ));
            return;
        };
        if let Err(e) = crate::platform::write_clipboard_image(cb, width, height, rgba, png_bytes) {
            crate::logging::log_message(
                "WARN",
                &format!("Failed to write image to clipboard: {e}"),
            );
            self.show_error_toast(&format!(
                "{} {}",
                icons::WARNING,
                crate::i18n::current().toasts.failed_copy_image
            ));
        } else {
            self.finish_copy(ctx, toast, self.settings.hide_on_copy);
        }
    }

    fn handle_hotkey_toggle(&mut self, ctx: &egui::Context) {
        let mut toggle_requested = false;
        while self.services.hotkey_rx.try_recv().is_ok() {
            toggle_requested = true;
        }

        if !toggle_requested {
            return;
        }

        // Debounce hotkey presses to ignore rapid OS key repeats (200ms threshold)
        if self
            .window_state
            .last_toggle_instant
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(200))
        {
            return;
        }
        self.window_state.last_toggle_instant = Some(Instant::now());

        let is_focused = ctx.input(|i| i.viewport().focused.unwrap_or(false));

        if self.window_state.is_visible && is_focused {
            // Window is already active and focused right in front of user: dismiss it.
            self.hide_window(ctx, self.settings.restore_focus, false);
        } else {
            // Window is hidden, minimized, or in the background behind other apps:
            // ALWAYS summon and focus it immediately on the first press!
            self.show_window(ctx);
        }
    }

    fn handle_escape_key(&mut self, ctx: &egui::Context) {
        if self.dialogs.recording_toggle_hotkey
            || self.dialogs.recording_paste_next_hotkey
            || self.dialogs.recording_quick_transform_hotkey
        {
            return;
        }
        if self.dialogs.shell_history_import.open || self.dialogs.ditto_import.open {
            return;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.dialogs.show_clear_confirm_dialog {
                self.dialogs.show_clear_confirm_dialog = false;
            } else if self.dialogs.editing_annotation_id.is_some() {
                self.dialogs.editing_annotation_id = None;
            } else if self.dialogs.show_new_secret_dialog {
                self.close_new_secret_dialog();
            } else if self.active_view == ActiveView::Workbench && self.workbench.find.open {
                self.workbench.close_find_replace();
            } else if self.active_view != ActiveView::History {
                self.active_view = ActiveView::History;
            } else {
                self.hide_window(ctx, self.settings.restore_focus, false);
            }
        }
    }

    /// Handles key input during hotkey recording mode for any global shortcut action.
    /// Uses raw events to reliably capture modifier+key combinations.
    fn handle_hotkey_recording(
        &mut self,
        ctx: &egui::Context,
        action: crate::hotkey::HotkeyAction,
    ) {
        ctx.input(|i| {
            for event in &i.events {
                let egui::Event::Key {
                    key,
                    physical_key,
                    pressed: true,
                    modifiers,
                    repeat: false,
                    ..
                } = event
                else {
                    continue;
                };

                if *key == egui::Key::Escape {
                    self.cancel_recording_hotkey(action);
                    return;
                }

                let active_mods = active_modifier_labels(*modifiers);
                if *key == egui::Key::Backspace && active_mods.is_empty() {
                    self.clear_hotkey(action);
                    return;
                }

                if active_mods.is_empty() {
                    self.dialogs.hotkey_recording_hint = Some(
                        crate::i18n::current()
                            .hotkeys
                            .recording_need_modifier
                            .clone(),
                    );
                    return;
                }

                if let Some(combo) = format_recorded_hotkey(*modifiers, *key, *physical_key) {
                    match action {
                        crate::hotkey::HotkeyAction::ToggleWindow => {
                            self.dialogs.pending_toggle_hotkey = combo;
                            self.apply_toggle_hotkey();
                        }
                        crate::hotkey::HotkeyAction::PasteNext => {
                            self.dialogs.pending_paste_next_hotkey = combo;
                            self.apply_paste_next_hotkey();
                        }
                        crate::hotkey::HotkeyAction::QuickTransform => {
                            self.dialogs.pending_quick_transform_hotkey = combo;
                            self.apply_quick_transform_hotkey();
                        }
                    }
                } else {
                    self.dialogs.hotkey_recording_hint = Some(
                        crate::i18n::current()
                            .hotkeys
                            .recording_unsupported_key
                            .clone(),
                    );
                }
                return;
            }
        });
    }

    fn handle_keyboard_navigation(&mut self, ctx: &egui::Context) {
        if self.handle_shortcut_recording_input(ctx) {
            return;
        }

        if self.dialogs.show_clear_confirm_dialog
            || self.dialogs.editing_annotation_id.is_some()
            || self.dialogs.show_new_secret_dialog
            || !self.window_state.is_visible
        {
            return;
        }

        if self.active_view == ActiveView::Generator {
            let wants_keyboard = ctx.egui_wants_keyboard_input();
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
                self.copy_generated_password(ctx, true);
            } else if ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::R)
                    || (!wants_keyboard && i.consume_key(egui::Modifiers::NONE, egui::Key::Space))
            }) {
                self.password_gen.regenerate();
            }
            return;
        }

        if self.active_view != ActiveView::History {
            return;
        }

        self.handle_history_navigation(ctx);
    }

    fn handle_history_navigation(&mut self, ctx: &egui::Context) {
        let filtered_indices = self.get_filtered_indices();
        if filtered_indices.is_empty() {
            self.selected_index = 0;
            return;
        }

        if self.selected_index >= filtered_indices.len() {
            self.selected_index = filtered_indices.len() - 1;
        }

        let nav = read_history_nav_input(ctx);

        if let Some(HistoryNavAction::CopyShortcutSlot(slot)) = nav.action {
            self.selected_index = slot;
            self.copy_filtered_item(&filtered_indices, slot, ctx);
            return;
        }

        self.apply_history_nav_step(nav, filtered_indices.len(), ctx);

        match nav.action {
            Some(HistoryNavAction::CopyRawSelected) => {
                self.copy_raw_filtered_item(&filtered_indices, self.selected_index, ctx);
            }
            Some(HistoryNavAction::CopySelected) => {
                self.copy_filtered_item(&filtered_indices, self.selected_index, ctx);
            }
            Some(HistoryNavAction::DeleteSelected) => {
                self.delete_filtered_item(&filtered_indices, ctx);
            }
            Some(HistoryNavAction::ToggleSecretSelected) => {
                self.toggle_secret_filtered_item(&filtered_indices, ctx);
            }
            Some(HistoryNavAction::EditAnnotationSelected) => {
                self.edit_annotation_filtered_item(&filtered_indices, ctx);
            }
            Some(HistoryNavAction::SetPasteNextMarkerSelected) => {
                if self.settings.active_paste_next_hotkey().is_some() {
                    if let Some(&item_idx) = filtered_indices.get(self.selected_index) {
                        if let Some(item) = self.items.get(item_idx) {
                            let id = item.id;
                            self.place_paste_next_marker(id);
                            ctx.request_repaint();
                        }
                    }
                }
            }
            Some(HistoryNavAction::OpenInWorkbench) => {
                if let Some(&item_idx) = filtered_indices.get(self.selected_index) {
                    if let Some(item) = self.items.get(item_idx).cloned() {
                        if item.kind == ItemKind::Files {
                            self.show_warning_toast(&format!(
                                "{} {}",
                                icons::WARNING,
                                crate::i18n::current().toasts.files_workbench_unsupported
                            ));
                        } else {
                            self.open_workbench_for_item(&item, true);
                        }
                    }
                }
            }
            Some(HistoryNavAction::NewSecret) => {
                self.open_new_secret_dialog();
            }
            Some(HistoryNavAction::CopyShortcutSlot(_)) | None => {}
        }
    }

    fn handle_shortcut_recording_input(&mut self, ctx: &egui::Context) -> bool {
        if self.dialogs.recording_toggle_hotkey {
            self.handle_hotkey_recording(ctx, crate::hotkey::HotkeyAction::ToggleWindow);
            return true;
        }
        if self.dialogs.recording_paste_next_hotkey {
            self.handle_hotkey_recording(ctx, crate::hotkey::HotkeyAction::PasteNext);
            return true;
        }
        if self.dialogs.recording_quick_transform_hotkey {
            self.handle_hotkey_recording(ctx, crate::hotkey::HotkeyAction::QuickTransform);
            return true;
        }
        false
    }

    fn apply_history_nav_step(&mut self, nav: HistoryNavInput, len: usize, ctx: &egui::Context) {
        match nav.down {
            Some(NavStep::Clamp) if self.selected_index + 1 < len => {
                self.selected_index += 1;
                self.scroll_to_selected = true;
                ctx.request_repaint();
            }
            Some(NavStep::Wrap) => {
                self.selected_index = (self.selected_index + 1) % len;
                self.scroll_to_selected = true;
                ctx.request_repaint();
            }
            _ => {}
        }

        match nav.up {
            Some(NavStep::Clamp) if self.selected_index > 0 => {
                self.selected_index -= 1;
                self.scroll_to_selected = true;
                ctx.request_repaint();
            }
            Some(NavStep::Wrap) => {
                self.selected_index = if self.selected_index > 0 {
                    self.selected_index - 1
                } else {
                    len.saturating_sub(1)
                };
                self.scroll_to_selected = true;
                ctx.request_repaint();
            }
            _ => {}
        }
    }

    pub(super) fn start_item_drag(
        &mut self,
        item_id: i64,
        pointer_pos: egui::Pos2,
        ctx: &egui::Context,
    ) {
        self.window_state.drag_dispatched_for_press = true;
        if !crate::platform::native_drag_supported() || crate::platform::is_native_drag_active() {
            return;
        }

        let Some(item) = self.items.iter().find(|it| it.id == item_id).cloned() else {
            return;
        };
        if !crate::platform::is_item_draggable(item.kind) {
            return;
        }

        let image_png = if item.kind == ItemKind::Image {
            match self.db.get_image_data(item_id) {
                Ok(Some(bytes)) => Some(bytes),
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
                        crate::i18n::fmt1(
                            &crate::i18n::current().toasts.failed_load_image_drag,
                            &error
                        )
                    ));
                    return;
                }
            }
        } else {
            None
        };

        let now = jiff::ZonedDateTime::now().datetime();
        let payload = match crate::platform::build_drag_payload(&item, image_png, now) {
            Ok(payload) => payload,
            Err(error) => {
                self.show_error_toast(&format!(
                    "{} {}",
                    icons::WARNING,
                    crate::i18n::fmt1(&crate::i18n::current().toasts.drag_unavailable, &error)
                ));
                return;
            }
        };

        self.window_state.last_drag_or_move_instant = Some(Instant::now());
        let result = crate::platform::start_native_drag(payload, pointer_pos);

        // Keep CipherClipboard visible after drop or cancel (even when `hide_on_blur` is on)
        // and request a repaint so `egui` reconciles pointer state after modal OLE drags.
        let finished_at = Instant::now();
        self.window_state.last_drag_or_move_instant = Some(finished_at);
        self.window_state.last_show_instant = Some(finished_at);
        ctx.request_repaint();

        if let Err(error) = result {
            self.show_error_toast(&format!(
                "{} {}",
                icons::WARNING,
                crate::i18n::fmt1(&crate::i18n::current().toasts.drag_failed, &error)
            ));
        }
    }

    fn copy_image_by_id(&mut self, id: i64, ctx: &egui::Context) {
        match self.db.get_image_data(id) {
            Ok(Some(png_bytes)) => self.copy_image_to_clipboard(&png_bytes, ctx),
            Ok(None) => self.show_warning_toast(&format!(
                "{} {}",
                icons::WARNING,
                crate::i18n::current().toasts.image_missing
            )),
            Err(error) => {
                self.show_error_toast(&format!(
                    "{} {}",
                    icons::WARNING,
                    crate::i18n::fmt1(&crate::i18n::current().toasts.failed_load_image, &error)
                ));
            }
        }
    }

    pub(super) fn copy_files_to_clipboard(&mut self, serialized: &str, ctx: &egui::Context) {
        let Some(urls) = crate::files::parse_file_urls(serialized) else {
            self.show_warning_toast(&format!(
                "{} {}",
                icons::WARNING,
                crate::i18n::current().toasts.files_invalid
            ));
            return;
        };

        self.db
            .skip_next_capture(crate::db::SkipCaptureTarget::Files(serialized.to_string()));
        match crate::platform::write_clipboard_files(&urls) {
            Ok(()) => {
                let msg = format!(
                    "{} {}",
                    icons::CHECK,
                    crate::files::format_copy_toast(urls.len())
                );
                self.finish_copy(ctx, &msg, self.settings.hide_on_copy);
            }
            Err(err) => {
                self.db.clear_skip_capture();
                self.show_error_toast(&format!("{} {err}", icons::WARNING));
            }
        }
    }

    fn run_image_script(&mut self, id: i64, script_filename: &str, ctx: &egui::Context) {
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
            Err(err) => {
                self.show_error_toast(&format!(
                    "{} {}",
                    icons::WARNING,
                    crate::i18n::fmt1(&crate::i18n::current().toasts.failed_load_image, &err)
                ));
                return;
            }
        };

        let result = {
            let Some(script) = self
                .script_registry
                .scripts()
                .iter()
                .find(|s| s.filename == script_filename)
            else {
                self.show_warning_toast(&format!(
                    "{} {}",
                    icons::WARNING,
                    crate::i18n::fmt1(
                        &crate::i18n::current().toasts.script_unloaded,
                        script_filename
                    )
                ));
                return;
            };
            let toast = script.toast_success();
            let name = script.name.clone();
            self.script_registry
                .execute_image_rgba(script, &png_bytes)
                .map(|rgba| (rgba, toast))
                .map_err(|err| (name, err))
        };

        match result {
            Ok(((width, height, rgba), toast)) => {
                self.copy_rgba_to_clipboard(width, height, &rgba, &toast, ctx);
            }
            Err((name, err)) => {
                self.show_warning_toast(&format!(
                    "{} {}",
                    icons::WARNING,
                    crate::i18n::fmt2(&crate::i18n::current().toasts.script_failed, &name, &err)
                ));
            }
        }
    }

    pub(super) fn open_workbench_for_item(&mut self, item: &ClipboardItem, focus_search: bool) {
        self.workbench.load_item(item, focus_search);
        self.active_view = ActiveView::Workbench;
    }

    fn start_image_ocr(&mut self, id: i64, ctx: &egui::Context) {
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
            Err(err) => {
                self.show_error_toast(&format!(
                    "{} {}",
                    icons::WARNING,
                    crate::i18n::fmt1(&crate::i18n::current().toasts.failed_load_image, &err)
                ));
                return;
            }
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

    fn start_qr_scan(&mut self, id: i64, ctx: &egui::Context) {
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

    fn handle_qr_results(&mut self) {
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

    fn handle_ocr_results(&mut self, ctx: &egui::Context) {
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

    fn copy_filtered_item(&mut self, filtered_indices: &[usize], slot: usize, ctx: &egui::Context) {
        if let Some(&item_idx) = filtered_indices.get(slot) {
            if let Some(item) = self.items.get(item_idx) {
                self.copied_item_pulse = Some((item.id, Instant::now()));
            }
            let copy_action = self.items.get(item_idx).map(|item| match item.kind {
                ItemKind::Image => ItemAction::CopyImage(item.id),
                ItemKind::Files => ItemAction::CopyFiles(item.content.clone()),
                ItemKind::Secret => ItemAction::CopySecret(item.content.clone()),
                _ => ItemAction::CopyText(item.content.clone()),
            });
            match copy_action {
                Some(ItemAction::CopyImage(id)) => self.copy_image_by_id(id, ctx),
                Some(ItemAction::CopyFiles(serialized)) => {
                    self.copy_files_to_clipboard(&serialized, ctx);
                }
                Some(ItemAction::CopySecret(secret)) => self.copy_secret_to_clipboard(&secret, ctx),
                Some(ItemAction::CopyText(text)) => self.copy_text_to_clipboard(&text, ctx),
                _ => {}
            }
        }
    }

    fn copy_raw_filtered_item(
        &mut self,
        filtered_indices: &[usize],
        slot: usize,
        ctx: &egui::Context,
    ) {
        if let Some(&item_idx) = filtered_indices.get(slot) {
            if let Some(item) = self.items.get(item_idx) {
                self.copied_item_pulse = Some((item.id, Instant::now()));
                match item.kind {
                    ItemKind::Image => self.copy_image_by_id(item.id, ctx),
                    ItemKind::Files => {
                        let serialized = item.content.clone();
                        self.copy_files_to_clipboard(&serialized, ctx);
                    }
                    _ => {
                        let raw = crate::transform::strip_source_formatting(&item.content);
                        let is_secret = item.kind == ItemKind::Secret;
                        let toast = format!(
                            "{} {}",
                            icons::CHECK,
                            crate::i18n::current().toasts.copied_raw_text
                        );
                        let dismiss = self.settings.hide_on_copy;
                        self.copy_transformed_to_clipboard(&raw, &toast, is_secret, dismiss, ctx);
                    }
                }
            }
        }
    }

    fn delete_filtered_item(&mut self, filtered_indices: &[usize], ctx: &egui::Context) {
        if let Some(&item_idx) = filtered_indices.get(self.selected_index) {
            if let Some(item) = self.items.get(item_idx) {
                let id = item.id;
                let ids_before = self.full_history_ids();
                if let Err(error) = self.db.delete(id) {
                    self.report_db_write_failure("delete entry", &error);
                    return;
                }
                // Derive the post-delete snapshot from the in-memory list instead of a second
                // full `SQLCipher` query; `refresh_items()` below reloads the authoritative rows.
                let ids_after: Vec<i64> = ids_before
                    .iter()
                    .copied()
                    .filter(|&existing| existing != id)
                    .collect();
                self.paste_stack
                    .on_entry_deleted(id, &ids_before, &ids_after);
                self.texture_cache.remove(id);
                self.refresh_items();
                let new_count = self.get_filtered_indices().len();
                if self.selected_index >= new_count && new_count > 0 {
                    self.selected_index = new_count - 1;
                }
                self.scroll_to_selected = true;
                self.show_toast(&format!(
                    "{} {}",
                    icons::TRASH,
                    crate::i18n::current().toasts.entry_deleted
                ));
                ctx.request_repaint();
            }
        }
    }

    fn toggle_secret_filtered_item(&mut self, filtered_indices: &[usize], ctx: &egui::Context) {
        if let Some(&item_idx) = filtered_indices.get(self.selected_index) {
            if let Some(item) = self.items.get(item_idx) {
                if !matches!(item.kind, ItemKind::Image | ItemKind::Files) {
                    let make_secret = item.kind != ItemKind::Secret;
                    let id = item.id;
                    self.dispatch_item_action(ItemAction::ToggleSecret(id, make_secret), ctx);
                }
            }
        }
    }

    fn edit_annotation_filtered_item(&mut self, filtered_indices: &[usize], ctx: &egui::Context) {
        if let Some(&item_idx) = filtered_indices.get(self.selected_index) {
            if let Some(item) = self.items.get(item_idx) {
                let id = item.id;
                self.dispatch_item_action(ItemAction::EditAnnotation(id), ctx);
            }
        }
    }

    fn handle_app_activation(&mut self, ctx: &egui::Context) {
        let (is_focused, outer_rect, pointer_down) = ctx.input(|i| {
            (
                i.viewport().focused.unwrap_or(false),
                i.viewport().outer_rect,
                i.pointer.any_down(),
            )
        });
        if let Some(rect) = outer_rect {
            if self
                .window_state
                .last_outer_rect
                .is_some_and(|prev| prev != rect)
            {
                self.window_state.last_drag_or_move_instant = Some(Instant::now());
            }
            self.window_state.last_outer_rect = Some(rect);
        }

        let active_state = crate::platform::is_app_active_state();
        let is_active = active_state.unwrap_or(false);
        let reopen_requested = crate::platform::take_reopen_requested();

        let in_show_grace_period = self
            .window_state
            .last_show_instant
            .is_some_and(|t| t.elapsed() < Duration::from_millis(500));

        // If an OS reopen was requested (e.g. macOS Dock click, Windows second-instance launch),
        // summon and bring to front—unless `show_window()` already ran moments ago (which itself
        // triggers macOS activation/unhide notifications).
        if reopen_requested {
            if !(self.window_state.is_visible && in_show_grace_period) {
                self.show_window(ctx);
            }
            return;
        }

        let native_drag_active = crate::platform::is_native_drag_active();
        if crate::platform::take_native_drag_ended() {
            let now = Instant::now();
            self.window_state.last_drag_or_move_instant = Some(now);
            self.window_state.last_show_instant = Some(now);
        }
        if window_state::should_clear_drag_dispatched(pointer_down, native_drag_active) {
            self.window_state.drag_dispatched_for_press = false;
        }

        if self.window_state.is_visible {
            if is_focused {
                if !in_show_grace_period {
                    self.window_state.has_been_focused = true;
                }
            } else {
                let is_minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
                let is_dragging_or_moving = pointer_down
                    || native_drag_active
                    || self
                        .window_state
                        .last_drag_or_move_instant
                        .is_some_and(|t| t.elapsed() < Duration::from_millis(350));
                let is_outside = active_state.map_or(!is_focused, |active| !active);

                if should_hide_on_blur(
                    BlurPolicy {
                        has_been_focused: self.window_state.has_been_focused,
                        hide_on_blur_setting: self.settings.hide_on_blur,
                        in_show_grace_period,
                    },
                    BlurWindowState {
                        is_minimized,
                        is_dragging_or_moving,
                        is_outside,
                    },
                ) {
                    self.hide_window(ctx, false, false);
                }
            }
        } else {
            let is_minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
            if !is_active && !is_focused {
                self.window_state.was_inactive_since_hidden = true;
            }

            let elapsed_since_hide = self.window_state.last_hide_instant.map(|t| t.elapsed());
            // Reveal window if the app regained activation/focus after being hidden and inactive.
            if should_reopen_on_focus(
                self.window_state.was_inactive_since_hidden,
                elapsed_since_hide,
                FocusActivationState {
                    is_active,
                    is_focused,
                    is_minimized,
                },
            ) {
                self.show_window(ctx);
            }
        }
    }

    fn handle_window_close_request(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) {
            if self.is_quitting {
                return;
            }
            crate::logging::log_message(
                "INFO",
                "CloseRequested intercepted; canceling close and hiding window",
            );
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hide_window(ctx, false, false);
        }
    }

    fn handle_tray_events(&mut self, ctx: &egui::Context) {
        while let Ok(action) = self.services.tray_rx.try_recv() {
            crate::logging::log_message("INFO", &format!("tray event received: {action:?}"));
            match action {
                TrayAction::Show => {
                    self.show_window(ctx);
                }
                TrayAction::OpenSettings => {
                    self.active_view = ActiveView::Settings;
                    self.show_window(ctx);
                }
                TrayAction::Quit => {
                    self.quit(ctx);
                    break;
                }
            }
        }
    }

    fn quit(&mut self, ctx: &egui::Context) {
        self.is_quitting = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn handle_quit_shortcut(&mut self, ctx: &egui::Context) {
        let quit_pressed = ctx.input(|i| {
            crate::platform::is_primary_shortcut_modifier(i.modifiers)
                && i.key_pressed(egui::Key::Q)
        });

        if quit_pressed {
            self.quit(ctx);
        }
    }

    /// Returns the ids of the currently loaded stackable history entries (newest first,
    /// `Files` excluded across all kinds).
    ///
    /// Reads the in-memory list instead of re-decrypting every row through `SQLCipher`:
    /// `self.items` is refreshed by `handle_monitor_updates` on every logic pass and is capped
    /// at the same `MAX_LOADED_HISTORY_ROWS` as the previous `get_recent` query, so this is
    /// equivalent for all paste-stack reconciliation paths without the summon-time DB spike.
    pub(super) fn full_history_ids(&self) -> Vec<i64> {
        self.items
            .iter()
            .filter(|i| i.kind != ItemKind::Files)
            .map(|i| i.id)
            .collect()
    }

    pub(super) fn reset_paste_stack_to_newest(&mut self) {
        let full_ids = self.full_history_ids();
        self.paste_stack.reset_to_newest(&full_ids);
    }

    pub(super) fn place_paste_next_marker(&mut self, id: i64) {
        let full_ids = self.full_history_ids();
        if !full_ids.contains(&id) {
            self.show_warning_toast(&format!(
                "{} {}",
                icons::WARNING,
                crate::i18n::current().toasts.paste_next_files_excluded
            ));
            return;
        }
        self.paste_stack.place_marker(id, &full_ids);
        let mode_label = match self.paste_stack.mode {
            StackMode::Lifo => "LIFO ↓",
            StackMode::Fifo => "FIFO ↑",
        };
        self.show_toast(&format!(
            "{} {}",
            icons::CHECK,
            crate::i18n::fmt1(
                &crate::i18n::current().toasts.paste_next_marker_set,
                mode_label
            )
        ));
    }

    fn handle_paste_next_events(&mut self, ctx: &egui::Context) {
        // Drain one press at a time — never coalesce Paste Next presses (§3.2).
        while self.services.paste_next_rx.try_recv().is_ok() {
            self.handle_paste_next(ctx);
        }
    }

    fn surface_background_warning(&mut self, msg: &str) {
        crate::logging::log_message("WARN", msg);
        let formatted = format!("{} {msg}", icons::WARNING);
        if self.window_state.is_visible {
            self.show_warning_toast(&formatted);
        } else {
            self.pending_toast = Some((formatted, ToastSeverity::Warning));
        }
    }

    fn resolve_quick_transform_target(&self) -> Option<ClipboardItem> {
        if self.window_state.is_visible {
            let filtered = self.get_filtered_indices();
            if let Some(item) = filtered
                .get(self.selected_index)
                .and_then(|&idx| self.items.get(idx))
                .cloned()
            {
                return Some(item);
            }
        }
        self.db
            .get_recent(1, None)
            .ok()
            .and_then(|mut rows| rows.pop())
            .or_else(|| self.items.first().cloned())
    }

    /// Runs the configured Quick Transform on `item` (bypassing `applies_to()` heuristics),
    /// returning the clipboard payload ready for auto-paste.
    ///
    /// Preserves vault confidentiality by rejecting `ItemKind::Secret` and `ItemKind::Files`.
    fn build_quick_transform_payload(
        &self,
        item: &ClipboardItem,
    ) -> Result<crate::platform::PasteNextPayload, String> {
        match item.kind {
            ItemKind::Secret => Err(crate::i18n::current().toasts.qt_secret_disabled.clone()),
            ItemKind::Files => Err(crate::i18n::current().toasts.qt_files_unsupported.clone()),
            ItemKind::Text | ItemKind::Url | ItemKind::Code | ItemKind::Color => {
                let spec = self.settings.quick_transform_text.trim();
                let transformed = if let Some(id) = spec.strip_prefix("builtin:") {
                    let Some(transform) = crate::transform::TextTransform::from_id(id) else {
                        return Err(crate::i18n::fmt1(
                            &crate::i18n::current().toasts.qt_unknown_builtin,
                            id,
                        ));
                    };
                    transform.apply(&item.content).map_err(|err| {
                        crate::i18n::fmt2(
                            &crate::i18n::current().toasts.qt_transform_failed,
                            transform.label(),
                            &err,
                        )
                    })?
                } else if let Some(filename) = spec.strip_prefix("script:") {
                    let Some(script) = self.script_registry.scripts().iter().find(|s| {
                        s.filename == filename && s.target == crate::script::ScriptTarget::Text
                    }) else {
                        return Err(crate::i18n::fmt1(
                            &crate::i18n::current().toasts.qt_script_missing,
                            filename,
                        ));
                    };
                    self.script_registry
                        .execute(script, &item.content)
                        .map_err(|err| {
                            crate::i18n::fmt2(
                                &crate::i18n::current().toasts.qt_script_failed,
                                &script.name,
                                &err,
                            )
                        })?
                } else {
                    return Err(crate::i18n::current().toasts.qt_text_not_configured.clone());
                };

                if transformed.len() > crate::monitor::MAX_TEXT_LENGTH {
                    return Err(crate::i18n::current().toasts.qt_output_too_large.clone());
                }
                Ok(crate::platform::PasteNextPayload::Text {
                    text: zeroize::Zeroizing::new(transformed),
                    conceal: false,
                })
            }
            ItemKind::Image => {
                let spec = self.settings.quick_transform_image.trim();
                let Some(filename) = spec.strip_prefix("script:") else {
                    return Err(crate::i18n::current()
                        .toasts
                        .qt_image_not_configured
                        .clone());
                };
                let Some(script) = self.script_registry.scripts().iter().find(|s| {
                    s.filename == filename && s.target == crate::script::ScriptTarget::Image
                }) else {
                    return Err(crate::i18n::fmt1(
                        &crate::i18n::current().toasts.qt_image_script_missing,
                        filename,
                    ));
                };
                let png_bytes = self
                    .db
                    .get_image_data(item.id)
                    .map_err(|err| {
                        crate::i18n::fmt1(&crate::i18n::current().toasts.failed_load_image, &err)
                    })?
                    .ok_or_else(|| crate::i18n::current().toasts.image_missing.clone())?;
                let (width, height, rgba) = self
                    .script_registry
                    .execute_image_rgba(script, &png_bytes)
                    .map_err(|err| {
                        crate::i18n::fmt2(
                            &crate::i18n::current().toasts.qt_image_script_failed,
                            &script.name,
                            &err,
                        )
                    })?;
                Ok(crate::platform::PasteNextPayload::Image {
                    width,
                    height,
                    rgba,
                })
            }
        }
    }

    fn handle_quick_transform_events(&mut self, ctx: &egui::Context) {
        let mut triggered = false;
        while self.services.quick_transform_rx.try_recv().is_ok() {
            triggered = true;
        }
        if !triggered {
            return;
        }
        self.handle_quick_transform(ctx);
    }

    fn handle_quick_transform(&mut self, ctx: &egui::Context) {
        let Some(parsed_hk) = self.settings.quick_transform_hotkey_parsed() else {
            return;
        };
        if self.settings.has_quick_transform_collision() {
            return;
        }
        let Some(item) = self.resolve_quick_transform_target() else {
            self.surface_background_warning(&crate::i18n::current().toasts.qt_skipped_empty);
            return;
        };

        let payload = match self.build_quick_transform_payload(&item) {
            Ok(payload) => payload,
            Err(reason) => {
                self.surface_background_warning(&reason);
                return;
            }
        };

        if self.window_state.is_visible {
            self.hide_window(ctx, self.settings.restore_focus, false);
        }

        crate::platform::submit_paste_next(crate::platform::PasteNextJob {
            seq: QUICK_TRANSFORM_PASTE_SEQ,
            payload,
            settle_ms: self.settings.auto_paste_delay_ms,
            release_modifiers: parsed_hk.modifiers(),
            db: self.db.clone(),
            ctx: ctx.clone(),
        });
    }

    fn build_paste_next_payload(
        &mut self,
        item: ClipboardItem,
    ) -> Option<(
        crate::platform::PasteNextPayload,
        Option<zeroize::Zeroizing<String>>,
    )> {
        match item.kind {
            ItemKind::Files => None,
            ItemKind::Image => {
                let png_bytes = match self.db.get_image_data(item.id) {
                    Ok(Some(bytes)) => bytes,
                    Ok(None) => {
                        crate::logging::log_message(
                            "WARN",
                            "Paste Next skipped: image data missing",
                        );
                        return None;
                    }
                    Err(e) => {
                        crate::logging::log_message(
                            "WARN",
                            &format!("Paste Next skipped: failed to load image ({e})"),
                        );
                        return None;
                    }
                };
                match crate::media::png_to_rgba(&png_bytes) {
                    Ok((width, height, rgba)) => Some((
                        crate::platform::PasteNextPayload::Image {
                            width,
                            height,
                            rgba,
                        },
                        None,
                    )),
                    Err(e) => {
                        crate::logging::log_message(
                            "WARN",
                            &format!("Paste Next skipped oversized/invalid image: {e}"),
                        );
                        if self.window_state.is_visible {
                            self.show_warning_toast(&format!(
                                "{} {}",
                                icons::WARNING,
                                crate::i18n::current().toasts.paste_next_skipped_image
                            ));
                        }
                        None
                    }
                }
            }
            ItemKind::Text
            | ItemKind::Url
            | ItemKind::Code
            | ItemKind::Color
            | ItemKind::Secret => {
                if item.content.len() > crate::monitor::MAX_TEXT_LENGTH {
                    crate::logging::log_message(
                        "WARN",
                        "Paste Next skipped: text entry exceeds maximum size limit",
                    );
                    if self.window_state.is_visible {
                        self.show_warning_toast(&format!(
                            "{} {}",
                            icons::WARNING,
                            crate::i18n::current().toasts.paste_next_skipped_text
                        ));
                    }
                    return None;
                }
                let conceal = item.kind == ItemKind::Secret;
                let text = zeroize::Zeroizing::new(item.content);
                let secret_to_clear = conceal.then(|| text.clone());
                Some((
                    crate::platform::PasteNextPayload::Text { text, conceal },
                    secret_to_clear,
                ))
            }
        }
    }

    pub(super) fn start_form_queue_for_item(&mut self, id: i64, ctx: &egui::Context) {
        let Some(item) = self.items.iter().find(|i| i.id == id) else {
            return;
        };
        let Some(cells) = crate::transform::extract_form_mode_cells(item) else {
            self.show_warning_toast(&format!(
                "{} {}",
                icons::WARNING,
                crate::i18n::current().toasts.form_mode_no_cells
            ));
            return;
        };
        let count = cells.len();
        self.paste_stack.start_form_queue(id, cells);
        let badge = self.settings.paste_next_hotkey_badge().to_string();
        self.show_toast(&format!(
            "{} {}",
            icons::CHECK,
            crate::i18n::fmt2(&crate::i18n::current().toasts.form_mode_ready, count, badge)
        ));
        if self.settings.hide_on_copy {
            self.hide_window(ctx, true, false);
        }
    }

    fn handle_paste_next(&mut self, ctx: &egui::Context) {
        if self.settings.has_hotkey_collision() {
            return;
        }
        let Some(parsed_hk) = self.settings.paste_next_hotkey_parsed() else {
            return;
        };

        if self.paste_stack.form_queue.is_some() {
            match self.paste_stack.take_next_form_cell() {
                FormCellStep::Submit { seq, text } => {
                    if text.len() > crate::monitor::MAX_TEXT_LENGTH {
                        crate::logging::log_message(
                            "WARN",
                            "Paste Next Form Mode skipped oversized value",
                        );
                        self.paste_stack.on_failed(seq);
                        self.paste_stack.skip_form_cell();
                        if self.window_state.is_visible {
                            self.show_warning_toast(&format!(
                                "{} {}",
                                icons::WARNING,
                                crate::i18n::current().toasts.paste_next_skipped_cell
                            ));
                        }
                        return;
                    }
                    crate::platform::submit_paste_next(crate::platform::PasteNextJob {
                        seq,
                        payload: crate::platform::PasteNextPayload::Text {
                            text: zeroize::Zeroizing::new(text),
                            conceal: false,
                        },
                        settle_ms: self.settings.auto_paste_delay_ms,
                        release_modifiers: parsed_hk.modifiers(),
                        db: self.db.clone(),
                        ctx: ctx.clone(),
                    });
                }
                FormCellStep::SkippedEmpty => {
                    ctx.request_repaint();
                }
                FormCellStep::Empty => {}
            }
            return;
        }

        let Ok(full_items) = self.db.get_recent(MAX_LOADED_HISTORY_ROWS, None) else {
            return;
        };
        let full_ids: Vec<i64> = full_items
            .iter()
            .filter(|i| i.kind != ItemKind::Files)
            .map(|i| i.id)
            .collect();
        let Some(target_id) = self.paste_stack.next_target_id(&full_ids) else {
            return;
        };
        let Some(item) = full_items.into_iter().find(|i| i.id == target_id) else {
            return;
        };

        let Some((payload, secret_to_clear)) = self.build_paste_next_payload(item) else {
            return;
        };

        let seq = self
            .paste_stack
            .record_submission(target_id, secret_to_clear);
        crate::platform::submit_paste_next(crate::platform::PasteNextJob {
            seq,
            payload,
            settle_ms: self.settings.auto_paste_delay_ms,
            release_modifiers: parsed_hk.modifiers(),
            db: self.db.clone(),
            ctx: ctx.clone(),
        });
    }

    fn handle_paste_next_outcomes(&mut self) {
        while let Some(outcome) = crate::platform::try_recv_paste_next_outcome() {
            match outcome {
                crate::platform::PasteNextOutcome::Pasted {
                    seq: QUICK_TRANSFORM_PASTE_SEQ,
                } => {
                    crate::logging::log_message("INFO", "Quick Transform pasted successfully");
                }
                crate::platform::PasteNextOutcome::Failed {
                    seq: QUICK_TRANSFORM_PASTE_SEQ,
                    reason,
                } => {
                    self.db.clear_skip_capture();
                    let msg = if reason == "Accessibility permission missing" {
                        crate::i18n::current().toasts.qt_permission_missing.clone()
                    } else if reason.contains("elevated") {
                        crate::i18n::current().toasts.qt_elevated.clone()
                    } else {
                        crate::i18n::fmt1(&crate::i18n::current().toasts.qt_failed, reason)
                    };
                    self.surface_background_warning(&msg);
                }
                crate::platform::PasteNextOutcome::Pasted { seq } => {
                    let full_ids = self.full_history_ids();
                    if let PastedReconciliation::Reconciled { secret_to_clear } =
                        self.paste_stack.on_pasted(seq, &full_ids)
                    {
                        if let Some(secret) = secret_to_clear {
                            self.schedule_secret_clipboard_clear(&secret);
                        } else {
                            self.pending_clipboard_clear = None;
                        }
                    }
                }
                crate::platform::PasteNextOutcome::Failed { seq, reason } => {
                    let _ = self.paste_stack.on_failed(seq);
                    self.db.clear_skip_capture();
                    crate::logging::log_message(
                        "WARN",
                        &format!("Paste Next failed (seq={seq}): {reason}"),
                    );
                    let msg = if reason == "Accessibility permission missing" {
                        format!(
                            "{} {}",
                            icons::WARNING,
                            crate::i18n::current().toasts.paste_next_permission_missing
                        )
                    } else if reason.contains("elevated") {
                        format!(
                            "{} {}",
                            icons::WARNING,
                            crate::i18n::current().toasts.paste_next_elevated
                        )
                    } else {
                        format!(
                            "{} {}",
                            icons::WARNING,
                            crate::i18n::fmt1(
                                &crate::i18n::current().toasts.paste_next_failed,
                                reason
                            )
                        )
                    };
                    if self.window_state.is_visible {
                        self.show_warning_toast(&msg);
                    } else {
                        self.pending_toast = Some((msg, ToastSeverity::Warning));
                    }
                }
            }
        }
    }

    fn handle_monitor_updates(&mut self, ctx: &egui::Context) {
        let mut new_items_detected = false;
        while self.services.notify_rx.try_recv().is_ok() {
            new_items_detected = true;
        }

        let query_changed = self.search_query != self.last_query_cached;
        if monitor_update_needs_refresh(new_items_detected, query_changed) {
            if new_items_detected {
                self.refresh_items_incremental();
                // Reset after the refresh so the in-memory id list already includes the newly
                // detected rows, without a full `SQLCipher` decrypt on the summon frame.
                self.reset_paste_stack_to_newest();
                self.wake_image_indexer(ctx);
            } else {
                // Search-only update: filter the in-memory items without touching SQLCipher.
                self.filter_counts =
                    FilterCounts::from_items_matching(&self.items, &self.search_query);
                self.rebuild_filtered_indices();
            }
            self.last_query_cached = self.search_query.clone();
            self.selected_index = 0;
            self.scroll_to_selected = true;
            if query_changed {
                self.dialogs.history_visible_limit = HISTORY_VISIBLE_BATCH_STEP;
            }
        }
    }

    pub(super) fn is_minimal_ui(&self) -> bool {
        self.settings.ui_mode == crate::settings::UiMode::Minimal
            && self.active_view == ActiveView::History
    }

    pub(super) fn rebuild_filtered_indices(&mut self) {
        self.filtered_indices =
            compute_filtered_indices(&self.items, self.content_filter, &self.search_query);
    }

    fn get_filtered_indices(&self) -> std::sync::Arc<[usize]> {
        std::sync::Arc::clone(&self.filtered_indices)
    }
}

/// Case-insensitive substring check that avoids allocating a lowercased haystack when
/// `query_lower` is pure ASCII (the common case for developer searches).
fn contains_case_insensitive(haystack: &str, query_lower: &str) -> bool {
    if query_lower.is_empty() {
        return true;
    }
    if query_lower.is_ascii() {
        let needle = query_lower.as_bytes();
        return haystack
            .as_bytes()
            .windows(needle.len())
            .any(|w| w.eq_ignore_ascii_case(needle));
    }
    haystack.to_lowercase().contains(query_lower)
}

/// Matches a history entry against a pre-lowercased search query while preserving
/// the `SQLCipher` privacy rules:
/// - `Secret` entries match only `label` or `notes` (never raw secret `content`).
/// - `Files` entries match only decoded file basenames, `label`, or `notes`.
fn item_matches_search_query(item: &ClipboardItem, query_lower: &str) -> bool {
    let meta_matches = item
        .label
        .as_deref()
        .is_some_and(|l| contains_case_insensitive(l, query_lower))
        || item
            .notes
            .as_deref()
            .is_some_and(|n| contains_case_insensitive(n, query_lower))
        || item
            .source_app
            .as_deref()
            .is_some_and(|s| contains_case_insensitive(s, query_lower))
        || item
            .source_app_id
            .as_deref()
            .is_some_and(|s| contains_case_insensitive(s, query_lower));
    if meta_matches {
        return true;
    }
    match item.kind {
        ItemKind::Secret => false,
        ItemKind::Files => item
            .file_refs()
            .iter()
            .any(|entry| contains_case_insensitive(&entry.display_name, query_lower)),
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

fn compute_filtered_indices(
    items: &[ClipboardItem],
    filter: ContentFilter,
    search_query: &str,
) -> std::sync::Arc<[usize]> {
    let terms_lower: Vec<String> = search_highlight::parse_search_terms(search_query)
        .into_iter()
        .map(|term| term.to_lowercase())
        .collect();
    items
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| {
            if !terms_lower
                .iter()
                .all(|term| item_matches_search_query(item, term))
            {
                return None;
            }
            let matches = match filter {
                ContentFilter::All => true,
                ContentFilter::Text => item.kind == ItemKind::Text,
                ContentFilter::Links => item.kind == ItemKind::Url,
                ContentFilter::Code => item.kind == ItemKind::Code,
                ContentFilter::Colors => {
                    item.kind == ItemKind::Color || !item.embedded_colors().is_empty()
                }
                ContentFilter::Files => item.kind == ItemKind::Files,
                ContentFilter::Pinned => item.is_pinned,
                ContentFilter::Image => item.kind == ItemKind::Image,
            };
            matches.then_some(idx)
        })
        .collect::<Vec<_>>()
        .into()
}

/// Pure dispatch decision for monitor notifications and search-query changes.
const fn monitor_update_needs_refresh(new_items_detected: bool, query_changed: bool) -> bool {
    new_items_detected || query_changed
}

/// Returns `(expected_loaded, merged_loaded)` for the incremental refresh consistency check.
///
/// `loaded` rows are intentionally truncated to the newest `MAX_LOADED_HISTORY_ROWS`, so the
/// raw table count can exceed the in-memory window. Comparing the capped window instead of the
/// raw count avoids forcing a full `SQLCipher` decrypt on every copy once a user's history grows
/// past the load cap.
fn incremental_loaded_window(db_total: usize, loaded: usize, new_count: usize) -> (usize, usize) {
    let expected_loaded = db_total.min(MAX_LOADED_HISTORY_ROWS);
    let merged_loaded = loaded
        .saturating_add(new_count)
        .min(MAX_LOADED_HISTORY_ROWS);
    (expected_loaded, merged_loaded)
}

/// Pure deadline decision for pending secret clipboard clears.
fn clipboard_clear_is_due(now: Instant, deadline: Instant) -> bool {
    now >= deadline
}

fn log_viewport_state_transitions(window_state: &WindowFocusState, ctx: &egui::Context) {
    static LAST_VIEWPORT_LOG_BITS: std::sync::atomic::AtomicU8 =
        std::sync::atomic::AtomicU8::new(u8::MAX);

    let (vp_visible, vp_minimized, vp_focused) = ctx.input(|i| {
        let vp = i.viewport();
        (vp.visible(), vp.minimized, vp.focused)
    });
    let bits = u8::from(window_state.is_visible)
        | (u8::from(vp_visible.unwrap_or(true)) << 1)
        | (u8::from(vp_minimized.unwrap_or(false)) << 2)
        | (u8::from(vp_focused.unwrap_or(false)) << 3)
        | (u8::from(window_state.was_inactive_since_hidden) << 4);

    let prev = LAST_VIEWPORT_LOG_BITS.swap(bits, std::sync::atomic::Ordering::AcqRel);
    if prev != bits {
        crate::logging::log_message(
            "INFO",
            &format!(
                "Viewport state changed: app_visible={}, vp_visible={:?}, minimized={:?}, focused={:?}, was_inactive={}",
                window_state.is_visible,
                vp_visible,
                vp_minimized,
                vp_focused,
                window_state.was_inactive_since_hidden,
            ),
        );
    }
}

impl eframe::App for ClipboardApp {
    /// On macOS, exit right after cleanup to dodge an `AppKit` Touch Bar observer crash.
    fn on_exit(&mut self) {
        if crate::platform::requires_immediate_exit_on_quit() && self.is_quitting {
            self.shutdown_and_exit();
        }
    }

    /// Runs before every `ui()` frame AND while the window is hidden (`Visible(false)`).
    /// In `eframe` 0.36+, `ui()` is skipped while the root viewport is invisible, so
    /// all wake-up, tray, hotkey, activation/reopen, monitor, and auto-clear handlers
    /// MUST live in `logic()`.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        static FIRST_LOGIC_STARTED: std::sync::atomic::AtomicBool =
            std::sync::atomic::AtomicBool::new(false);
        static FIRST_LOGIC_COMPLETED: std::sync::atomic::AtomicBool =
            std::sync::atomic::AtomicBool::new(false);

        if !FIRST_LOGIC_STARTED.swap(true, std::sync::atomic::Ordering::AcqRel) {
            crate::logging::log_message("INFO", "First ClipboardApp::logic() pass started");
        }

        self.handle_tray_events(ctx);
        self.handle_window_close_request(ctx);
        #[cfg(debug_assertions)]
        let before_hotkey_visible = self.window_state.is_visible;
        self.handle_hotkey_toggle(ctx);
        #[cfg(debug_assertions)]
        if self.window_state.is_visible != before_hotkey_visible {
            crate::logging::log_message(
                "INFO",
                &format!(
                    "Hotkey toggled visibility: {before_hotkey_visible} -> {}",
                    self.window_state.is_visible
                ),
            );
        }
        self.handle_app_activation(ctx);
        self.handle_monitor_updates(ctx);
        self.handle_paste_next_outcomes();
        self.handle_paste_next_events(ctx);
        self.handle_quick_transform_events(ctx);
        self.handle_clipboard_auto_clear();
        self.handle_ocr_results(ctx);
        self.handle_qr_results();
        self.handle_index_results();
        self.handle_ditto_import_events(ctx);
        log_viewport_state_transitions(&self.window_state, ctx);

        if let Some((_, deadline)) = &self.pending_clipboard_clear {
            ctx.request_repaint_after(deadline.saturating_duration_since(Instant::now()));
        }

        // In eframe 0.36+, background threads calling ctx.request_repaint() wake
        // invisible/minimized windows directly via UserEvent::RequestRepaint.
        // Only tick briefly after hiding until the OS finishes deactivating our app
        // so `was_inactive_since_hidden` latches; afterwards sleep at 0% idle CPU.
        if !self.window_state.is_visible && !self.window_state.was_inactive_since_hidden {
            ctx.request_repaint_after(Duration::from_millis(100));
        }

        if !FIRST_LOGIC_COMPLETED.swap(true, std::sync::atomic::Ordering::AcqRel) {
            crate::logging::log_message("INFO", "First ClipboardApp::logic() pass completed");
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        static FIRST_UI_LOGGED: std::sync::atomic::AtomicBool =
            std::sync::atomic::AtomicBool::new(false);

        if !FIRST_UI_LOGGED.swap(true, std::sync::atomic::Ordering::AcqRel) {
            crate::logging::log_message("INFO", "First ClipboardApp::ui() pass");
        }

        let ctx = ui.ctx().clone();
        let is_dark = self.is_dark(&ctx);
        if self.current_is_dark != Some(is_dark) {
            crate::theme::setup_theme(&ctx, is_dark);
            self.current_is_dark = Some(is_dark);
        }
        if self.title_bar_dark_mode != Some(is_dark) {
            crate::platform::set_title_bar_dark_mode(is_dark);
            self.title_bar_dark_mode = Some(is_dark);
        }

        self.handle_quit_shortcut(&ctx);
        self.handle_escape_key(&ctx);
        self.handle_keyboard_navigation(&ctx);

        // Show keyring explanation dialog on first run (informational)
        if !self.settings.keyring_explanation_shown && !self.dialogs.show_keyring_explanation {
            self.dialogs.show_keyring_explanation = true;
        }

        if !self.window_state.is_visible && !crate::platform::preserve_surface_on_hide() {
            return;
        }

        self.render_top_panel(ui, is_dark);
        self.render_bottom_panel(ui, is_dark);
        if self.active_view != ActiveView::Settings {
            self.dialogs.autostart_status = None;
        }
        match self.active_view {
            ActiveView::History => self.render_central_panel(ui, is_dark),
            ActiveView::Generator => self.render_generator_panel(ui, is_dark),
            ActiveView::Workbench => self.render_workbench_panel(ui, is_dark),
            ActiveView::Settings => self.render_settings_panel(ui, is_dark),
        }

        self.render_clear_confirm_modal(&ctx, is_dark);
        self.render_clear_image_index_confirm_modal(&ctx, is_dark);
        self.render_clear_source_apps_confirm_modal(&ctx, is_dark);
        self.render_keyring_explanation_modal(&ctx, is_dark);
        self.render_annotation_edit_modal(&ctx, is_dark);
        self.render_new_secret_modal(&ctx, is_dark);
        self.render_shell_history_import_modal(&ctx, is_dark);
        self.render_ditto_import_modal(&ctx, is_dark);
    }
}

impl ClipboardApp {
    /// Releases owned background resources in a deterministic, idempotent order.
    ///
    /// Both explicit shutdown and `Drop` use this path: clear any pending secret
    /// clipboard payload first, stop and join hotkey/monitor/paste workers, then
    /// remove the macOS reopen observer.
    fn shutdown_resources(&mut self) {
        self.clear_pending_secret_from_clipboard();
        self.dialogs.ditto_import.join_worker();
        if let Some(worker) = self.ocr_worker.as_mut() {
            worker.shutdown();
        }
        if let Some(worker) = self.qr_worker.as_mut() {
            worker.shutdown();
        }
        if let Some(worker) = self.image_index_worker.as_mut() {
            worker.shutdown();
        }
        self.services.shutdown();
        crate::platform::shutdown_paste_worker();
        crate::platform::teardown_reopen_observer();
    }

    /// Terminates the process right after cleanup on macOS.
    ///
    /// After the close request, winit's `NSApplication run` loop is still pumping and
    /// `AppKit`'s display cycle invalidates `_NSTouchBarFinderObservation` on the already
    /// torn-down `WinitView`, raising an uncaught `NSRangeException`. Exiting here, once
    /// our own cleanup finished, avoids that last `AppKit` flush.
    fn shutdown_and_exit(&mut self) -> ! {
        self.shutdown_resources();
        std::process::exit(0);
    }
}

impl Drop for ClipboardApp {
    fn drop(&mut self) {
        self.shutdown_resources();
    }
}

#[cfg(test)]
mod tests {
    use super::{
        clipboard_clear_is_due, incremental_loaded_window, monitor_update_needs_refresh,
        AppServices, ClipboardApp, DialogState, PasteStackState, ToastSeverity, WindowFocusState,
        MAX_LOADED_HISTORY_ROWS,
    };
    use eframe::egui;
    use std::time::{Duration, Instant};

    #[test]
    fn test_format_display_preview_strips_variation_selectors_and_truncates() {
        let raw = "⚠️ Failed to save";
        assert_eq!(
            ClipboardApp::format_display_preview(raw, 180),
            "⚠ Failed to save"
        );

        let long = "a".repeat(200);
        let truncated = ClipboardApp::format_display_preview(&long, 180);
        assert_eq!(truncated.chars().count(), 183);
        assert!(truncated.ends_with("..."));
    }

    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "This test verifies quit handling and tray restoration in a fully initialized app"
    )]
    fn test_quit_sets_is_quitting_flag() {
        let ctx = egui::Context::default();
        let (shutdown_tx, _shutdown_rx) = std::sync::mpsc::channel();
        let (_notify_tx, notify_rx) = std::sync::mpsc::channel();
        let (_hotkey_tx, hotkey_rx) = std::sync::mpsc::channel();
        let (tray_tx, tray_rx) = std::sync::mpsc::channel();
        let (ocr_tx, ocr_rx) = std::sync::mpsc::channel();
        let (qr_tx, qr_rx) = std::sync::mpsc::channel();
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("quit_test.db");
        let key = format!("{:016x}", 1_u64).repeat(4);
        let db = crate::db::Database::open(&db_path, &key).unwrap();
        let mut app = ClipboardApp {
            db,
            key_storage_mode: crate::crypto::KeyStorageMode::OsKeyring,
            search_query: String::new(),
            content_filter: super::ContentFilter::All,
            items: Vec::new(),
            filter_counts: super::FilterCounts::default(),
            filtered_indices: std::sync::Arc::from([]),
            newest_stackable_item_id: None,
            code_meta_cache: std::collections::HashMap::new(),
            ocr_worker: None,
            qr_worker: None,
            image_index_worker: None,
            qr_scan_results: std::collections::HashMap::new(),
            workbench: super::WorkbenchState::default(),
            clipboard_writer: None,
            toast: None,
            pending_toast: None,
            last_query_cached: String::new(),
            services: AppServices {
                notify_rx,
                hotkey_rx,
                paste_next_rx: crossbeam_channel::bounded(64).1,
                quick_transform_rx: std::sync::mpsc::channel().1,
                hotkey_service: None,
                tray_rx,
                tray_service: None,
                monitor_shutdown_tx: shutdown_tx,
                monitor_handle: None,
                ocr_rx,
                ocr_tx,
                qr_rx,
                qr_tx,
            },
            texture_cache: super::ImageTextureCache::new(),
            window_state: WindowFocusState {
                is_visible: true,
                ..Default::default()
            },
            selected_index: 0,
            focus_search_input: true,
            settings: crate::settings::AppSettings::default(),
            active_view: super::ActiveView::History,
            password_gen: crate::password::PasswordGeneratorState::default(),
            revealed_secrets: std::collections::HashSet::new(),
            pending_clipboard_clear: None,
            dialogs: DialogState::default(),
            scroll_to_selected: false,
            current_is_dark: None,
            title_bar_dark_mode: None,
            is_quitting: false,
            copied_item_pulse: None,
            paste_stack: PasteStackState::default(),
            data_dir: dir.path().to_path_buf(),
            script_registry: crate::script::ScriptRegistry::empty_for_tests(),
        };

        assert!(!app.is_quitting);

        // Verify TrayAction::Show restores visibility and surfaces any pending toast
        app.window_state.is_visible = false;
        app.pending_toast = Some(("Auto-paste blocked".to_string(), ToastSeverity::Warning));
        tray_tx.send(super::TrayAction::Show).unwrap();
        app.handle_tray_events(&ctx);
        assert!(app.window_state.is_visible);
        assert!(app.pending_toast.is_none());
        assert_eq!(
            app.toast.as_ref().map(|toast| toast.message.as_str()),
            Some("Auto-paste blocked")
        );
        assert_eq!(
            app.toast.as_ref().map(|toast| toast.severity),
            Some(ToastSeverity::Warning)
        );

        // Verify TrayAction::OpenSettings switches view and shows window
        app.window_state.is_visible = false;
        tray_tx.send(super::TrayAction::OpenSettings).unwrap();
        app.handle_tray_events(&ctx);
        assert!(app.window_state.is_visible);
        assert_eq!(app.active_view, super::ActiveView::Settings);

        // Verify TrayAction::Quit sets is_quitting and wins over a simultaneous Close event
        tray_tx.send(super::TrayAction::Quit).unwrap();
        let mut raw_input = egui::RawInput::default();
        raw_input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .events
            .push(egui::ViewportEvent::Close);
        let logic_output = ctx.run_logic(&raw_input, |logic_ctx| {
            app.handle_tray_events(logic_ctx);
            app.handle_window_close_request(logic_ctx);
        });
        assert!(app.is_quitting);
        let root_cmds = logic_output
            .viewport_commands
            .get(&egui::ViewportId::ROOT)
            .map_or(&[][..], Vec::as_slice);
        assert!(root_cmds.contains(&egui::ViewportCommand::Close));
        assert!(!root_cmds.contains(&egui::ViewportCommand::CancelClose));
    }

    #[test]
    fn test_keyring_explanation_copy_matches_storage_mode() {
        let (os_icon, os_title, os_heading, os_body) =
            ClipboardApp::keyring_explanation_copy(crate::crypto::KeyStorageMode::OsKeyring);
        assert_eq!(os_title, "Secure Key Storage");
        assert!(os_heading.contains("OS keyring"));
        assert!(os_body.contains("credential store"));

        let (fallback_icon, fallback_title, fallback_heading, fallback_body) =
            ClipboardApp::keyring_explanation_copy(
                crate::crypto::KeyStorageMode::LocalFileFallback,
            );
        assert_eq!(fallback_title, "Local Key File Fallback");
        assert!(fallback_heading.contains("local key file"));
        assert!(fallback_body.contains(".encryption_key"));
        assert_ne!(os_icon, fallback_icon);

        let (_degraded_icon, degraded_title, degraded_heading, degraded_body) =
            ClipboardApp::keyring_explanation_copy(
                crate::crypto::KeyStorageMode::LocalFileFallbackDegraded,
            );
        assert_eq!(degraded_title, "Local Key File Permissions Warning");
        assert!(degraded_heading.contains("permissions could not be restricted"));
        assert!(degraded_body.contains("icacls"));
        assert_ne!(fallback_title, degraded_title);
    }

    #[test]
    fn test_copy_plain_text_sets_toast() {
        let (shutdown_tx, _shutdown_rx) = std::sync::mpsc::channel();
        let (_notify_tx, notify_rx) = std::sync::mpsc::channel();
        let (_hotkey_tx, hotkey_rx) = std::sync::mpsc::channel();
        let (_tray_tx, tray_rx) = std::sync::mpsc::channel();
        let (ocr_tx, ocr_rx) = std::sync::mpsc::channel();
        let (qr_tx, qr_rx) = std::sync::mpsc::channel();
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("copy_test.db");
        let key = format!("{:016x}", 1_u64).repeat(4);
        let db = crate::db::Database::open(&db_path, &key).unwrap();
        let mut app = ClipboardApp {
            db,
            key_storage_mode: crate::crypto::KeyStorageMode::OsKeyring,
            search_query: String::new(),
            content_filter: super::ContentFilter::All,
            items: Vec::new(),
            filter_counts: super::FilterCounts::default(),
            filtered_indices: std::sync::Arc::from([]),
            newest_stackable_item_id: None,
            code_meta_cache: std::collections::HashMap::new(),
            ocr_worker: None,
            qr_worker: None,
            image_index_worker: None,
            qr_scan_results: std::collections::HashMap::new(),
            workbench: super::WorkbenchState::default(),
            clipboard_writer: None,
            toast: None,
            pending_toast: None,
            last_query_cached: String::new(),
            services: AppServices {
                notify_rx,
                hotkey_rx,
                paste_next_rx: crossbeam_channel::bounded(64).1,
                quick_transform_rx: std::sync::mpsc::channel().1,
                hotkey_service: None,
                tray_rx,
                tray_service: None,
                monitor_shutdown_tx: shutdown_tx,
                monitor_handle: None,
                ocr_rx,
                ocr_tx,
                qr_rx,
                qr_tx,
            },
            texture_cache: super::ImageTextureCache::new(),
            window_state: WindowFocusState {
                is_visible: true,
                ..Default::default()
            },
            selected_index: 0,
            focus_search_input: true,
            settings: crate::settings::AppSettings::default(),
            active_view: super::ActiveView::Settings,
            password_gen: crate::password::PasswordGeneratorState::default(),
            revealed_secrets: std::collections::HashSet::new(),
            pending_clipboard_clear: None,
            dialogs: DialogState::default(),
            scroll_to_selected: false,
            current_is_dark: None,
            title_bar_dark_mode: None,
            is_quitting: false,
            copied_item_pulse: None,
            paste_stack: PasteStackState::default(),
            data_dir: dir.path().to_path_buf(),
            script_registry: crate::script::ScriptRegistry::empty_for_tests(),
        };

        app.copy_plain_text("test_log_path", "Copied test toast");
        assert!(app.toast.is_some());
    }

    pub(super) fn test_app_with_channels(
    ) -> (ClipboardApp, std::sync::mpsc::Sender<()>, tempfile::TempDir) {
        let (shutdown_tx, _shutdown_rx) = std::sync::mpsc::channel();
        let (notify_tx, notify_rx) = std::sync::mpsc::channel();
        let (_hotkey_tx, hotkey_rx) = std::sync::mpsc::channel();
        let (_tray_tx, tray_rx) = std::sync::mpsc::channel();
        let (ocr_tx, ocr_rx) = std::sync::mpsc::channel();
        let (qr_tx, qr_rx) = std::sync::mpsc::channel();
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("contract_test.db");
        let key = format!("{:016x}", 3_u64).repeat(4);
        let db = crate::db::Database::open(&db_path, &key).unwrap();

        let app = ClipboardApp {
            db,
            key_storage_mode: crate::crypto::KeyStorageMode::OsKeyring,
            search_query: String::new(),
            content_filter: super::ContentFilter::All,
            items: Vec::new(),
            filter_counts: super::FilterCounts::default(),
            filtered_indices: std::sync::Arc::from([]),
            newest_stackable_item_id: None,
            code_meta_cache: std::collections::HashMap::new(),
            ocr_worker: None,
            qr_worker: None,
            image_index_worker: None,
            qr_scan_results: std::collections::HashMap::new(),
            workbench: super::WorkbenchState::default(),
            clipboard_writer: None,
            toast: None,
            pending_toast: None,
            last_query_cached: String::new(),
            services: AppServices {
                notify_rx,
                hotkey_rx,
                paste_next_rx: crossbeam_channel::bounded(64).1,
                quick_transform_rx: std::sync::mpsc::channel().1,
                hotkey_service: None,
                tray_rx,
                tray_service: None,
                monitor_shutdown_tx: shutdown_tx,
                monitor_handle: None,
                ocr_rx,
                ocr_tx,
                qr_rx,
                qr_tx,
            },
            texture_cache: super::ImageTextureCache::new(),
            window_state: WindowFocusState {
                is_visible: true,
                ..Default::default()
            },
            selected_index: 0,
            focus_search_input: true,
            settings: crate::settings::AppSettings::default(),
            active_view: super::ActiveView::History,
            password_gen: crate::password::PasswordGeneratorState::default(),
            revealed_secrets: std::collections::HashSet::new(),
            pending_clipboard_clear: None,
            dialogs: DialogState::default(),
            scroll_to_selected: false,
            current_is_dark: None,
            title_bar_dark_mode: None,
            is_quitting: false,
            copied_item_pulse: None,
            paste_stack: PasteStackState::default(),
            data_dir: dir.path().to_path_buf(),
            script_registry: crate::script::ScriptRegistry::empty_for_tests(),
        };

        (app, notify_tx, dir)
    }

    #[test]
    fn test_monitor_update_needs_refresh_helper() {
        assert!(!monitor_update_needs_refresh(false, false));
        assert!(monitor_update_needs_refresh(true, false));
        assert!(monitor_update_needs_refresh(false, true));
        assert!(monitor_update_needs_refresh(true, true));
    }

    #[test]
    fn test_incremental_loaded_window_accounts_for_row_cap() {
        // Below the cap the raw row count must match the merged in-memory list exactly, so a
        // deletion/dedup still triggers the full-refresh fallback.
        assert_eq!(incremental_loaded_window(10, 9, 1), (10, 10));
        assert_eq!(incremental_loaded_window(10, 9, 2), (10, 11));

        // At/above the cap the window stays full instead of forcing a full decrypt per copy.
        assert_eq!(
            incremental_loaded_window(MAX_LOADED_HISTORY_ROWS, MAX_LOADED_HISTORY_ROWS - 1, 1),
            (MAX_LOADED_HISTORY_ROWS, MAX_LOADED_HISTORY_ROWS)
        );
        assert_eq!(
            incremental_loaded_window(MAX_LOADED_HISTORY_ROWS + 5, MAX_LOADED_HISTORY_ROWS, 1),
            (MAX_LOADED_HISTORY_ROWS, MAX_LOADED_HISTORY_ROWS)
        );
    }

    #[test]
    fn test_clipboard_clear_is_due_helper() {
        let now = Instant::now();
        assert!(!clipboard_clear_is_due(now, now + Duration::from_secs(1)));
        assert!(clipboard_clear_is_due(now + Duration::from_secs(1), now));
        assert!(clipboard_clear_is_due(now, now));
    }

    #[test]
    fn test_handle_monitor_updates_dispatches_on_notification_and_query_change() {
        let (mut app, notify_tx, _dir) = test_app_with_channels();

        app.selected_index = 3;
        notify_tx.send(()).unwrap();
        app.handle_monitor_updates(&egui::Context::default());
        assert_eq!(app.selected_index, 0);
        assert!(app.scroll_to_selected);
        assert_eq!(app.last_query_cached, String::new());

        // With no new signal, handler state is left untouched.
        app.selected_index = 4;
        app.scroll_to_selected = false;
        app.handle_monitor_updates(&egui::Context::default());
        assert_eq!(app.selected_index, 4);
        assert!(!app.scroll_to_selected);

        app.search_query = "changed".to_string();
        app.handle_monitor_updates(&egui::Context::default());
        assert_eq!(app.selected_index, 0);
        assert!(app.scroll_to_selected);
        assert_eq!(app.last_query_cached, "changed");
    }

    #[test]
    fn test_handle_clipboard_auto_clear_dispatches_only_at_deadline() {
        let (mut app, _notify_tx, _dir) = test_app_with_channels();
        let secret = format!("{:016x}", 7_u64).repeat(4);

        app.pending_clipboard_clear = Some((
            zeroize::Zeroizing::new(secret.clone()),
            Instant::now() + Duration::from_secs(60),
        ));
        app.handle_clipboard_auto_clear();
        assert!(app.pending_clipboard_clear.is_some());

        app.pending_clipboard_clear = Some((
            zeroize::Zeroizing::new(secret),
            Instant::now().checked_sub(Duration::from_secs(1)).unwrap(),
        ));
        app.handle_clipboard_auto_clear();
        assert!(app.pending_clipboard_clear.is_none());
    }

    #[test]
    fn test_handle_tray_events_processes_queued_actions_sequentially() {
        let ctx = egui::Context::default();
        let (shutdown_tx, _shutdown_rx) = std::sync::mpsc::channel();
        let (_notify_tx, notify_rx) = std::sync::mpsc::channel();
        let (_hotkey_tx, hotkey_rx) = std::sync::mpsc::channel();
        let (tray_tx, tray_rx) = std::sync::mpsc::channel();
        let (ocr_tx, ocr_rx) = std::sync::mpsc::channel();
        let (qr_tx, qr_rx) = std::sync::mpsc::channel();
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("tray_seq_test.db");
        let key = format!("{:016x}", 1_u64).repeat(4);
        let db = crate::db::Database::open(&db_path, &key).unwrap();
        let mut app = ClipboardApp {
            db,
            key_storage_mode: crate::crypto::KeyStorageMode::OsKeyring,
            search_query: String::new(),
            content_filter: super::ContentFilter::All,
            items: Vec::new(),
            filter_counts: super::FilterCounts::default(),
            filtered_indices: std::sync::Arc::from([]),
            newest_stackable_item_id: None,
            code_meta_cache: std::collections::HashMap::new(),
            ocr_worker: None,
            qr_worker: None,
            image_index_worker: None,
            qr_scan_results: std::collections::HashMap::new(),
            workbench: super::WorkbenchState::default(),
            clipboard_writer: None,
            toast: None,
            pending_toast: None,
            last_query_cached: String::new(),
            services: AppServices {
                notify_rx,
                hotkey_rx,
                paste_next_rx: crossbeam_channel::bounded(64).1,
                quick_transform_rx: std::sync::mpsc::channel().1,
                hotkey_service: None,
                tray_rx,
                tray_service: None,
                monitor_shutdown_tx: shutdown_tx,
                monitor_handle: None,
                ocr_rx,
                ocr_tx,
                qr_rx,
                qr_tx,
            },
            texture_cache: super::ImageTextureCache::new(),
            window_state: WindowFocusState {
                is_visible: false,
                ..WindowFocusState::default()
            },
            selected_index: 0,
            focus_search_input: false,
            settings: crate::settings::AppSettings::default(),
            active_view: super::ActiveView::History,
            password_gen: crate::password::PasswordGeneratorState::default(),
            revealed_secrets: std::collections::HashSet::new(),
            pending_clipboard_clear: None,
            dialogs: super::DialogState::default(),
            scroll_to_selected: false,
            current_is_dark: None,
            title_bar_dark_mode: None,
            is_quitting: false,
            copied_item_pulse: None,
            paste_stack: PasteStackState::default(),
            data_dir: dir.path().to_path_buf(),
            script_registry: crate::script::ScriptRegistry::empty_for_tests(),
        };

        // Enqueue OpenSettings followed by Show: both must execute so OpenSettings is not dropped.
        tray_tx.send(crate::tray::TrayAction::OpenSettings).unwrap();
        tray_tx.send(crate::tray::TrayAction::Show).unwrap();
        app.handle_tray_events(&ctx);
        assert!(app.window_state.is_visible);
        assert!(matches!(app.active_view, super::ActiveView::Settings));
        assert!(!app.is_quitting);

        // Enqueue Quit followed by Show: Quit stops draining and exits cleanly.
        app.window_state.is_visible = false;
        tray_tx.send(crate::tray::TrayAction::Quit).unwrap();
        tray_tx.send(crate::tray::TrayAction::Show).unwrap();
        app.handle_tray_events(&ctx);
        assert!(app.is_quitting);
        assert!(!app.window_state.is_visible);
    }

    #[test]
    fn test_in_memory_search_respects_secret_and_files_privacy() {
        let (mut app, _notify_tx, _dir) = test_app_with_channels();
        let text_id = app.db.insert("Deploy résumé to prod").unwrap().unwrap();
        let secret_id = app
            .db
            .insert_manual_secret(
                "super-hidden-token-999",
                Some("Prod API"),
                Some("rotates monthly"),
                false,
            )
            .unwrap();
        let payload =
            crate::files::serialize_file_urls(&["file:///Users/alice/Private/report.pdf".into()])
                .unwrap();
        let files_id = app.db.insert_files(&payload).unwrap().unwrap();
        app.refresh_items();

        // Secret content must NEVER be searchable
        app.search_query = "super-hidden-token".to_string();
        app.handle_monitor_updates(&egui::Context::default());
        assert!(app.filtered_indices.is_empty());

        // Secret label/notes ARE searchable (ASCII case-insensitive)
        app.search_query = "prod api".to_string();
        app.handle_monitor_updates(&egui::Context::default());
        assert_eq!(app.filtered_indices.len(), 1);
        assert_eq!(app.items[app.filtered_indices[0]].id, secret_id);

        // Files match display_name, not hidden parent path segments
        app.search_query = "report.pdf".to_string();
        app.handle_monitor_updates(&egui::Context::default());
        assert_eq!(app.filtered_indices.len(), 1);
        assert_eq!(app.items[app.filtered_indices[0]].id, files_id);

        app.search_query = "Private".to_string();
        app.handle_monitor_updates(&egui::Context::default());
        assert!(app.filtered_indices.is_empty());

        // Non-ASCII Unicode case-insensitive search works
        app.search_query = "RÉSUMÉ".to_string();
        app.handle_monitor_updates(&egui::Context::default());
        assert_eq!(app.filtered_indices.len(), 1);
        assert_eq!(app.items[app.filtered_indices[0]].id, text_id);
    }

    #[test]
    fn test_in_memory_search_matches_derived_image_text() {
        use crate::db::{IMAGE_INDEX_VERSION, INDEX_STATE_OCR_SETTLED, INDEX_STATE_QR_SETTLED};

        let (mut app, _notify_tx, _dir) = test_app_with_channels();
        let image_id = app
            .db
            .insert_image(4, 4, &[0x89, b'P', b'N', b'G', 7])
            .unwrap()
            .unwrap();
        app.db
            .set_image_index(
                image_id,
                Some("Quarterly invoice 42"),
                &["https://example.com/ticket/7".to_string()],
                INDEX_STATE_QR_SETTLED | INDEX_STATE_OCR_SETTLED,
                IMAGE_INDEX_VERSION,
            )
            .unwrap();
        app.refresh_items();

        app.search_query = "quarterly invoice".to_string();
        app.handle_monitor_updates(&egui::Context::default());
        assert_eq!(app.filtered_indices.len(), 1);
        assert_eq!(app.items[app.filtered_indices[0]].id, image_id);

        app.search_query = "ticket/7".to_string();
        app.handle_monitor_updates(&egui::Context::default());
        assert_eq!(app.filtered_indices.len(), 1);
        assert_eq!(app.items[app.filtered_indices[0]].id, image_id);

        app.search_query = "not in the image".to_string();
        app.handle_monitor_updates(&egui::Context::default());
        assert!(app.filtered_indices.is_empty());
    }

    #[test]
    fn test_handle_index_results_ignores_stale_deleted_row() {
        use super::image_index::{ImageIndexWorker, IndexResultMsg};
        use crate::db::{INDEX_STATE_OCR_SETTLED, INDEX_STATE_QR_SETTLED};

        let (mut app, _notify_tx, _dir) = test_app_with_channels();
        let kept_id = app
            .db
            .insert_image(4, 4, &[0x89, b'P', b'N', b'G', 1])
            .unwrap()
            .unwrap();
        let deleted_id = app
            .db
            .insert_image(4, 4, &[0x89, b'P', b'N', b'G', 2])
            .unwrap()
            .unwrap();
        app.db.delete(deleted_id).unwrap();
        app.refresh_items();
        assert_eq!(app.items.len(), 1);
        assert_eq!(app.items[0].id, kept_id);

        let (result_tx, result_rx) = std::sync::mpsc::channel();
        app.image_index_worker = Some(ImageIndexWorker::from_result_rx_for_test(result_rx));

        app.search_query = "invoice".to_string();
        app.handle_monitor_updates(&egui::Context::default());
        assert!(app.filtered_indices.is_empty());

        // Stale result for a deleted/absent row must be a no-op (no panic, no resurrection).
        result_tx
            .send(IndexResultMsg::Updated {
                id: deleted_id,
                ocr_text: Some("invoice ghost".to_string()),
                qr_payloads: vec!["https://ghost.example".to_string()],
                settled_bits: INDEX_STATE_OCR_SETTLED | INDEX_STATE_QR_SETTLED,
            })
            .unwrap();
        app.handle_index_results();

        assert_eq!(app.items.len(), 1);
        assert_eq!(app.items[0].id, kept_id);
        assert_eq!(app.items[0].ocr_text, None);
        assert_eq!(app.items[0].qr_payloads, Vec::<String>::new());
        assert!(app.filtered_indices.is_empty());

        // Live result for an existing row still updates in place and refreshes active search.
        result_tx
            .send(IndexResultMsg::Updated {
                id: kept_id,
                ocr_text: Some("invoice 99".to_string()),
                qr_payloads: Vec::new(),
                settled_bits: INDEX_STATE_OCR_SETTLED,
            })
            .unwrap();
        app.handle_index_results();

        assert_eq!(app.items[0].ocr_text.as_deref(), Some("invoice 99"));
        assert_eq!(app.filtered_indices.as_ref(), &[0]);
    }

    #[test]
    fn test_handle_qr_results_caps_payloads_and_refreshes_search() {
        let (mut app, _notify_tx, _dir) = test_app_with_channels();
        let image_id = app
            .db
            .insert_image(4, 4, &[0x89, b'P', b'N', b'G', 9])
            .unwrap()
            .unwrap();
        app.refresh_items();
        app.search_query = "ticket".to_string();
        app.handle_monitor_updates(&egui::Context::default());
        assert!(app.filtered_indices.is_empty());

        app.qr_scan_results
            .insert(image_id, super::QrScanStatus::Scanning);
        app.services
            .qr_tx
            .send((
                image_id,
                Ok(vec![
                    "  https://example.com/ticket  ".to_string(),
                    "https://example.com/ticket".to_string(),
                    "y".repeat(8192),
                ]),
            ))
            .unwrap();
        app.handle_qr_results();

        assert_eq!(
            app.items[0].qr_payloads,
            vec!["https://example.com/ticket".to_string()]
        );
        assert_eq!(app.filtered_indices.as_ref(), &[0]);
        let persisted = app.db.get_item(image_id).unwrap().unwrap();
        assert_eq!(
            persisted.qr_payloads,
            vec!["https://example.com/ticket".to_string()]
        );
    }

    #[test]
    fn test_refresh_items_incremental_prepends_and_falls_back_on_dedup() {
        let (mut app, notify_tx, _dir) = test_app_with_channels();
        let id1 = app.db.insert("first entry").unwrap().unwrap();
        app.refresh_items();
        assert_eq!(app.items.len(), 1);
        assert_eq!(app.items[0].id, id1);

        // New unique insert: incremental path prepends without losing existing entry
        let id2 = app.db.insert("second entry").unwrap().unwrap();
        notify_tx.send(()).unwrap();
        app.handle_monitor_updates(&egui::Context::default());
        assert_eq!(app.items.len(), 2);
        assert_eq!(app.items[0].id, id2);
        assert_eq!(app.items[1].id, id1);
        assert_eq!(app.newest_stackable_item_id, Some(id2));

        // Duplicate insert promotes "first entry" (DB deletes old row, inserts new id3):
        // incremental count check detects divergence and falls back to full refresh cleanly.
        let id3 = app.db.insert("first entry").unwrap().unwrap();
        notify_tx.send(()).unwrap();
        app.handle_monitor_updates(&egui::Context::default());
        assert_eq!(app.items.len(), 2);
        assert_eq!(app.items[0].id, id3);
        assert_eq!(app.items[1].id, id2);
        assert_eq!(app.newest_stackable_item_id, Some(id3));
    }

    #[test]
    fn test_quick_transform_payload_respects_entry_types_and_bypasses_applies_to() {
        let (app, _notify_tx, _dir) = test_app_with_channels();

        // 1. Default text transform (Prepare Code for AI) runs even on short plain text
        //    where applies_to() might not auto-suggest it.
        let plain_id = app.db.insert("let x = 1;").unwrap().unwrap();
        let plain_item = app.db.get_item(plain_id).unwrap().unwrap();
        let payload = app.build_quick_transform_payload(&plain_item).unwrap();
        match payload {
            crate::platform::PasteNextPayload::Text { text, conceal } => {
                assert!(!conceal);
                assert!(text.contains("let x = 1;"));
                assert!(text.starts_with("```"));
            }
            crate::platform::PasteNextPayload::Image { .. } => panic!("expected text payload"),
        }

        // 2. Masked secret entries must be rejected to preserve vault confidentiality.
        let secret_id = app.db.insert("ghp_1234567890abcdef").unwrap().unwrap();
        app.db.set_item_secret(secret_id, true).unwrap();
        let secret_item = app.db.get_item(secret_id).unwrap().unwrap();
        let err = app
            .build_quick_transform_payload(&secret_item)
            .err()
            .expect("secret entry should be rejected");
        assert!(err.contains("secret"));

        // 3. File reference entries are rejected cleanly.
        let files_item = crate::db::ClipboardItem {
            id: 999,
            kind: crate::db::ItemKind::Files,
            content: "[]".to_string(),
            width: None,
            height: None,
            created_at: String::new(),
            embedded_colors: Vec::new(),
            file_refs: Vec::new(),
            label: None,
            notes: None,
            is_pinned: false,
            is_excel: false,
            ocr_text: None,
            ocr_looks_secret: false,
            qr_payloads: Vec::new(),
            source_app: None,
            source_app_id: None,
        };
        assert!(app.build_quick_transform_payload(&files_item).is_err());

        // 4. Image entry with no image script configured returns a clear guidance error.
        let image_item = crate::db::ClipboardItem {
            kind: crate::db::ItemKind::Image,
            ..files_item
        };
        let img_err = app
            .build_quick_transform_payload(&image_item)
            .err()
            .expect("unconfigured image transform should error");
        assert!(img_err.contains("No Quick Transform image script"));
    }

    #[test]
    fn test_quick_transform_target_uses_selected_when_open_and_latest_when_hidden() {
        let (mut app, _notify_tx, _dir) = test_app_with_channels();
        let older_id = app.db.insert("older text").unwrap().unwrap();
        let newer_id = app.db.insert("newer text").unwrap().unwrap();
        app.refresh_items();

        // Visible window with second card selected -> targets selected card (older_id).
        app.window_state.is_visible = true;
        app.selected_index = 1;
        assert_eq!(
            app.resolve_quick_transform_target().map(|i| i.id),
            Some(older_id)
        );

        // Hidden window -> targets latest entry (newer_id) regardless of selected_index.
        app.window_state.is_visible = false;
        assert_eq!(
            app.resolve_quick_transform_target().map(|i| i.id),
            Some(newer_id)
        );
    }

    #[test]
    fn test_multi_term_and_search_with_quoted_phrases_and_secret_privacy() {
        let (mut app, _notify_tx, _dir) = test_app_with_channels();
        let chrome = crate::platform::SourceApp {
            name: "Google Chrome".to_string(),
            id: "com.google.Chrome".to_string(),
        };
        let safari = crate::platform::SourceApp {
            name: "Safari".to_string(),
            id: "com.apple.Safari".to_string(),
        };
        let id1 = app
            .db
            .insert_with_excel_source("Invoice #42 total due", false, Some(&chrome))
            .unwrap()
            .unwrap();
        let _id2 = app
            .db
            .insert_with_excel_source("Invoice #99 paid", false, Some(&safari))
            .unwrap()
            .unwrap();
        let secret_id = app.db.insert("ghp_secret_invoice_token").unwrap().unwrap();
        app.db.set_item_secret(secret_id, true).unwrap();
        app.db
            .set_item_annotation(secret_id, Some("Chrome token"), None)
            .unwrap();
        app.refresh_items();

        // Cross-field AND search: matches source_app ("Chrome") + content ("invoice").
        // Must NOT match the secret entry even though its label has "Chrome" and its raw secret has "invoice".
        app.search_query = "chrome invoice".to_string();
        app.rebuild_filtered_indices();
        let matched_ids: Vec<i64> = app
            .filtered_indices
            .iter()
            .map(|&idx| app.items[idx].id)
            .collect();
        assert_eq!(matched_ids, vec![id1]);

        // Quoted phrase requires exact contiguous substring.
        app.search_query = r#""total due""#.to_string();
        app.rebuild_filtered_indices();
        assert_eq!(app.filtered_indices.len(), 1);
        assert_eq!(app.items[app.filtered_indices[0]].id, id1);

        app.search_query = r#""due total""#.to_string();
        app.rebuild_filtered_indices();
        assert!(app.filtered_indices.is_empty());
    }

    #[test]
    fn test_initialize_starter_items_for_locale_seeds_french_cards() {
        let dir = tempfile::tempdir().unwrap();
        let db = super::Database::open(&dir.path().join("test.db"), "test-key").unwrap();
        let mut settings = super::AppSettings::default();
        super::initialize_starter_items_for_locale(
            &db,
            &mut settings,
            crate::i18n::ResolvedLocale::Fr,
        );

        assert!(settings.quick_start_guide_initialized);
        assert!(settings.keyboard_shortcuts_initialized);
        assert!(settings.rhai_script_prompt_initialized);

        let items = db.get_recent(20, None).unwrap();
        let labels: Vec<&str> = items.iter().filter_map(|i| i.label.as_deref()).collect();
        assert!(labels.contains(&super::QUICK_START_GUIDE_LABEL_FR));
        assert!(labels.contains(&super::KEYBOARD_SHORTCUTS_LABEL_FR));
        assert!(labels.contains(&super::RHAI_SCRIPT_PROMPT_LABEL));
    }
}
