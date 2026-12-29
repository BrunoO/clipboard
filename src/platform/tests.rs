use super::paste::{
    paste_next_worker_loop, paste_worker_loop, PasteNextExecutor, PasteRequest, PasteWorker,
};
use super::window::format_panic_error_dialog_message;
use super::*;

#[test]
fn test_hide_on_blur_platform_policy() {
    if cfg!(target_os = "linux") {
        assert!(!default_hide_on_blur());
        assert!(!supports_hide_on_blur(false));
        assert!(!supports_window_hiding(false));
        assert!(supports_hide_on_blur(true));
        assert!(supports_window_hiding(true));
        assert!(!effective_start_hidden(true, false));
        assert!(effective_start_hidden(true, true));
        assert!(!effective_start_hidden(false, true));
        assert!(should_rescue_hidden_window(false, false));
        assert!(!should_rescue_hidden_window(false, true));
        assert!(!should_rescue_hidden_window(true, false));
    } else if cfg!(target_os = "windows") {
        assert!(!default_hide_on_blur());
        assert!(supports_hide_on_blur(false));
        assert!(supports_window_hiding(false));
        assert!(supports_hide_on_blur(true));
        assert!(supports_window_hiding(true));
        assert!(effective_start_hidden(true, false));
        assert!(!should_rescue_hidden_window(false, false));
    } else if cfg!(target_os = "macos") {
        assert!(default_hide_on_blur());
        assert!(supports_hide_on_blur(false));
        assert!(supports_window_hiding(false));
        assert!(supports_hide_on_blur(true));
        assert!(supports_window_hiding(true));
        assert!(effective_start_hidden(true, false));
        assert!(!should_rescue_hidden_window(false, false));
    }
}

#[test]
fn test_platform_capture_and_restore_no_panic() {
    // Calling capture and restore should never panic on any platform
    capture_active_window();
    restore_focus_and_paste(false, false, 120);
    let _ = is_app_active();
    let _ = is_clipboard_concealed();
    let _ = take_reopen_requested();
    hide_application();
    order_front_main_window();
    setup_reopen_observer();
}

#[test]
fn test_concealed_marker_support_matches_ui_limitation() {
    let support = concealed_marker_support();
    let limitation = concealed_marker_limitation();

    assert_eq!(
        support == ConcealedMarkerSupport::DetectOnly,
        limitation.is_some()
    );

    if cfg!(target_os = "macos") || cfg!(target_os = "windows") {
        assert_eq!(support, ConcealedMarkerSupport::DetectAndEmit);
        assert!(limitation.is_none());
    } else {
        assert_eq!(support, ConcealedMarkerSupport::DetectOnly);
        assert!(limitation.is_some_and(|text| text.contains("cannot advertise")));
    }
}

#[test]
fn test_windows_concealed_marker_decision_helper() {
    assert!(!windows_concealed_detected(false, false, false));
    assert!(windows_concealed_detected(true, false, false));
    assert!(windows_concealed_detected(false, true, false));
    assert!(windows_concealed_detected(false, false, true));
    assert!(windows_concealed_detected(true, true, true));
}

#[test]
fn test_windows_concealed_marker_format_names() {
    assert_eq!(
        WINDOWS_CONCEALED_DETECT_FORMATS,
        [
            "ExcludeClipboardContentFromMonitorProcessing",
            "Clipboard Viewer Ignore",
            "CanIncludeInClipboardHistory",
        ]
    );
    assert_eq!(
        WINDOWS_CONCEALED_EMIT_FORMATS,
        [
            "ExcludeClipboardContentFromMonitorProcessing",
            "CanIncludeInClipboardHistory",
            "CanUploadClipboardContentToCloud",
        ]
    );
}

#[test]
fn test_windows_rdp_client_exe_matching() {
    assert_eq!(
        extract_exe_basename(r"C:\Windows\System32\mstsc.exe"),
        Some("mstsc.exe")
    );
    assert_eq!(extract_exe_basename("msrdc.exe"), Some("msrdc.exe"));
    assert_eq!(extract_exe_basename(""), None);

    assert!(is_windows_rdp_client_exe("mstsc.exe"));
    assert!(is_windows_rdp_client_exe("MSTSC.EXE"));
    assert!(is_windows_rdp_client_exe("msrdc.exe"));
    assert!(is_windows_rdp_client_exe("wfica32.exe"));
    assert!(is_windows_rdp_client_exe("vmware-view.exe"));
    assert!(!is_windows_rdp_client_exe("1Password.exe"));
    assert!(!is_windows_rdp_client_exe("KeePassXC.exe"));
    assert!(!is_windows_rdp_client_exe("Bitwarden.exe"));
}

#[test]
fn test_windows_concealed_decision_with_rdp_exemption() {
    let none = WindowsConcealedMarkers {
        exclude: false,
        ignore: false,
        history_zero: false,
    };
    let exclude_only = WindowsConcealedMarkers {
        exclude: true,
        ignore: false,
        history_zero: false,
    };
    let exclude_and_history = WindowsConcealedMarkers {
        exclude: true,
        ignore: false,
        history_zero: true,
    };

    // No concealed markers -> always NotConcealed
    assert_eq!(
        windows_concealed_decision(none, Some("1Password.exe"), true),
        ConcealedCheck::NotConcealed
    );

    // Password manager with concealed marker -> always Skip even when allow_rdp_concealed is true
    assert!(matches!(
        windows_concealed_decision(exclude_only, Some("KeePassXC.exe"), true),
        ConcealedCheck::Skip { ref reason }
            if reason.contains("exclude=true") && reason.contains("owner=KeePassXC.exe")
    ));

    // Unknown owner with concealed marker -> Skip (fail closed)
    assert!(matches!(
        windows_concealed_decision(exclude_only, None, true),
        ConcealedCheck::Skip { ref reason } if reason.contains("owner=unknown")
    ));

    // RDP client with allow_rdp_concealed = true -> AllowRdp
    assert!(matches!(
        windows_concealed_decision(exclude_and_history, Some("mstsc.exe"), true),
        ConcealedCheck::AllowRdp { ref reason }
            if reason.contains("exclude=true")
                && reason.contains("history_zero=true")
                && reason.contains("owner=mstsc.exe")
    ));

    // RDP client with allow_rdp_concealed = false -> Skip
    assert!(matches!(
        windows_concealed_decision(exclude_only, Some("mstsc.exe"), false),
        ConcealedCheck::Skip { ref reason } if reason.contains("owner=mstsc.exe")
    ));
}

#[test]
fn test_paste_next_worker_executes_ten_rapid_jobs_in_order() {
    struct MockExecutor {
        recorded: Vec<(u64, String)>,
    }
    impl PasteNextExecutor for MockExecutor {
        fn execute_job(&mut self, job: PasteNextJob) -> PasteNextOutcome {
            let text = match job.payload {
                PasteNextPayload::Text { text, .. } => text.to_string(),
                PasteNextPayload::Image { .. } => "image".to_string(),
            };
            self.recorded.push((job.seq, text));
            PasteNextOutcome::Pasted { seq: job.seq }
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let db = crate::db::Database::open(&dir.path().join("mock_pn.db"), &"11".repeat(32)).unwrap();
    let ctx = eframe::egui::Context::default();

    let (tx, rx) = std::sync::mpsc::channel::<PasteNextJob>();
    let (outcome_tx, outcome_rx) = crossbeam_channel::unbounded::<PasteNextOutcome>();

    for seq in 1..=10_u64 {
        tx.send(PasteNextJob {
            seq,
            payload: PasteNextPayload::Text {
                text: zeroize::Zeroizing::new(format!("item-{seq}")),
                conceal: false,
                formats: ClipboardFormats::default(),
            },
            settle_ms: 20,
            release_modifiers: global_hotkey::hotkey::Modifiers::empty(),
            db: db.clone(),
            ctx: ctx.clone(),
        })
        .unwrap();
    }
    drop(tx);

    let mut mock = MockExecutor {
        recorded: Vec::new(),
    };
    paste_next_worker_loop(&rx, &outcome_tx, &mut mock);

    let expected_recorded: Vec<(u64, String)> =
        (1..=10_u64).map(|i| (i, format!("item-{i}"))).collect();
    assert_eq!(mock.recorded, expected_recorded);

    let outcomes: Vec<PasteNextOutcome> = outcome_rx.try_iter().collect();
    let expected_outcomes: Vec<PasteNextOutcome> = (1..=10_u64)
        .map(|seq| PasteNextOutcome::Pasted { seq })
        .collect();
    assert_eq!(outcomes, expected_outcomes);
}

#[test]
fn test_uipi_should_skip_paste_fails_closed() {
    assert!(!uipi_should_skip_paste(0, None, 0x2000));
    assert!(uipi_should_skip_paste(42, None, 0x2000));
    assert!(!uipi_should_skip_paste(42, Some(0x2000), 0x2000));
    assert!(uipi_should_skip_paste(42, Some(0x3000), 0x2000));
    assert!(!uipi_should_skip_paste(42, Some(0x1000), 0x2000));
}

#[cfg(target_os = "linux")]
#[test]
fn test_linux_mark_clipboard_concealed_runs_explicit_noop() {
    super::linux::reset_mark_called();
    mark_clipboard_concealed();
    assert!(super::linux::mark_called());
}

#[test]
fn test_paste_worker_shutdown_joins_and_is_idempotent() {
    let (tx, rx) = std::sync::mpsc::channel::<PasteRequest>();
    let handle = std::thread::Builder::new()
        .name("test-focus-paste-worker".to_string())
        .spawn(move || paste_worker_loop(&rx))
        .unwrap();
    let worker = PasteWorker {
        sender: std::sync::Mutex::new(Some(tx)),
        handle: std::sync::Mutex::new(Some(handle)),
    };

    worker.send(PasteRequest {
        restore_focus: false,
        auto_paste: false,
        auto_paste_delay_ms: 0,
    });
    worker.shutdown();
    worker.shutdown();

    assert!(worker
        .sender
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_none());
    assert!(worker
        .handle
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_none());
}

#[test]
fn test_image_ocr_helpers_do_not_panic() {
    let _ = supports_image_ocr();
    let res = extract_text_from_png(&[]);
    assert!(res.is_err());
}

#[test]
fn test_should_minimize_on_hide_decision() {
    use super::should_minimize_on_hide;

    // Tray icon live, minimize setting false -> hide to tray (false)
    assert!(!should_minimize_on_hide(true, false));

    // Tray icon live, minimize setting true -> minimize to taskbar (true)
    assert!(should_minimize_on_hide(true, true));

    // No live tray, minimize setting false -> fallback minimize to taskbar (true)
    assert!(should_minimize_on_hide(false, false));

    // No live tray, minimize setting true -> minimize to taskbar (true)
    assert!(should_minimize_on_hide(false, true));
}

#[test]
fn test_configure_wgpu_options_defaults() {
    let backends = super::window::default_wgpu_backends();
    #[cfg(target_os = "windows")]
    assert_eq!(backends, eframe::wgpu::Backends::DX12);
    #[cfg(not(target_os = "windows"))]
    assert!(backends.contains(eframe::wgpu::Backends::PRIMARY));

    let config = super::configure_wgpu_options();
    assert_eq!(
        config.surface,
        eframe::egui_wgpu::SurfaceConfig::LOW_LATENCY,
        "lightweight GUI should use one queued frame to minimize summon latency"
    );
    match config.wgpu_setup {
        eframe::egui_wgpu::WgpuSetup::CreateNew(create_new) => {
            if std::env::var_os("WGPU_POWER_PREF").is_none() {
                assert_eq!(
                    create_new.power_preference,
                    eframe::wgpu::PowerPreference::LowPower
                );
            }
            if std::env::var_os("WGPU_BACKEND").is_none() {
                assert_eq!(create_new.instance_descriptor.backends, backends);
            }
        }
        eframe::egui_wgpu::WgpuSetup::Existing(_) => {
            panic!("Expected WgpuSetup::CreateNew from configure_wgpu_options");
        }
    }
}

#[test]
fn test_discover_windows_shell_history_sources() {
    let dir = tempfile::tempdir().unwrap();
    let appdata = dir.path().join("Roaming");
    let psreadline = appdata
        .join("Microsoft")
        .join("Windows")
        .join("PowerShell")
        .join("PSReadLine");
    std::fs::create_dir_all(&psreadline).unwrap();
    std::fs::write(
        psreadline.join("ConsoleHost_history.txt"),
        "Get-Process\r\n",
    )
    .unwrap();
    std::fs::write(
        psreadline.join("Visual Studio Code Host_history.txt"),
        "cargo test\r\n",
    )
    .unwrap();
    std::fs::write(psreadline.join("notes.txt"), "ignored").unwrap();

    let home = dir.path().join("UserHome");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join(".bash_history"), "git status\n").unwrap();

    let sources = super::discover_windows_shell_history_sources(Some(&appdata), Some(&home));
    assert_eq!(sources.len(), 3);
    assert_eq!(
        sources[0].path.file_name().and_then(|n| n.to_str()),
        Some("ConsoleHost_history.txt")
    );
    assert_eq!(
        sources[0].format,
        crate::shell_history::HistoryFormat::PowerShell
    );
    assert_eq!(
        sources[1].path.file_name().and_then(|n| n.to_str()),
        Some("Visual Studio Code Host_history.txt")
    );
    assert_eq!(
        sources[1].format,
        crate::shell_history::HistoryFormat::PowerShell
    );
    assert_eq!(
        sources[2].path.file_name().and_then(|n| n.to_str()),
        Some(".bash_history")
    );
    assert_eq!(sources[2].format, crate::shell_history::HistoryFormat::Bash);
}

fn test_item(kind: crate::db::ItemKind, content: &str) -> crate::db::ClipboardItem {
    crate::db::ClipboardItem {
        id: 1,
        created_at: "2026-12-01 20:45:00".to_string(),
        ..crate::test_support::item(kind, content)
    }
}

#[test]
fn test_suggested_drag_filename_per_kind_and_language() {
    let now = jiff::civil::date(2026, 12, 1).at(20, 45, 9, 0);
    assert_eq!(
        suggested_drag_filename(crate::db::ItemKind::Text, None, false, now, "webloc"),
        "clipboard-text-20261201-204509.txt"
    );
    assert_eq!(
        suggested_drag_filename(
            crate::db::ItemKind::Code,
            Some(crate::code::CodeLanguage::Rust),
            false,
            now,
            "webloc"
        ),
        "clipboard-snippet-20261201-204509.rs"
    );
    assert_eq!(
        suggested_drag_filename(
            crate::db::ItemKind::Code,
            Some(crate::code::CodeLanguage::Json),
            false,
            now,
            "url"
        ),
        "clipboard-snippet-20261201-204509.json"
    );
    assert_eq!(
        suggested_drag_filename(
            crate::db::ItemKind::Code,
            Some(crate::code::CodeLanguage::Dax),
            false,
            now,
            "url"
        ),
        "clipboard-snippet-20261201-204509.dax"
    );
    assert_eq!(
        suggested_drag_filename(
            crate::db::ItemKind::Code,
            Some(crate::code::CodeLanguage::PowerQuery),
            false,
            now,
            "url"
        ),
        "clipboard-snippet-20261201-204509.pq"
    );
    assert_eq!(
        suggested_drag_filename(crate::db::ItemKind::Code, None, false, now, "url"),
        "clipboard-snippet-20261201-204509.txt"
    );
    assert_eq!(
        suggested_drag_filename(crate::db::ItemKind::Url, None, true, now, "webloc"),
        "clipboard-link-20261201-204509.webloc"
    );
    assert_eq!(
        suggested_drag_filename(crate::db::ItemKind::Url, None, true, now, "url"),
        "clipboard-link-20261201-204509.url"
    );
    assert_eq!(
        suggested_drag_filename(crate::db::ItemKind::Url, None, false, now, "webloc"),
        "clipboard-link-20261201-204509.txt"
    );
    assert_eq!(
        suggested_drag_filename(crate::db::ItemKind::Color, None, false, now, "url"),
        "clipboard-color-20261201-204509.txt"
    );
    assert_eq!(
        suggested_drag_filename(crate::db::ItemKind::Image, None, false, now, "url"),
        "clipboard-image-20261201-204509.png"
    );
}

#[test]
fn test_bookmark_builders_escape_and_reject_unsafe_schemes() {
    let ok_url = url::Url::parse("https://example.com/path?a=1&b=2#tag='x'").unwrap();
    let webloc = String::from_utf8(build_macos_webloc(&ok_url).unwrap()).unwrap();
    assert!(webloc.contains("<key>URL</key>"));
    assert!(webloc.contains("https://example.com/path?a=1&amp;b=2#tag=&apos;x&apos;"));
    assert!(!webloc.contains("&b="));

    let win_url = String::from_utf8(build_windows_url_shortcut(&ok_url).unwrap()).unwrap();
    assert_eq!(
        win_url,
        "[InternetShortcut]\r\nURL=https://example.com/path?a=1&b=2#tag='x'\r\n"
    );

    let file_url = url::Url::parse("file:///etc/passwd").unwrap();
    assert_eq!(build_macos_webloc(&file_url), Err(DragError::InvalidUrl));
    assert_eq!(
        build_windows_url_shortcut(&file_url),
        Err(DragError::InvalidUrl)
    );

    let js_url = url::Url::parse("javascript:alert(1)").unwrap();
    assert_eq!(build_macos_webloc(&js_url), Err(DragError::InvalidUrl));
    assert_eq!(
        build_windows_url_shortcut(&js_url),
        Err(DragError::InvalidUrl)
    );
}

#[test]
fn test_build_drag_payload_blocks_secrets_and_validates_images() {
    let now = jiff::civil::date(2026, 12, 1).at(20, 45, 9, 0);

    let secret = test_item(crate::db::ItemKind::Secret, "super-secret-value");
    assert!(!is_item_draggable(secret.kind));
    assert_eq!(
        build_drag_payload(&secret, None, ClipboardFormats::default(), now),
        Err(DragError::SecretBlocked)
    );

    let img_item = test_item(crate::db::ItemKind::Image, "");
    assert!(is_item_draggable(img_item.kind));
    assert_eq!(
        build_drag_payload(&img_item, None, ClipboardFormats::default(), now),
        Err(DragError::MissingImageData)
    );
    assert_eq!(
        build_drag_payload(
            &img_item,
            Some(Vec::new()),
            ClipboardFormats::default(),
            now
        ),
        Err(DragError::MissingImageData)
    );

    let png = vec![0x89, b'P', b'N', b'G'];
    let img_payload = build_drag_payload(
        &img_item,
        Some(png.clone()),
        ClipboardFormats::default(),
        now,
    )
    .unwrap();
    assert_eq!(img_payload.kind, DragPayloadKind::Image);
    assert_eq!(
        img_payload.suggested_filename,
        "clipboard-image-20261201-204509.png"
    );
    assert_eq!(img_payload.file_bytes, png);
    assert_eq!(img_payload.png_bytes, Some(png));
    assert!(img_payload.formats.is_empty());

    let text_item = test_item(crate::db::ItemKind::Text, "  keep whitespace \n");
    let text_payload =
        build_drag_payload(&text_item, None, ClipboardFormats::default(), now).unwrap();
    assert_eq!(text_payload.kind, DragPayloadKind::Text);
    assert_eq!(text_payload.file_bytes, b"  keep whitespace \n");
    assert_eq!(text_payload.text.as_deref(), Some("  keep whitespace \n"));
    assert!(text_payload.formats.is_empty());

    // Valid stored formats ride along; invalid ones are dropped defensively.
    let formats = ClipboardFormats {
        rtf: Some(br"{\rtf1\ansi styled}".to_vec()),
        html: Some(b"<b>styled</b>".to_vec()),
    };
    let formatted_payload = build_drag_payload(&text_item, None, formats.clone(), now).unwrap();
    assert_eq!(formatted_payload.formats, formats);

    let invalid_formats = ClipboardFormats {
        rtf: Some(b"not rtf".to_vec()),
        html: Some(b"<b>kept</b>".to_vec()),
    };
    let sanitized_payload = build_drag_payload(&text_item, None, invalid_formats, now).unwrap();
    assert_eq!(sanitized_payload.formats.rtf, None);
    assert_eq!(
        sanitized_payload.formats.html.as_deref(),
        Some(b"<b>kept</b>".as_slice())
    );
}

#[test]
fn test_rgba_to_cf_dib_bottom_up_bgra_and_bounds() {
    // 2x2 RGBA: top row = [Red, Green], bottom row = [Blue, White]
    let rgba = [
        255, 0, 0, 255, // (0,0) red
        0, 255, 0, 255, // (1,0) green
        0, 0, 255, 255, // (0,1) blue
        255, 255, 255, 128, // (1,1) translucent white
    ];
    let dib = rgba_to_cf_dib(2, 2, &rgba).unwrap();
    assert_eq!(dib.len(), 40 + 16);
    // Header: biSize=40, biWidth=2, biHeight=2, biPlanes=1, biBitCount=32
    assert_eq!(u32::from_le_bytes(dib[0..4].try_into().unwrap()), 40);
    assert_eq!(i32::from_le_bytes(dib[4..8].try_into().unwrap()), 2);
    assert_eq!(i32::from_le_bytes(dib[8..12].try_into().unwrap()), 2);
    assert_eq!(u16::from_le_bytes(dib[12..14].try_into().unwrap()), 1);
    assert_eq!(u16::from_le_bytes(dib[14..16].try_into().unwrap()), 32);
    // Bottom-up row 0 in DIB = source row 1: Blue (B=255,G=0,R=0,A=255), White
    assert_eq!(&dib[40..44], &[255, 0, 0, 255]);
    assert_eq!(&dib[44..48], &[255, 255, 255, 128]);
    // Bottom-up row 1 in DIB = source row 0: Red (B=0,G=0,R=255,A=255), Green
    assert_eq!(&dib[48..52], &[0, 0, 255, 255]);
    assert_eq!(&dib[52..56], &[0, 255, 0, 255]);

    assert!(rgba_to_cf_dib(0, 2, &[]).is_err());
    assert!(rgba_to_cf_dib(2, 2, &[0; 4]).is_err());
}

#[test]
fn test_rgba_to_cf_dibv5_declares_alpha_and_bottom_up_bgra() {
    let rgba = [
        255, 0, 0, 128, // top row: translucent red
        0, 0, 255, 255, // bottom row: opaque blue
    ];
    let dibv5 = rgba_to_cf_dibv5(1, 2, &rgba).unwrap();
    assert_eq!(dibv5.len(), 124 + rgba.len());
    assert_eq!(u32::from_le_bytes(dibv5[0..4].try_into().unwrap()), 124);
    assert_eq!(i32::from_le_bytes(dibv5[4..8].try_into().unwrap()), 1);
    assert_eq!(i32::from_le_bytes(dibv5[8..12].try_into().unwrap()), 2);
    assert_eq!(u16::from_le_bytes(dibv5[12..14].try_into().unwrap()), 1);
    assert_eq!(u16::from_le_bytes(dibv5[14..16].try_into().unwrap()), 32);
    assert_eq!(u32::from_le_bytes(dibv5[16..20].try_into().unwrap()), 3); // BI_BITFIELDS
    assert_eq!(
        u32::from_le_bytes(dibv5[40..44].try_into().unwrap()),
        0x00ff_0000
    );
    assert_eq!(
        u32::from_le_bytes(dibv5[44..48].try_into().unwrap()),
        0x0000_ff00
    );
    assert_eq!(
        u32::from_le_bytes(dibv5[48..52].try_into().unwrap()),
        0x0000_00ff
    );
    assert_eq!(
        u32::from_le_bytes(dibv5[52..56].try_into().unwrap()),
        0xff00_0000
    );
    assert_eq!(
        u32::from_le_bytes(dibv5[56..60].try_into().unwrap()),
        0x7352_4742
    );
    // Bottom-up order: opaque blue first, then translucent red, both BGRA.
    assert_eq!(&dibv5[124..128], &[255, 0, 0, 255]);
    assert_eq!(&dibv5[128..132], &[0, 0, 255, 128]);

    assert!(rgba_to_cf_dibv5(0, 2, &[]).is_err());
    assert!(rgba_to_cf_dibv5(1, 2, &[0; 4]).is_err());
}

#[cfg(not(target_os = "windows"))]
#[test]
fn test_self_clipboard_settle_window_is_inactive_off_windows() {
    record_self_clipboard_write();
    assert!(!in_self_clipboard_write_settle_window());
}

#[test]
fn test_build_drag_payload_url_and_files_and_png_bounds() {
    let now = jiff::civil::date(2026, 12, 1).at(20, 45, 9, 0);

    let files_item = test_item(crate::db::ItemKind::Files, r#"["file:///tmp/a.txt"]"#);
    assert!(!is_item_draggable(files_item.kind));
    assert_eq!(
        build_drag_payload(&files_item, None, ClipboardFormats::default(), now),
        Err(DragError::UnsupportedKind)
    );

    let url_item = test_item(crate::db::ItemKind::Url, "https://example.com/docs");
    assert!(is_item_draggable(url_item.kind));
    let url_payload =
        build_drag_payload(&url_item, None, ClipboardFormats::default(), now).unwrap();
    assert_eq!(url_payload.kind, DragPayloadKind::Url);
    assert_eq!(url_payload.url.as_deref(), Some("https://example.com/docs"));
    assert_eq!(
        url_payload.text.as_deref(),
        Some("https://example.com/docs")
    );
    assert!(String::from_utf8(url_payload.file_bytes)
        .unwrap()
        .contains("https://example.com/docs"));

    let bad_url_item = test_item(crate::db::ItemKind::Url, "not-a-valid-url");
    let fallback_payload =
        build_drag_payload(&bad_url_item, None, ClipboardFormats::default(), now).unwrap();
    assert_eq!(fallback_payload.kind, DragPayloadKind::Text);
    assert_eq!(
        fallback_payload.suggested_filename,
        "clipboard-link-20261201-204509.txt"
    );
    assert_eq!(fallback_payload.url, None);

    let valid_png = crate::media::rgba_to_png(2, 2, &[255; 16]).unwrap();
    assert!(crate::media::png_header_within_bounds(&valid_png));
    assert!(!crate::media::png_header_within_bounds(b"not a png"));
}

#[test]
fn test_format_windows_run_command_quoting_and_validation() {
    let cmd =
        format_windows_run_command(r"C:\Users\Alice\AppData\Local\Programs\CipherClipboard.exe")
            .unwrap();
    assert_eq!(
        cmd,
        r#""C:\Users\Alice\AppData\Local\Programs\CipherClipboard.exe" --autostart"#
    );

    let spaced = format_windows_run_command(r"C:\Program Files\CipherClipboard\app.exe").unwrap();
    assert_eq!(
        spaced,
        r#""C:\Program Files\CipherClipboard\app.exe" --autostart"#
    );

    assert!(format_windows_run_command("").is_err());
    assert!(format_windows_run_command("bad\0path").is_err());
    assert!(format_windows_run_command("bad\npath").is_err());
    assert!(format_windows_run_command("bad\"path").is_err());
}

#[test]
fn test_is_windows_startup_approved_disabled() {
    let enabled = [0x02, 0x00, 0x00, 0x00, 0, 0, 0, 0, 0, 0, 0, 0];
    let disabled = [0x03, 0x00, 0x00, 0x00, 0x10, 0x20, 0x30, 0x40, 0, 0, 0, 0];
    assert!(!is_windows_startup_approved_disabled(&enabled));
    assert!(is_windows_startup_approved_disabled(&disabled));
    assert!(!is_windows_startup_approved_disabled(&[]));
    assert!(!is_windows_startup_approved_disabled(&[0x03; 11]));
}

#[test]
fn test_format_macos_launch_agent_plist_escapes_xml() {
    let plist =
        format_macos_launch_agent_plist("/Applications/R&D <Test>'s \"App\"/CipherClipboard")
            .unwrap();
    assert!(plist.contains("<string>com.cipherclipboard.app</string>"));
    assert!(plist.contains(
        "<string>/Applications/R&amp;D &lt;Test&gt;&apos;s &quot;App&quot;/CipherClipboard</string>"
    ));
    assert!(plist.contains("<string>--autostart</string>"));
    assert!(plist.contains("<key>RunAtLoad</key>"));
    assert!(plist.contains("<true/>"));
    assert!(plist.contains("<string>Interactive</string>"));

    assert!(format_macos_launch_agent_plist("").is_err());
    assert!(format_macos_launch_agent_plist("/tmp/bad\npath").is_err());
}

#[test]
fn test_format_linux_autostart_desktop_escapes_exec() {
    let desktop =
        format_linux_autostart_desktop(r#"/opt/my $app "100%" `test`\bin/CipherClipboard"#)
            .unwrap();
    assert!(desktop.contains("[Desktop Entry]"));
    assert!(desktop
        .contains(r#"Exec="/opt/my \$app \"100%%\" \`test\`\\bin/CipherClipboard" --autostart"#));
    assert!(desktop.contains("X-GNOME-Autostart-enabled=true"));

    assert!(format_linux_autostart_desktop("").is_err());
    assert!(format_linux_autostart_desktop("/opt/bad\rpath").is_err());
}

#[test]
fn test_detect_temporary_exe_warning() {
    let tmp = std::path::Path::new("/tmp/test-temp-dir");
    assert!(detect_temporary_exe_warning(
        std::path::Path::new(
            "/Volumes/CipherClipboard/CipherClipboard.app/Contents/MacOS/CipherClipboard"
        ),
        Some(tmp),
    )
    .is_some());
    assert!(detect_temporary_exe_warning(
        std::path::Path::new("/tmp/test-temp-dir/CipherClipboard.exe"),
        Some(tmp),
    )
    .is_some());
    assert!(detect_temporary_exe_warning(
        std::path::Path::new("/Applications/CipherClipboard.app/Contents/MacOS/CipherClipboard"),
        Some(tmp),
    )
    .is_none());
}

#[test]
fn test_write_file_atomically_creates_and_replaces_without_leftover_tmp() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("nested").join("autostart.plist");
    write_file_atomically(&target, "first").unwrap();
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "first");

    write_file_atomically(&target, "second").unwrap();
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "second");

    let entries: Vec<_> = std::fs::read_dir(target.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0], "autostart.plist");
}

#[test]
fn test_remap_msix_local_app_data_path() {
    let local_app_data: std::path::PathBuf = ["C:", "Users", "Alice", "AppData", "Local"]
        .iter()
        .collect();
    let pfn = "12345BrunoO.CipherClipboard_abc123def456";

    let log_path = local_app_data.join("cipherclipboard").join("app.log");
    let expected_log = local_app_data
        .join("Packages")
        .join(pfn)
        .join("LocalCache")
        .join("Local")
        .join("cipherclipboard")
        .join("app.log");
    assert_eq!(
        remap_msix_local_app_data_path(&log_path, &local_app_data, pfn),
        expected_log
    );

    // Case-insensitive prefix match (Windows paths).
    let lower_scripts: std::path::PathBuf = [
        "c:",
        "users",
        "alice",
        "appdata",
        "local",
        "cipherclipboard",
        "transforms",
    ]
    .iter()
    .collect();
    let expected_scripts = local_app_data
        .join("Packages")
        .join(pfn)
        .join("LocalCache")
        .join("Local")
        .join("cipherclipboard")
        .join("transforms");
    assert_eq!(
        remap_msix_local_app_data_path(&lower_scripts, &local_app_data, pfn),
        expected_scripts
    );

    // Idempotent when already inside `Packages\...`.
    assert_eq!(
        remap_msix_local_app_data_path(&expected_log, &local_app_data, pfn),
        expected_log
    );

    // Unrelated paths outside `%LOCALAPPDATA%` stay untouched.
    let other: std::path::PathBuf = ["D:", "Work", "notes.txt"].iter().collect();
    assert_eq!(
        remap_msix_local_app_data_path(&other, &local_app_data, pfn),
        other
    );

    // Empty package family name leaves path untouched.
    assert_eq!(
        remap_msix_local_app_data_path(&log_path, &local_app_data, ""),
        log_path
    );
}

#[test]
fn test_format_panic_error_dialog_message_uses_resolved_log_path() {
    let custom_log: std::path::PathBuf = ["tmp", "cipherclipboard", "app.log"].iter().collect();
    let msg = format_panic_error_dialog_message("boom", Some(&custom_log));
    assert!(msg.contains("boom"));
    assert!(msg.contains(&resolve_user_visible_path(&custom_log).display().to_string()));
    assert!(!msg.contains("%LOCALAPPDATA%"));

    let fallback = format_panic_error_dialog_message("boom", None);
    assert!(fallback.contains("%LOCALAPPDATA%\\cipherclipboard\\app.log"));
}
