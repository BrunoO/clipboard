use super::{
    clipboard_clear_is_due, incremental_loaded_window, monitor_update_needs_refresh, AppServices,
    ClipboardApp, DialogState, PasteStackState, ToastSeverity, WindowFocusState,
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
        numeric_stats_cache: std::collections::HashMap::new(),
        ocr_worker: None,
        qr_worker: None,
        image_index_worker: None,
        qr_scan_results: std::collections::HashMap::new(),
        workbench: super::WorkbenchState::default(),
        clipboard_writer: None,
        toast: None,
        pending_toast: None,
        pending_undo_delete: None,
        quick_look: super::quick_look_view::QuickLookState::default(),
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
        pending_scroll: super::PendingHistoryScroll::None,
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
        ClipboardApp::keyring_explanation_copy(crate::crypto::KeyStorageMode::LocalFileFallback);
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
        numeric_stats_cache: std::collections::HashMap::new(),
        ocr_worker: None,
        qr_worker: None,
        image_index_worker: None,
        qr_scan_results: std::collections::HashMap::new(),
        workbench: super::WorkbenchState::default(),
        clipboard_writer: None,
        toast: None,
        pending_toast: None,
        pending_undo_delete: None,
        quick_look: super::quick_look_view::QuickLookState::default(),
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
        pending_scroll: super::PendingHistoryScroll::None,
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
        numeric_stats_cache: std::collections::HashMap::new(),
        ocr_worker: None,
        qr_worker: None,
        image_index_worker: None,
        qr_scan_results: std::collections::HashMap::new(),
        workbench: super::WorkbenchState::default(),
        clipboard_writer: None,
        toast: None,
        pending_toast: None,
        pending_undo_delete: None,
        quick_look: super::quick_look_view::QuickLookState::default(),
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
        pending_scroll: super::PendingHistoryScroll::None,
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
    assert_eq!(app.pending_scroll, super::PendingHistoryScroll::ToSelected);
    assert_eq!(app.last_query_cached, String::new());

    // With no new signal, handler state is left untouched.
    app.selected_index = 4;
    app.pending_scroll = super::PendingHistoryScroll::None;
    app.handle_monitor_updates(&egui::Context::default());
    assert_eq!(app.selected_index, 4);
    assert_eq!(app.pending_scroll, super::PendingHistoryScroll::None);

    app.search_query = "changed".to_string();
    app.handle_monitor_updates(&egui::Context::default());
    assert_eq!(app.selected_index, 0);
    assert_eq!(app.pending_scroll, super::PendingHistoryScroll::ToSelected);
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
        numeric_stats_cache: std::collections::HashMap::new(),
        ocr_worker: None,
        qr_worker: None,
        image_index_worker: None,
        qr_scan_results: std::collections::HashMap::new(),
        workbench: super::WorkbenchState::default(),
        clipboard_writer: None,
        toast: None,
        pending_toast: None,
        pending_undo_delete: None,
        quick_look: super::quick_look_view::QuickLookState::default(),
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
        pending_scroll: super::PendingHistoryScroll::None,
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
        crate::platform::PasteNextPayload::Text { text, conceal, .. } => {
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
        created_at: String::new(),
        ..crate::test_support::item(crate::db::ItemKind::Files, "[]")
    };
    assert!(app.build_quick_transform_payload(&files_item).is_err());

    // 4. Image entry with no image action/script configured returns a clear guidance error.
    let image_item = crate::db::ClipboardItem {
        kind: crate::db::ItemKind::Image,
        ..files_item
    };
    let img_err = app
        .build_quick_transform_payload(&image_item)
        .err()
        .expect("unconfigured image transform should error");
    assert!(img_err.contains("No Quick Transform image action or script"));
}

#[test]
fn test_paste_next_payload_carries_formats_and_drops_them_for_secrets() {
    let (mut app, _notify_tx, _dir) = test_app_with_channels();
    let formats = crate::platform::ClipboardFormats {
        rtf: Some(br"{\rtf1\ansi styled}".to_vec()),
        html: Some(b"<b>styled</b>".to_vec()),
    };
    let id = app
        .db
        .insert_with_excel_source("styled text", false, None, Some(&formats))
        .unwrap()
        .unwrap();

    // Preserve formatting on (default): Paste Next carries stored formats.
    let item = app.db.get_item(id).unwrap().unwrap();
    let (payload, _) = app.build_paste_next_payload(item).unwrap();
    match payload {
        crate::platform::PasteNextPayload::Text {
            conceal,
            formats: carried,
            ..
        } => {
            assert!(!conceal);
            assert_eq!(carried, formats);
        }
        crate::platform::PasteNextPayload::Image { .. } => panic!("expected text payload"),
    }

    // Preserve formatting off: Paste Next stays plain.
    app.settings.preserve_formatting = false;
    let item = app.db.get_item(id).unwrap().unwrap();
    let (payload, _) = app.build_paste_next_payload(item).unwrap();
    match payload {
        crate::platform::PasteNextPayload::Text {
            formats: carried, ..
        } => {
            assert!(carried.is_empty());
        }
        crate::platform::PasteNextPayload::Image { .. } => panic!("expected text payload"),
    }

    // Secret entries conceal and never carry formats.
    app.settings.preserve_formatting = true;
    let secret_id = app.db.insert("ordinary secret text").unwrap().unwrap();
    app.db.set_item_secret(secret_id, true).unwrap();
    let secret_item = app.db.get_item(secret_id).unwrap().unwrap();
    let (payload, secret_to_clear) = app.build_paste_next_payload(secret_item).unwrap();
    assert!(secret_to_clear.is_some());
    match payload {
        crate::platform::PasteNextPayload::Text {
            conceal,
            formats: carried,
            ..
        } => {
            assert!(conceal);
            assert!(carried.is_empty());
        }
        crate::platform::PasteNextPayload::Image { .. } => panic!("expected text payload"),
    }
}

#[test]
fn test_quick_transform_builtin_image_actions_and_display_labels() {
    let (mut app, _notify_tx, _dir) = test_app_with_channels();
    let red = [
        255_u8, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255,
    ];
    let png = crate::media::rgba_to_png(2, 2, &red).expect("encode 2x2 png");
    let id = app.db.insert_image(2, 2, &png).unwrap().unwrap();
    let item = app.db.get_item(id).unwrap().unwrap();

    app.settings.quick_transform_image = "builtin:copy_base64_data_uri".to_string();
    let (label, missing) = app.quick_transform_image_display_label();
    assert_eq!(
        label,
        crate::image_transform::ImageTransform::CopyBase64DataUri.label()
    );
    assert!(!missing);

    let payload = app.build_quick_transform_payload(&item).unwrap();
    match payload {
        crate::platform::PasteNextPayload::Text { text, conceal, .. } => {
            assert!(!conceal);
            assert_eq!(
                text.as_str(),
                format!(
                    "data:image/png;base64,{}",
                    crate::transform::base64_encode(&png)
                )
            );
        }
        crate::platform::PasteNextPayload::Image { .. } => panic!("expected text payload"),
    }

    app.settings.quick_transform_image = "builtin:grayscale".to_string();
    let payload = app.build_quick_transform_payload(&item).unwrap();
    match payload {
        crate::platform::PasteNextPayload::Image {
            width,
            height,
            rgba,
        } => {
            assert_eq!((width, height), (2, 2));
            assert_eq!(&rgba[0..4], &[54, 54, 54, 255]);
        }
        crate::platform::PasteNextPayload::Text { .. } => panic!("expected image payload"),
    }

    app.settings.quick_transform_image = "builtin:not_a_real_action".to_string();
    let (_, missing) = app.quick_transform_image_display_label();
    assert!(missing);
    let err = app
        .build_quick_transform_payload(&item)
        .err()
        .expect("unknown builtin should error");
    assert!(err.contains("Unknown built-in Quick Transform"));

    app.settings.quick_transform_image = "script:missing.rhai".to_string();
    let (_, missing) = app.quick_transform_image_display_label();
    assert!(missing);
    let err = app
        .build_quick_transform_payload(&item)
        .err()
        .expect("missing script should error");
    assert!(err.contains("no longer loaded"));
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
        .insert_with_excel_source("Invoice #42 total due", false, Some(&chrome), None)
        .unwrap()
        .unwrap();
    let _id2 = app
        .db
        .insert_with_excel_source("Invoice #99 paid", false, Some(&safari), None)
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
    super::initialize_starter_items_for_locale(&db, &mut settings, crate::i18n::ResolvedLocale::Fr);

    assert!(settings.quick_start_guide_initialized);
    assert!(settings.keyboard_shortcuts_initialized);
    assert!(settings.rhai_script_prompt_initialized);

    let items = db.get_recent(20, None).unwrap();
    let labels: Vec<&str> = items.iter().filter_map(|i| i.label.as_deref()).collect();
    assert!(labels.contains(&super::QUICK_START_GUIDE_LABEL_FR));
    assert!(labels.contains(&super::KEYBOARD_SHORTCUTS_LABEL_FR));
    assert!(labels.contains(&super::RHAI_SCRIPT_PROMPT_LABEL));
}

#[test]
fn test_delete_entry_with_undo_restores_original_id_and_metadata() {
    let (mut app, _notify_tx, _dir) = test_app_with_channels();
    let ctx = egui::Context::default();
    let id = app.db.insert("important snippet").unwrap().unwrap();
    app.db.toggle_item_pin(id).unwrap();
    app.db
        .set_item_annotation(id, Some("Prod cmd"), Some("Keep handy"))
        .unwrap();
    app.refresh_items();
    assert_eq!(app.items.len(), 1);

    app.delete_entry_with_undo(id, &ctx);
    assert!(app.items.is_empty());
    assert!(app.pending_undo_delete.is_some());
    assert!(app.toast.as_ref().is_some_and(|t| t.can_undo_delete));

    app.undo_last_delete();
    assert!(app.pending_undo_delete.is_none());
    assert_eq!(app.items.len(), 1);
    let restored = &app.items[0];
    assert_eq!(restored.id, id);
    assert_eq!(restored.content, "important snippet");
    assert!(restored.is_pinned);
    assert_eq!(restored.label.as_deref(), Some("Prod cmd"));
    assert_eq!(restored.notes.as_deref(), Some("Keep handy"));
}

#[test]
fn test_settings_section_quick_filter_matches_topics() {
    use super::settings_view::SettingsSection;

    assert!(SettingsSection::General.matches_filter(""));
    assert!(SettingsSection::General.matches_filter("minimal"));
    assert!(SettingsSection::General.matches_filter("formatting"));
    assert!(SettingsSection::General.matches_filter("rtf html"));
    assert!(SettingsSection::Shortcuts.matches_filter("hotkey"));
    assert!(SettingsSection::Security.matches_filter("ocr"));
    assert!(SettingsSection::Security.matches_filter("ditto"));
    assert!(SettingsSection::Developer.matches_filter("rhai"));
    assert!(SettingsSection::Diagnostics.matches_filter("changelog"));
    assert!(!SettingsSection::General.matches_filter("ditto"));
    assert!(!SettingsSection::Security.matches_filter("zzzz-unknown-setting"));
}

#[test]
fn test_quick_look_responsive_split_and_overlay_state() {
    use super::quick_look_view::{QuickLookState, SPLIT_PREVIEW_MIN_WIDTH};

    for zoom_percent in [
        crate::settings::MIN_UI_ZOOM_PERCENT,
        crate::settings::DEFAULT_UI_ZOOM_PERCENT,
        crate::settings::MAX_UI_ZOOM_PERCENT,
    ] {
        let zoom_factor = f32::from(zoom_percent) / 100.0;
        let mut ql = QuickLookState::default();

        for (design_width, expected_open, expected_split) in [
            (SPLIT_PREVIEW_MIN_WIDTH - 1.0, false, false),
            (SPLIT_PREVIEW_MIN_WIDTH, true, true),
            (SPLIT_PREVIEW_MIN_WIDTH + 1.0, true, true),
        ] {
            let ctx = egui::Context::default();
            ctx.set_zoom_factor(zoom_factor);
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(design_width * zoom_factor, 400.0 * zoom_factor),
                )),
                ..Default::default()
            };
            let mut viewport_width = 0.0;
            let mut output = ctx.run_ui(raw, |ui| {
                viewport_width = ui.ctx().content_rect().width();
            });
            output.textures_delta.clear();
            assert!(
                (viewport_width - design_width).abs() < 0.5,
                "egui viewport width should represent {design_width} design points at {zoom_percent}% zoom, got {viewport_width}"
            );

            assert_eq!(
                ql.is_open(viewport_width, false),
                expected_open,
                "Auto Quick Look open state at width {viewport_width}, zoom {zoom_percent}%"
            );
            assert_eq!(
                ql.is_split_mode(viewport_width, false),
                expected_split,
                "Auto Quick Look split state at width {viewport_width}, zoom {zoom_percent}%"
            );
            assert!(
                !ql.is_open(viewport_width, true),
                "Minimal mode stays closed"
            );
        }

        // Explicitly opening below the breakpoint selects overlay mode at every zoom.
        ql.toggle(SPLIT_PREVIEW_MIN_WIDTH - 1.0, false);
        assert!(ql.is_overlay_mode(SPLIT_PREVIEW_MIN_WIDTH - 1.0, false));
        ql.toggle(SPLIT_PREVIEW_MIN_WIDTH - 1.0, false);
        assert!(!ql.is_open(SPLIT_PREVIEW_MIN_WIDTH - 1.0, false));

        // Explicitly closing/reopening above the breakpoint controls the split pane.
        ql.toggle(SPLIT_PREVIEW_MIN_WIDTH + 1.0, false);
        assert!(!ql.is_open(SPLIT_PREVIEW_MIN_WIDTH + 1.0, false));
        ql.toggle(SPLIT_PREVIEW_MIN_WIDTH + 1.0, false);
        assert!(ql.is_split_mode(SPLIT_PREVIEW_MIN_WIDTH + 1.0, false));
    }
}

#[test]
fn test_parse_tabular_preview_handles_tsv_and_excel() {
    let tsv = "Name\tScore\nAlice\t42\nBob\t99";
    let rows = crate::transform::parse_tabular_preview(tsv, false).expect("valid TSV");
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0], vec!["Name", "Score"]);
    assert_eq!(rows[2], vec!["Bob", "99"]);

    // Single-row native Excel copy is also recognized.
    let single_row = crate::transform::parse_tabular_preview("A\tB\tC", true).expect("excel row");
    assert_eq!(single_row, vec![vec!["A", "B", "C"]]);
    assert!(crate::transform::parse_tabular_preview("plain text", false).is_none());
}

#[test]
fn test_clear_pending_undo_delete_wipes_snapshot_and_toast() {
    let (mut app, _notify_tx, _dir) = test_app_with_channels();
    let ctx = egui::Context::default();
    let id = app
        .db
        .insert("ghp_1234567890abcdefghijklmnop")
        .unwrap()
        .unwrap();
    app.refresh_items();

    app.delete_entry_with_undo(id, &ctx);
    assert!(app.pending_undo_delete.is_some());
    assert!(app.toast.as_ref().is_some_and(|t| t.can_undo_delete));

    app.clear_pending_undo_delete();
    assert!(app.pending_undo_delete.is_none());
    assert!(app.toast.is_none());
}

#[test]
fn test_header_row_fits_within_viewport_en_and_fr() {
    for width in [660.0_f32, 340.0_f32] {
        let (mut app, _notify_tx, _dir) = test_app_with_channels();
        let ctx = egui::Context::default();
        let raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 200.0),
            )),
            ..Default::default()
        };
        let mut row_rect = egui::Rect::NOTHING;
        let mut output = ctx.run_ui(raw_input, |ui| {
            egui::Panel::top("test_header_panel")
                .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 5)))
                .show(ui, |ui| {
                    app.render_header_row(ui, &ctx, true);
                    row_rect = ui.min_rect();
                });
        });
        output.textures_delta.clear();
        assert!(
            row_rect.max.x <= width + 2.0,
            "Header row overflowed viewport width {width}: {row_rect:?}"
        );
        assert!(
            row_rect.height() <= 40.0,
            "Header row wrapped vertically at width {width}: {row_rect:?}"
        );
    }

    // Verify all locale nav-tab tracks fit comfortably inside the 660px default width
    // without mutating process-global locale state.
    for locale in crate::i18n::ResolvedLocale::ALL {
        let ch = &crate::i18n::tr(locale).chrome;
        let ctx = egui::Context::default();
        let raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(660.0, 200.0),
            )),
            ..Default::default()
        };
        let mut nav_width = 0.0_f32;
        let mut output = ctx.run_ui(raw_input, |ui| {
            egui::Panel::top("test_nav_locale_panel").show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (icon, label) in [
                        (crate::icons::CLOCK_COUNTER_CLOCKWISE, &ch.history_button),
                        (crate::icons::SLIDERS, &ch.nav_workbench),
                        (crate::icons::KEY, &ch.nav_generator),
                        (crate::icons::GEAR, &ch.nav_settings),
                    ] {
                        let _ = crate::theme::render_nav_tab(
                            ui,
                            true,
                            false,
                            icon,
                            Some(label.as_str()),
                            label.as_str(),
                        );
                    }
                    nav_width = ui.min_rect().width();
                });
            });
        });
        output.textures_delta.clear();
        assert!(
            nav_width <= 380.0,
            "Nav tab bar too wide ({nav_width:.1}px) in {locale:?} to coexist with right actions at 660px"
        );
    }
}

#[test]
fn test_header_breakpoint_edges_fit_at_min_default_and_max_zoom() {
    let widths = [
        439.0_f32, 440.0, 441.0, // compact paste-stack chip
        579.0, 580.0, 581.0, // navigation labels
        679.0, 680.0, 681.0, // full-width paste-stack chip
        759.0, 760.0, 761.0, // full title (except compact-title platforms)
    ];

    for zoom_percent in [
        crate::settings::MIN_UI_ZOOM_PERCENT,
        crate::settings::DEFAULT_UI_ZOOM_PERCENT,
        crate::settings::MAX_UI_ZOOM_PERCENT,
    ] {
        let zoom_factor = f32::from(zoom_percent) / 100.0;
        let (mut app, _notify_tx, _dir) = test_app_with_channels();
        let ctx = egui::Context::default();
        ctx.set_zoom_factor(zoom_factor);

        for width in widths {
            let viewport_width = width * zoom_factor;
            let raw_input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(viewport_width, 180.0 * zoom_factor),
                )),
                ..Default::default()
            };
            let mut row_rect = egui::Rect::NOTHING;
            let mut output = ctx.run_ui(raw_input, |ui| {
                app.render_header_row(ui, &ctx, true);
                row_rect = ui.min_rect();
            });
            let content_rect = ctx.content_rect();
            output.textures_delta.clear();

            assert!(
                row_rect.min.x >= content_rect.min.x - 0.5
                    && row_rect.max.x <= content_rect.max.x + 0.5,
                "Header overflowed at design width {width}, viewport {viewport_width}, content rect {content_rect:?}, zoom {zoom_percent}%: {row_rect:?}"
            );
        }
    }
}

#[test]
fn test_header_visibility_breakpoints_switch_at_expected_widths() {
    use super::chrome_view::{header_visibility, HeaderVisibility};

    for (width, show_paste_chip) in [(439.0, false), (440.0, true), (441.0, true)] {
        assert_eq!(
            header_visibility(width, true, true, false).show_paste_chip,
            show_paste_chip,
            "compact paste-stack chip at {width}px"
        );
    }

    for (width, show_nav_labels) in [(579.0, false), (580.0, true), (581.0, true)] {
        assert_eq!(
            header_visibility(width, true, true, false).show_nav_labels,
            show_nav_labels,
            "navigation labels at {width}px"
        );
    }

    for (width, show_paste_chip) in [(679.0, false), (680.0, true), (681.0, true)] {
        assert_eq!(
            header_visibility(width, true, true, false).show_paste_chip,
            show_paste_chip,
            "full-width paste-stack chip at {width}px"
        );
    }

    for (width, show_full_title) in [(759.0, false), (760.0, true), (761.0, true)] {
        assert_eq!(
            header_visibility(width, true, true, false).show_full_title,
            show_full_title,
            "full title at {width}px"
        );
        assert!(
            !header_visibility(width, true, true, true).show_full_title,
            "compact-title platforms keep the icon title at {width}px"
        );
    }

    assert_eq!(
        header_visibility(800.0, false, true, false),
        HeaderVisibility {
            show_nav_labels: true,
            show_full_title: true,
            show_paste_chip: false,
        }
    );
    assert!(!header_visibility(800.0, true, false, false).show_paste_chip);
}

#[test]
fn test_quick_look_auto_prettifies_minified_json_and_supports_raw_and_wrap() {
    let (mut app, _notify_tx, _dir) = test_app_with_channels();
    let minified = r#"{"name": "demo", "nested": {"enabled": true, "items": [1, 2, 3]}}"#;
    let id = app.db.insert(minified).unwrap().unwrap();
    app.refresh_items();
    let item = app
        .items
        .iter()
        .find(|i| i.id == id)
        .expect("inserted JSON item")
        .clone();
    assert_eq!(item.kind, super::ItemKind::Code);

    let ctx = egui::Context::default();
    let raw_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(400.0, 300.0),
        )),
        ..Default::default()
    };

    // Default (Pretty): minified single-line JSON expands into multi-line indented output.
    let mut out1 = ctx.run_ui(raw_input.clone(), |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            app.render_quick_look_code(ui, &ctx, &item, true);
        });
    });
    out1.textures_delta.clear();
    let pretty_lines = app.quick_look.cached_code_line_count().unwrap_or(0);
    assert!(
        pretty_lines > 1,
        "Expected minified JSON to auto-prettify into multiple lines, got {pretty_lines}"
    );

    // Switching to Raw restores single-line raw view; Wrap mode renders cleanly without panicking.
    app.quick_look.show_raw_json = true;
    app.quick_look.wrap_code = true;
    let mut out2 = ctx.run_ui(raw_input, |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            app.render_quick_look_code(ui, &ctx, &item, true);
        });
    });
    out2.textures_delta.clear();
    assert_eq!(app.quick_look.cached_code_line_count(), Some(1));
}

#[test]
fn test_quick_look_overlay_stays_above_backdrop_after_backdrop_drag() {
    let (mut app, _notify_tx, _dir) = test_app_with_channels();
    app.db.insert("hello world").unwrap();
    app.refresh_items();
    app.rebuild_filtered_indices();

    let ctx = egui::Context::default();
    let base_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(660.0, 580.0),
        )),
        ..Default::default()
    };

    app.quick_look.toggle(660.0, false);

    // Run two frames so sizing_pass completes and both layers are interactive.
    for _ in 0..2 {
        let mut out = ctx.run_ui(base_input.clone(), |ui| {
            let ctx = ui.ctx().clone();
            app.render_quick_look_overlay(&ctx, true);
        });
        out.textures_delta.clear();
    }

    let expected_modal_layer = egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::unique("quick_look_overlay_modal"),
    );
    let expected_backdrop_layer =
        egui::LayerId::new(egui::Order::Middle, egui::Id::unique("quick_look_backdrop"));
    assert_eq!(
        ctx.layer_id_at(egui::pos2(330.0, 290.0)),
        Some(expected_modal_layer)
    );
    assert_eq!(
        ctx.layer_id_at(egui::pos2(10.0, 10.0)),
        Some(expected_backdrop_layer)
    );

    // Press and drag on the backdrop (which does not trigger `clicked()`):
    // the backdrop must remain in Order::Middle below the Foreground modal.
    let mut press_input = base_input.clone();
    press_input.events.push(egui::Event::PointerButton {
        pos: egui::pos2(10.0, 10.0),
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    let mut out = ctx.run_ui(press_input, |ui| {
        let ctx = ui.ctx().clone();
        app.render_quick_look_overlay(&ctx, true);
    });
    out.textures_delta.clear();

    let mut drag_input = base_input;
    drag_input
        .events
        .push(egui::Event::PointerMoved(egui::pos2(25.0, 25.0)));
    drag_input.events.push(egui::Event::PointerButton {
        pos: egui::pos2(25.0, 25.0),
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    let mut out = ctx.run_ui(drag_input, |ui| {
        let ctx = ui.ctx().clone();
        app.render_quick_look_overlay(&ctx, true);
    });
    out.textures_delta.clear();

    assert!(app.quick_look.is_overlay_mode(660.0, false));
    assert_eq!(
        ctx.layer_id_at(egui::pos2(330.0, 290.0)),
        Some(expected_modal_layer)
    );
    assert_eq!(
        ctx.layer_id_at(egui::pos2(10.0, 10.0)),
        Some(expected_backdrop_layer)
    );
}

#[test]
fn test_workbench_renders_source_and_staged_image_preview_and_saves_new_entry() {
    let (mut app, _notify_tx, _dir) = test_app_with_channels();
    let png = crate::media::rgba_to_png(
        2,
        2,
        &[
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ],
    )
    .expect("encode 2x2 png");
    let id = app.db.insert_image(2, 2, &png).unwrap().unwrap();
    app.refresh_items();
    let item = app
        .items
        .iter()
        .find(|i| i.id == id)
        .expect("inserted image")
        .clone();
    app.open_workbench_for_item(&item, false);

    let ctx = egui::Context::default();
    let raw_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(660.0, 580.0),
        )),
        ..Default::default()
    };

    // Source image preview renders cleanly when no transformed image is staged.
    let mut out1 = ctx.run_ui(raw_input.clone(), |ui| {
        let ctx = ui.ctx().clone();
        egui::CentralPanel::default().show(ui, |ui| {
            app.render_workbench_ocr_stage(ui, &ctx, true);
        });
    });
    out1.textures_delta.clear();
    assert!(app.texture_cache.is_cached(id));

    // Stage a transformed image and verify preview renders and Save as New persists it.
    app.workbench.set_staged_image(
        2,
        2,
        vec![
            0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255,
        ],
        "Black & White".to_string(),
        "Applied Black & White".to_string(),
        &ctx,
    );
    let mut out2 = ctx.run_ui(raw_input, |ui| {
        let ctx = ui.ctx().clone();
        egui::CentralPanel::default().show(ui, |ui| {
            app.render_workbench_ocr_stage(ui, &ctx, false);
        });
    });
    out2.textures_delta.clear();

    let before_count = app.items.len();
    app.save_workbench_as_new_entry();
    assert_eq!(app.items.len(), before_count + 1);
}

#[test]
fn test_workbench_image_transforms_chain_and_record_steps() {
    let (mut app, _notify_tx, _dir) = test_app_with_channels();
    let red = [
        255_u8, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255,
    ];
    let png = crate::media::rgba_to_png(2, 2, &red).expect("encode 2x2 png");
    let id = app.db.insert_image(2, 2, &png).unwrap().unwrap();
    app.refresh_items();
    let item = app
        .items
        .iter()
        .find(|i| i.id == id)
        .expect("inserted image")
        .clone();
    app.open_workbench_for_item(&item, false);

    let ctx = egui::Context::default();
    app.run_workbench_image_transform(id, crate::image_transform::ImageTransform::Grayscale, &ctx);
    assert_eq!(app.workbench.steps.len(), 2);
    assert_eq!(app.workbench.cursor, 1);
    assert_eq!(
        app.workbench.steps[1].origin,
        super::workbench::StepOrigin::ImageTransform(
            crate::image_transform::ImageTransform::Grayscale
        )
    );
    assert!(app.workbench.is_image_stage());
    assert!(app.workbench.can_finalize());
    let gray = app.workbench.staged_image.as_ref().unwrap().rgba.clone();
    assert_eq!(&gray[0..4], &[54, 54, 54, 255]);

    // The second action operates on the current staged image, not the original entry.
    app.run_workbench_image_transform(
        id,
        crate::image_transform::ImageTransform::InvertColors,
        &ctx,
    );
    assert_eq!(app.workbench.steps.len(), 3);
    assert_eq!(app.workbench.cursor, 2);
    let inverted = app.workbench.staged_image.as_ref().unwrap().rgba.clone();
    assert_eq!(&inverted[0..4], &[201, 201, 201, 255]);

    // Timeline navigation restores each full raster snapshot.
    assert!(app.workbench.jump_to(&ctx, 1));
    assert_eq!(app.workbench.staged_image.as_ref().unwrap().rgba, gray);
    assert!(app.workbench.jump_to(&ctx, 0));
    assert!(app.workbench.staged_image.is_none());
    assert!(!app.workbench.can_finalize());
}

#[test]
fn test_workbench_copy_base64_data_uri_creates_text_step() {
    let (mut app, _notify_tx, _dir) = test_app_with_channels();
    let red = [
        255_u8, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255,
    ];
    let png = crate::media::rgba_to_png(2, 2, &red).expect("encode 2x2 png");
    let id = app.db.insert_image(2, 2, &png).unwrap().unwrap();
    app.refresh_items();
    let item = app
        .items
        .iter()
        .find(|i| i.id == id)
        .expect("inserted image")
        .clone();
    app.open_workbench_for_item(&item, false);
    let ctx = egui::Context::default();

    app.run_workbench_image_transform(
        id,
        crate::image_transform::ImageTransform::CopyBase64DataUri,
        &ctx,
    );
    assert_eq!(app.workbench.steps.len(), 2);
    assert_eq!(app.workbench.cursor, 1);
    assert_eq!(
        app.workbench.steps[1].origin,
        super::workbench::StepOrigin::ImageTransform(
            crate::image_transform::ImageTransform::CopyBase64DataUri
        )
    );
    assert!(app.workbench.steps[1].image.is_none());
    assert!(!app.workbench.is_image_stage());
    assert!(app.workbench.staged_image.is_none());
    assert!(app.workbench.can_finalize());
    assert_eq!(
        app.workbench.current_text(),
        format!(
            "data:image/png;base64,{}",
            crate::transform::base64_encode(&png)
        )
    );
    assert!(matches!(
        app.workbench.status,
        super::workbench::WorkbenchStatus::Info(_)
    ));

    // Once the stage is text, image actions are ignored rather than applied to the URI text.
    let uri_text = app.workbench.current_text().to_string();
    app.run_workbench_image_transform(id, crate::image_transform::ImageTransform::Grayscale, &ctx);
    assert_eq!(app.workbench.steps.len(), 2);
    assert_eq!(app.workbench.cursor, 1);
    assert_eq!(app.workbench.current_text(), uri_text);
    assert!(!app.workbench.is_image_stage());
}

#[test]
fn test_workbench_image_noop_does_not_add_step() {
    let (mut app, _notify_tx, _dir) = test_app_with_channels();
    let black = [0_u8, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255];
    let png = crate::media::rgba_to_png(2, 2, &black).expect("encode 2x2 png");
    let id = app.db.insert_image(2, 2, &png).unwrap().unwrap();
    app.refresh_items();
    let item = app
        .items
        .iter()
        .find(|i| i.id == id)
        .expect("inserted image")
        .clone();
    app.open_workbench_for_item(&item, false);
    let ctx = egui::Context::default();

    app.run_workbench_image_transform(id, crate::image_transform::ImageTransform::Grayscale, &ctx);
    assert_eq!(app.workbench.steps.len(), 1);
    assert_eq!(app.workbench.cursor, 0);
    assert!(app.workbench.is_image_stage());
    assert!(app.workbench.staged_image.is_none());
    assert!(!app.workbench.can_finalize());
    assert!(matches!(
        app.workbench.status,
        super::workbench::WorkbenchStatus::Info(_)
    ));
}

#[test]
fn test_workbench_image_script_noop_does_not_add_step() {
    let (mut app, _notify_tx, dir) = test_app_with_channels();
    let transforms = dir.path().join("transforms");
    std::fs::create_dir_all(&transforms).unwrap();
    std::fs::write(
        transforms.join("identity_image_script.rhai"),
        r"// @name: Identity Image Script
// @category: Custom
// @tooltip: Leaves the image unchanged
fn transform_image(img) {
    img
}
",
    )
    .unwrap();
    app.script_registry = crate::script::ScriptRegistry::load_from_data_dir(dir.path());

    let black = [0_u8, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255];
    let png = crate::media::rgba_to_png(2, 2, &black).expect("encode 2x2 png");
    let id = app.db.insert_image(2, 2, &png).unwrap().unwrap();
    app.refresh_items();
    let item = app
        .items
        .iter()
        .find(|i| i.id == id)
        .expect("inserted image")
        .clone();
    app.open_workbench_for_item(&item, false);
    let ctx = egui::Context::default();

    app.run_workbench_image_script(id, "identity_image_script.rhai", &ctx);
    assert_eq!(app.workbench.steps.len(), 1);
    assert_eq!(app.workbench.cursor, 0);
    assert!(app.workbench.is_image_stage());
    assert!(app.workbench.staged_image.is_none());
    assert!(!app.workbench.can_finalize());
    assert!(matches!(
        app.workbench.status,
        super::workbench::WorkbenchStatus::Info(ref msg)
            if msg.contains("Identity Image Script")
    ));
}

#[test]
fn test_workbench_image_errors_surface_inline() {
    let (mut app, _notify_tx, dir) = test_app_with_channels();
    let id = app
        .db
        .insert_image(2, 2, b"not a valid png")
        .unwrap()
        .unwrap();
    app.refresh_items();
    let item = app
        .items
        .iter()
        .find(|i| i.id == id)
        .expect("inserted image")
        .clone();
    app.open_workbench_for_item(&item, false);
    let ctx = egui::Context::default();

    app.run_workbench_image_transform(id, crate::image_transform::ImageTransform::Grayscale, &ctx);
    assert_eq!(app.workbench.steps.len(), 1);
    assert!(matches!(
        app.workbench.status,
        super::workbench::WorkbenchStatus::Error(_)
    ));

    // Missing image script also reports inline rather than silently failing.
    app.run_workbench_image_script(id, "missing.rhai", &ctx);
    assert_eq!(app.workbench.steps.len(), 1);
    assert!(matches!(
        app.workbench.status,
        super::workbench::WorkbenchStatus::Error(ref msg) if msg.contains("missing.rhai")
    ));

    // Script execution errors surface inline with the script name.
    let transforms = dir.path().join("transforms");
    std::fs::create_dir_all(&transforms).unwrap();
    std::fs::write(
        transforms.join("failing_image_script.rhai"),
        r#"// @name: Failing Image Script
// @category: Custom
// @tooltip: Always fails
fn transform_image(img) {
    throw "boom";
}
"#,
    )
    .unwrap();
    app.script_registry = crate::script::ScriptRegistry::load_from_data_dir(dir.path());
    let valid_png = crate::media::rgba_to_png(1, 1, &[0, 0, 0, 255]).unwrap();
    let valid_id = app.db.insert_image(1, 1, &valid_png).unwrap().unwrap();
    app.refresh_items();
    let valid_item = app
        .items
        .iter()
        .find(|i| i.id == valid_id)
        .expect("inserted valid image")
        .clone();
    app.open_workbench_for_item(&valid_item, false);
    app.run_workbench_image_script(valid_id, "failing_image_script.rhai", &ctx);
    assert_eq!(app.workbench.steps.len(), 1);
    assert!(app.workbench.is_image_stage());
    assert!(matches!(
        app.workbench.status,
        super::workbench::WorkbenchStatus::Error(ref msg)
            if msg.contains("Failing Image Script")
    ));
}

#[test]
fn test_show_window_snaps_scroll_to_top_without_animated_scroll_to_selected() {
    let (mut app, notify_tx, _dir) = test_app_with_channels();
    app.selected_index = 5;
    notify_tx.send(()).unwrap();

    let ctx = egui::Context::default();
    app.show_window(&ctx);

    assert_eq!(app.selected_index, 0);
    assert_eq!(app.pending_scroll, super::PendingHistoryScroll::SnapToTop);

    let raw_input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(660.0, 580.0),
        )),
        ..Default::default()
    };
    let mut out = ctx.run_ui(raw_input, |ui| {
        let ctx = ui.ctx().clone();
        egui::CentralPanel::default().show(ui, |ui| {
            app.render_items_scroll_area(ui, &[], &ctx, true);
        });
    });
    out.textures_delta.clear();

    assert_eq!(app.pending_scroll, super::PendingHistoryScroll::None);
}
