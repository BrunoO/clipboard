#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod code;
mod color;
mod crypto;
mod db;
mod ditto_import;
mod files;
mod hotkey;
mod i18n;
mod icons;
mod image_transform;
mod instance;
mod logging;
mod media;
mod monitor;
mod num_stats;
mod password;
mod platform;
mod script;
mod secret;
mod settings;
mod shell_history;
#[cfg(test)]
mod test_support;
mod theme;
mod transform;
mod tray;

use app::{AppServices, ClipboardApp, StartupOptions};
use db::Database;
use eframe::egui;
use hotkey::HotkeyService;
use instance::{AcquireResult, SingleInstanceLock};
use settings::AppSettings;
use std::fs;
use std::path::PathBuf;

fn main() {
    install_panic_hook();

    if let Err(e) = run() {
        eprintln!("Error: {}", logging::sanitized_error(&e));
        logging::log_message("ERROR", &format!("Startup failed: {e}"));
        platform::show_startup_error_dialog(&format!("CipherClipboard failed to start:\n\n{e}"));
        std::process::exit(1);
    }
}

/// Installs a panic hook that records crash diagnostics (thread, location, message,
/// and backtrace) to `app.log` before `panic = "abort"` terminates the process.
fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let thread = std::thread::current();
        let thread_name = thread.name().unwrap_or("<unnamed>");
        let location = info.location().map_or_else(
            || "<unknown location>".to_string(),
            |loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()),
        );
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
            .unwrap_or("<non-string panic payload>");
        let backtrace = std::backtrace::Backtrace::capture();
        let backtrace = backtrace.to_string();

        let summary = format!("Thread '{thread_name}' panicked at {location}: {payload}");
        eprintln!(
            "💥 {}\n{}",
            logging::sanitize_for_log(&summary),
            logging::sanitize_for_log(&backtrace)
        );
        logging::log_message("PANIC", &format!("{summary}\n{backtrace}"));
        platform::show_panic_error_dialog(&summary);
    }));
}

fn has_autostart_arg<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    args.into_iter()
        .skip(1)
        .any(|arg| arg.as_ref() == platform::AUTOSTART_ARG)
}

#[allow(
    clippy::too_many_lines,
    reason = "startup orchestration sequence: data dir, instance lock, DB, settings, channels, and services"
)]
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let start_hidden =
        has_autostart_arg(std::env::args()) && crate::platform::supports_autostart_hidden();
    println!("🚀 Starting CipherClipboard (Encrypted Clipboard Manager)...");

    // 1. Resolve and initialize application data directory
    let data_dir = prepare_app_data_dir()?;
    #[cfg(debug_assertions)]
    println!("📁 Data directory: {}", data_dir.display());

    // 1b. Enforce single-instance execution so two monitors don't race on the database
    let Some(_instance_lock) = acquire_instance_lock(&data_dir, !start_hidden)? else {
        return Ok(());
    };

    // 2. Open or initialize the SQLCipher encrypted database (key is zeroized on scope exit)
    let (db, key_storage_mode, startup_restore_error) = open_encrypted_database(&data_dir)?;
    #[cfg(debug_assertions)]
    println!("🛡️  Database opened & verified with SQLCipher.");

    // 5. Load persistent application settings
    let settings = AppSettings::load(&db);
    db.apply_settings(&settings);
    if let Err(e) = db.prune_by_size(settings.max_db_bytes()) {
        logging::log_message("WARN", &format!("Startup history prune failed: {e}"));
    }
    #[cfg(debug_assertions)]
    println!(
        "⚙️  Loaded settings: toggle hotkey {:?}",
        settings.toggle_hotkey_badge()
    );

    // 6. Configure window options for eframe
    let native_options = build_native_options(start_hidden);
    crate::logging::log_message("INFO", "CipherClipboard starting");

    // 7. Setup inter-thread channels (bounded capacity 1 for coalesced wakeup signals;
    //    lossless bounded queue for Paste Next presses)
    let (notify_tx, notify_rx) = std::sync::mpsc::sync_channel(1);
    let (hotkey_tx, hotkey_rx) = std::sync::mpsc::sync_channel(1);
    let (paste_next_tx, paste_next_rx) = crossbeam_channel::bounded::<()>(64);
    let (quick_transform_tx, quick_transform_rx) = std::sync::mpsc::sync_channel(1);
    let (tray_tx, tray_rx) = std::sync::mpsc::channel();

    // 8. Start GUI, global hotkeys, system tray, and background monitor
    let result = eframe::run_native(
        "CipherClipboard",
        native_options,
        Box::new(move |cc| {
            let font_summary = setup_egui_context(&cc.egui_ctx, &settings);
            log_font_and_display_diagnostics(&cc.egui_ctx, &font_summary);

            // Register root viewport native handle and OS activation / reopen observers
            platform::register_main_window(cc);
            if let Some(render_state) = &cc.wgpu_render_state {
                let info = render_state.adapter.get_info();
                logging::log_message(
                    "INFO",
                    &format!(
                        "wgpu adapter initialized: backend={:?}, device_type={:?}, name={}",
                        info.backend, info.device_type, info.name
                    ),
                );
            }
            platform::set_repaint_context(&cc.egui_ctx);
            platform::setup_reopen_observer();
            spawn_smoke_quit(&tray_tx, &cc.egui_ctx); // CI quit smoke test (debug only)

            // Initialize Windows system tray icon (runs on main UI thread event loop)
            let tray_service = tray::TrayService::new(&tray_tx, &cc.egui_ctx);

            // Initialize OS global hotkey service with user's configured shortcuts
            let hotkey_service = HotkeyService::new(
                settings.active_toggle_hotkey(),
                settings.active_paste_next_hotkey(),
                settings.active_quick_transform_hotkey(),
                hotkey_tx,
                paste_next_tx,
                quick_transform_tx,
                cc.egui_ctx.clone(),
            )
            .map_err(|e| {
                eprintln!(
                    "⚠️ Failed to register global hotkey: {}",
                    logging::sanitized_error(&e)
                );
            })
            .ok();

            // Start background clipboard polling thread
            let monitor_db = db.clone();
            let monitor_ctx = cc.egui_ctx.clone();
            let (monitor_handle, monitor_shutdown_tx) =
                monitor::start_clipboard_monitor(monitor_db, monitor_ctx, notify_tx);

            let (ocr_tx, ocr_rx) = std::sync::mpsc::channel();
            let (qr_tx, qr_rx) = std::sync::mpsc::channel();

            let services = AppServices {
                notify_rx,
                hotkey_rx,
                paste_next_rx,
                quick_transform_rx,
                hotkey_service,
                tray_rx,
                tray_service,
                monitor_shutdown_tx,
                monitor_handle,
                ocr_rx,
                ocr_tx,
                qr_rx,
                qr_tx,
            };

            Ok(Box::new(ClipboardApp::new(
                cc,
                db,
                key_storage_mode,
                services,
                settings,
                data_dir,
                StartupOptions {
                    startup_error: startup_restore_error,
                    start_hidden,
                },
            )))
        }),
    );

    // Cleanup on shutdown
    platform::teardown_reopen_observer();

    result?;

    Ok(())
}

/// Resolves the local application data directory, creates it if necessary, and secures its file permissions.
fn prepare_app_data_dir() -> Result<PathBuf, Box<dyn std::error::Error>> {
    let data_dir = get_app_data_dir();
    fs::create_dir_all(&data_dir)?;
    crypto::set_restricted_dir_permissions(&data_dir);
    Ok(data_dir)
}

/// Attempts to acquire the single-instance lock file.
///
/// Returns `Ok(Some(lock))` if this process is the primary instance, or `Ok(None)` if another instance
/// is already running (after requesting that instance to activate its window).
fn acquire_instance_lock(
    data_dir: &std::path::Path,
    activate_existing: bool,
) -> Result<Option<SingleInstanceLock>, Box<dyn std::error::Error>> {
    let lock_path = data_dir.join(".instance.lock");
    match SingleInstanceLock::acquire(&lock_path)? {
        AcquireResult::Acquired(lock) => Ok(Some(lock)),
        AcquireResult::AlreadyRunning { pid } => {
            if activate_existing {
                platform::activate_existing_instance(pid);
            }

            if let Some(pid) = pid {
                println!(
                    "ℹ️ CipherClipboard is already running (PID {pid}). Brought existing window to front."
                );
            } else {
                println!(
                    "ℹ️ CipherClipboard is already running. Brought existing window to front."
                );
            }
            Ok(None)
        }
    }
}

/// Initial logical window size (`[width, height]`), wide enough for all quick-filter tabs
/// to sit on a single row at startup.
pub(crate) const INITIAL_WINDOW_SIZE: [f32; 2] = [660.0, 580.0];

/// Builds the `eframe::NativeOptions` configuring the initial window dimensions, minimum size,
/// title bar, platform viewport chrome, and application icon.
fn build_native_options(start_hidden: bool) -> eframe::NativeOptions {
    let mut viewport = platform::configure_viewport_chrome(
        egui::ViewportBuilder::default()
            .with_inner_size(INITIAL_WINDOW_SIZE)
            .with_min_inner_size([320.0, 400.0])
            .with_title("CipherClipboard")
            .with_visible(!start_hidden),
    );

    // Load bundled icon for the window title bar and taskbar
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")) {
        viewport = viewport.with_icon(icon);
    }

    eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: platform::configure_wgpu_options(),
        ..Default::default()
    }
}

/// Configures fonts, icon packs, zoom factor, and platform-adaptive HIG theme for the egui context.
fn setup_egui_context(
    ctx: &egui::Context,
    settings: &settings::AppSettings,
) -> theme::LoadedFontsSummary {
    let native_ppp = ctx.native_pixels_per_point().unwrap_or(1.0);
    let prefer_semibold = settings.font_weight.resolve_prefer_semibold(native_ppp);
    let font_summary = theme::reload_fonts(ctx, settings.font_family, prefer_semibold);
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    ctx.set_zoom_factor(settings.ui_zoom_factor());

    // Apply platform-adaptive HIG visuals (Dark or Light)
    let is_dark = settings.theme.resolve(ctx);
    theme::setup_theme(ctx, is_dark);
    font_summary
}

/// Logs the resolved system fonts and display DPI scaling metrics at startup.
fn log_font_and_display_diagnostics(ctx: &egui::Context, font_summary: &theme::LoadedFontsSummary) {
    let fallbacks_display: Vec<String> = font_summary
        .fallbacks
        .iter()
        .map(|p| p.display().to_string())
        .collect();
    let mono_display = font_summary
        .monospace
        .as_ref()
        .map_or_else(|| "bundled".to_string(), |p| p.display().to_string());
    if let Some(primary) = &font_summary.primary {
        logging::log_message(
            "INFO",
            &format!(
                "Fonts initialized: primary={}, mono={mono_display}, scale={:.2}, fallbacks=[{}]",
                primary.display(),
                font_summary.scale,
                fallbacks_display.join(", ")
            ),
        );
    } else {
        logging::log_message(
            "WARN",
            &format!(
                "Fonts initialized: no system UI font found; using bundled egui default font (mono={mono_display})"
            ),
        );
    }
    logging::log_message(
        "INFO",
        &format!(
            "Display scaling: pixels_per_point={:.2}, native_pixels_per_point={:?}, zoom_factor={:.2}",
            ctx.pixels_per_point(),
            ctx.native_pixels_per_point(),
            ctx.zoom_factor()
        ),
    );
}

/// CI smoke-test hook (active in debug builds only; a no-op in release builds).
///
/// When `CIPHERCLIPBOARD_SMOKE_QUIT_MS` is set, requests a regular quit through the same
/// path as the UI Quit button after the given delay, so CI can verify the app shuts down
/// cleanly (exit code 0, no AppKit/winit teardown crash).
fn spawn_smoke_quit(tray_tx: &std::sync::mpsc::Sender<tray::TrayAction>, ctx: &egui::Context) {
    #[cfg(debug_assertions)]
    {
        let Some(delay_ms) = std::env::var("CIPHERCLIPBOARD_SMOKE_QUIT_MS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
        else {
            return;
        };
        let tx = tray_tx.clone();
        let ctx = ctx.clone();
        let _ = std::thread::Builder::new()
            .name("smoke-quit".into())
            .spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(delay_ms));
                if tx.send(tray::TrayAction::Quit).is_ok() {
                    ctx.request_repaint();
                }
            });
    }
    #[cfg(not(debug_assertions))]
    let _ = (tray_tx, ctx);
}

const PENDING_RESTORE_FILE: &str = "pending_restore.db";
const PENDING_RESTORE_MARKER: &str = "pending_restore.marker";

fn pending_restore_paths(data_dir: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
    (
        data_dir.join(PENDING_RESTORE_FILE),
        data_dir.join(PENDING_RESTORE_MARKER),
    )
}

/// Applies a staged encrypted backup restore if present.
///
/// Returns `Ok(None)` when no restore was pending or the restore succeeded, and
/// `Ok(Some(notice))` when an invalid/missing staged restore was safely discarded
/// so startup can continue with the existing database while surfacing `notice` in the UI.
fn apply_pending_restore_if_any(
    data_dir: &std::path::Path,
    db_path: &std::path::Path,
    encryption_key: &str,
) -> Result<Option<String>, Box<dyn std::error::Error>> {
    let (staged_db, marker) = pending_restore_paths(data_dir);
    if !marker.exists() {
        if staged_db.exists() {
            let _ = fs::remove_file(&staged_db);
            logging::log_message(
                "WARN",
                "Removed staged restore file without marker; restore was not applied.",
            );
        }
        return Ok(None);
    }
    if !staged_db.exists() {
        let _ = fs::remove_file(&marker);
        let msg = "Staged backup file was missing; restore was cancelled and your existing history was kept.";
        logging::log_message("ERROR", msg);
        return Ok(Some(msg.to_string()));
    }

    // Validate staged DB can be opened with the current key and has expected schema.
    // On failure, clear the pending marker & staged file and continue startup with a UI notice.
    if let Err(err) = Database::validate_backup_file(&staged_db, encryption_key) {
        let _ = fs::remove_file(&marker);
        let _ = fs::remove_file(&staged_db);
        logging::log_message(
            "ERROR",
            &format!("Staged backup validation failed and was discarded: {err}"),
        );
        return Ok(Some(format!(
            "Backup restore failed and was discarded ({err}). Your existing history was kept."
        )));
    }

    if crate::platform::fs_security::set_restricted_permissions(&staged_db) {
        let _ = fs::remove_file(&marker);
        let _ = fs::remove_file(&staged_db);
        let msg = "Failed to restrict permissions on staged backup; restore was cancelled and your existing history was kept.";
        logging::log_message("ERROR", msg);
        return Ok(Some(msg.to_string()));
    }

    if db_path.exists() {
        let ts = jiff::ZonedDateTime::now()
            .strftime("%Y%m%d-%H%M%S")
            .to_string();
        let pre_restore = data_dir.join(format!("pre-restore-{ts}.db"));
        let current_db = Database::open(db_path, encryption_key)?;
        current_db
            .export_backup(&pre_restore, encryption_key)
            .map_err(|e| format!("Failed to create pre-restore backup: {e}"))?;
        drop(current_db);
        logging::log_message(
            "INFO",
            &format!("Pre-restore backup created at {}", pre_restore.display()),
        );
    }

    let _ = fs::remove_file(db_path.with_extension("db-wal"));
    let _ = fs::remove_file(db_path.with_extension("db-shm"));
    crate::platform::fs_security::replace_file_atomically(&staged_db, db_path)?;
    let _ = fs::remove_file(&marker);
    logging::log_message("INFO", "Pending backup restore applied successfully");
    Ok(None)
}

/// Opens or initializes the `SQLCipher` database, ensuring the in-memory encryption key
/// is zeroized and dropped before returning.
fn open_encrypted_database(
    data_dir: &std::path::Path,
) -> Result<(Database, crypto::KeyStorageMode, Option<String>), Box<dyn std::error::Error>> {
    let db_path = data_dir.join("clipboard_history.db");
    let db_exists = db_path.exists();
    let (encryption_key, storage_mode) = crypto::get_or_create_encryption_key(data_dir, db_exists)?;
    let restore_error = apply_pending_restore_if_any(data_dir, &db_path, &encryption_key)?;
    let db = Database::open(&db_path, &encryption_key)?;
    Ok((db, storage_mode, restore_error))
}

/// Computes the OS-appropriate local application data directory.
///
/// - macOS:   ~/Library/Application Support/cipherclipboard/
/// - Windows: %LOCALAPPDATA%\cipherclipboard\
/// - Linux:   ~/.local/share/cipherclipboard/
fn get_app_data_dir() -> PathBuf {
    dirs::data_local_dir().map_or_else(
        || PathBuf::from("./data"),
        |p| {
            let new_dir = p.join("cipherclipboard");
            let legacy_dir = p.join("rusty-clipboard");
            if !new_dir.exists() && legacy_dir.exists() {
                legacy_dir
            } else {
                new_dir
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_native_options_defaults() {
        let options = build_native_options(false);
        assert_eq!(options.renderer, eframe::Renderer::Wgpu);
        assert_eq!(options.viewport.title, Some("CipherClipboard".to_string()));
        assert_eq!(options.viewport.visible, Some(true));
        assert_eq!(
            options.viewport.inner_size,
            Some(egui::vec2(INITIAL_WINDOW_SIZE[0], INITIAL_WINDOW_SIZE[1]))
        );
        assert_eq!(
            options.viewport.min_inner_size,
            Some(egui::vec2(320.0, 400.0))
        );

        let hidden_options = build_native_options(true);
        assert_eq!(hidden_options.viewport.visible, Some(false));
    }

    #[test]
    fn test_has_autostart_arg() {
        assert!(!has_autostart_arg(["CipherClipboard"]));
        assert!(!has_autostart_arg(["--autostart"]));
        assert!(has_autostart_arg(["CipherClipboard", "--autostart"]));
        assert!(has_autostart_arg([
            "CipherClipboard",
            "--other",
            "--autostart"
        ]));
    }

    #[test]
    fn test_quick_filters_fit_on_single_row_at_initial_width() {
        for locale in i18n::ResolvedLocale::ALL {
            let filters = &i18n::tr(locale).filters;
            let ctx = egui::Context::default();
            setup_egui_context(
                &ctx,
                &settings::AppSettings {
                    theme: settings::AppThemeMode::Dark,
                    ..Default::default()
                },
            );
            let raw_input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(INITIAL_WINDOW_SIZE[0], INITIAL_WINDOW_SIZE[1]),
                )),
                ..Default::default()
            };

            let mut tab_rects = Vec::new();
            let mut output = ctx.run_ui(raw_input, |ui| {
                egui::Panel::top("top_panel")
                    .frame(
                        egui::Frame::new()
                            .fill(theme::panel_background(true))
                            .inner_margin(egui::Margin::symmetric(10, 5)),
                    )
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;
                            let tabs = [
                                (icons::STACK, filters.all.as_str(), 99_usize),
                                (icons::FILE_TEXT, filters.text.as_str(), 42),
                                (icons::LINK, filters.links.as_str(), 12),
                                (icons::CODE, filters.code.as_str(), 15),
                                (icons::PALETTE, filters.colors.as_str(), 8),
                                (icons::FOLDER, filters.files.as_str(), 6),
                                (icons::PUSH_PIN, filters.pinned.as_str(), 10),
                                (icons::IMAGE, filters.images.as_str(), 12),
                            ];
                            for (idx, (icon, label, count)) in tabs.into_iter().enumerate() {
                                let resp = theme::render_segmented_tab(
                                    ui,
                                    true,
                                    idx == 0,
                                    icon,
                                    label,
                                    count,
                                );
                                tab_rects.push((label.to_string(), resp.rect));
                            }
                        });
                    });
            });
            output.textures_delta.clear();

            assert_eq!(tab_rects.len(), 8);
            let first_y = tab_rects[0].1.min.y;
            let max_x = tab_rects
                .iter()
                .map(|(_, rect)| rect.max.x)
                .fold(0.0_f32, f32::max);
            for (label, rect) in &tab_rects {
                assert!(
                    (rect.min.y - first_y).abs() < 1.0,
                    "Locale '{}': filter tab '{label}' wrapped onto a second row (y={} vs first_y={first_y}, max_x={max_x}, window_width={})",
                    locale.code(),
                    rect.min.y,
                    INITIAL_WINDOW_SIZE[0]
                );
            }
        }
    }

    #[test]
    fn test_get_app_data_dir_not_empty() {
        let dir = get_app_data_dir();
        assert!(!dir.as_os_str().is_empty());
    }

    fn test_hex_key(seed: u64) -> String {
        format!("{seed:016x}{seed:016x}{seed:016x}{seed:016x}")
    }

    #[test]
    fn test_apply_pending_restore_cleans_up_orphan_and_missing_files() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("clipboard_history.db");
        let (staged_db, marker) = pending_restore_paths(dir.path());
        let key = test_hex_key(7);

        // Orphan staged DB without marker is cleaned up silently.
        fs::write(&staged_db, b"orphan").unwrap();
        assert!(apply_pending_restore_if_any(dir.path(), &db_path, &key)
            .unwrap()
            .is_none());
        assert!(!staged_db.exists());

        // Marker without staged DB removes marker and returns a UI notice without aborting startup.
        fs::write(&marker, b"pending").unwrap();
        assert!(apply_pending_restore_if_any(dir.path(), &db_path, &key)
            .unwrap()
            .is_some());
        assert!(!marker.exists());
    }

    #[test]
    fn test_apply_pending_restore_discards_invalid_backup_without_lockout() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("clipboard_history.db");
        let (staged_db, marker) = pending_restore_paths(dir.path());
        let key = test_hex_key(11);

        let live_db = Database::open(&db_path, &key).unwrap();
        live_db.insert("intact-entry").unwrap();
        drop(live_db);

        // Stage a corrupted/wrong-key backup with marker.
        fs::write(&staged_db, b"not a valid sqlcipher db").unwrap();
        fs::write(&marker, b"pending").unwrap();

        let notice = apply_pending_restore_if_any(dir.path(), &db_path, &key).unwrap();
        assert!(
            notice.is_some(),
            "invalid staged backup must return a startup UI notice"
        );
        assert!(
            !marker.exists(),
            "marker must be cleared to avoid startup lockout"
        );
        assert!(!staged_db.exists(), "invalid staged DB must be discarded");

        // Current and subsequent launches succeed and existing DB is completely intact.
        assert!(apply_pending_restore_if_any(dir.path(), &db_path, &key)
            .unwrap()
            .is_none());
        let reopened = Database::open(&db_path, &key).unwrap();
        let items = reopened.get_recent(10, None).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].content, "intact-entry");
    }

    #[test]
    fn test_apply_pending_restore_replaces_db_and_creates_pre_restore_backup() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("clipboard_history.db");
        let backup_src_path = dir.path().join("backup_src.db");
        let (staged_db, marker) = pending_restore_paths(dir.path());
        let key = test_hex_key(22);

        // Create live DB with current data.
        let live_db = Database::open(&db_path, &key).unwrap();
        live_db.insert("current-live-entry").unwrap();
        drop(live_db);

        // Create a valid encrypted backup containing restored data.
        let backup_db = Database::open(&backup_src_path, &key).unwrap();
        backup_db.insert("restored-entry").unwrap();
        backup_db.export_backup(&staged_db, &key).unwrap();
        drop(backup_db);
        fs::write(&marker, b"pending").unwrap();

        // Create stale WAL/SHM files to verify cleanup.
        let wal = db_path.with_extension("db-wal");
        let shm = db_path.with_extension("db-shm");
        fs::write(&wal, b"stale-wal").unwrap();
        fs::write(&shm, b"stale-shm").unwrap();

        apply_pending_restore_if_any(dir.path(), &db_path, &key).unwrap();

        assert!(!marker.exists());
        assert!(!staged_db.exists());
        assert!(!wal.exists());
        assert!(!shm.exists());

        // Live DB now contains restored content.
        let restored = Database::open(&db_path, &key).unwrap();
        let items = restored.get_recent(10, None).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].content, "restored-entry");

        // A pre-restore backup exists and contains the previous live data.
        let pre_restore = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.path())
            .find(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("pre-restore-"))
                    && p.extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("db"))
            })
            .expect("pre-restore backup file must be created");
        let pre_db = Database::open(&pre_restore, &key).unwrap();
        let pre_items = pre_db.get_recent(10, None).unwrap();
        assert_eq!(pre_items.len(), 1);
        assert_eq!(pre_items[0].content, "current-live-entry");
    }
}
