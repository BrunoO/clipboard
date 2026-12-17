use super::*;

fn sample_image_item(
    ocr_text: Option<&str>,
    ocr_looks_secret: bool,
    qr_payloads: Vec<String>,
) -> ClipboardItem {
    ClipboardItem {
        id: 1,
        content: String::new(),
        created_at: String::new(),
        ocr_text: ocr_text.map(str::to_string),
        ocr_looks_secret,
        qr_payloads,
        ..crate::test_support::image_item(100, 100)
    }
}

#[test]
fn test_format_ocr_snippet_collapses_whitespace_and_truncates() {
    let raw = "  Line 1\n\tLine   2\r\nLine 3\u{FE0F}  ";
    assert_eq!(
        ClipboardApp::format_ocr_snippet(raw, "", 60).as_deref(),
        Some("Line 1 Line 2 Line 3")
    );

    let long = "alpha beta gamma delta epsilon zeta eta theta iota kappa";
    let truncated = ClipboardApp::format_ocr_snippet(long, "", 20).unwrap();
    assert!(truncated.ends_with('…'));
    assert_eq!(truncated.chars().count(), 21);
    assert!(truncated.starts_with("alpha beta gamma del"));
}

#[test]
fn test_format_ocr_snippet_centers_around_search_match() {
    let text = "File Edit View Go Run Terminal Help — Error: connection refused on port 5432";
    let snippet = ClipboardApp::format_ocr_snippet(text, "connection", 30).unwrap();
    assert!(snippet.starts_with('…'));
    assert!(snippet.contains("connection"));
}

#[test]
fn test_image_index_badge_suppresses_snippet_for_secrets_and_falls_back_for_qr() {
    let secret_img = sample_image_item(Some("super sensitive token text"), true, Vec::new());
    let secret_badge = ClipboardApp::image_index_badge_parts(&secret_img, "token").unwrap();
    assert!(secret_badge.is_warning);
    assert!(!secret_badge.is_ocr_snippet);
    assert_eq!(secret_badge.label, "Possible secret in extracted text");
    assert!(!secret_badge.label.contains("sensitive"));

    let qr_only = sample_image_item(None, false, vec!["https://example.com".to_string()]);
    let qr_badge = ClipboardApp::image_index_badge_parts(&qr_only, "text").unwrap();
    assert!(!qr_badge.is_warning);
    assert!(!qr_badge.is_ocr_snippet);
    assert_eq!(qr_badge.label, "Searchable text");

    let plain_ocr = sample_image_item(Some("Build succeeded in 1.2s"), false, Vec::new());
    let ocr_badge = ClipboardApp::image_index_badge_parts(&plain_ocr, "Build").unwrap();
    assert!(!ocr_badge.is_warning);
    assert!(ocr_badge.is_ocr_snippet);
    assert_eq!(ocr_badge.label, "Build succeeded in 1.2s");
}

#[test]
fn test_format_ocr_snippet_unicode_case_expansion() {
    let text = format!("{} İstanbul connection error", "İ".repeat(25));
    let snippet = ClipboardApp::format_ocr_snippet(&text, "connection", 30).unwrap();
    assert!(snippet.contains("connection"));
}

#[test]
fn test_ocr_snippet_budget_scales_with_width_and_side_by_side() {
    let narrow_stacked = ClipboardApp::ocr_snippet_char_budget(260.0, 32.0, false);
    let wide_stacked = ClipboardApp::ocr_snippet_char_budget(600.0, 32.0, false);
    let side_medium = ClipboardApp::ocr_snippet_char_budget(240.0, 140.0, true);
    let side_wide = ClipboardApp::ocr_snippet_char_budget(500.0, 160.0, true);

    assert!(narrow_stacked >= 60);
    assert!(wide_stacked > narrow_stacked);
    assert!(side_medium >= 150);
    assert!(side_wide > side_medium);
    assert!(side_wide <= 480);

    let long_ocr = "Line ".repeat(60);
    let img = sample_image_item(Some(&long_ocr), false, Vec::new());
    let short_badge = ClipboardApp::image_index_badge_parts_with_budget(&img, "", 60).unwrap();
    let wide_badge =
        ClipboardApp::image_index_badge_parts_with_budget(&img, "", side_wide).unwrap();
    assert!(wide_badge.label.chars().count() > short_badge.label.chars().count());
}

#[test]
fn test_minimal_image_preview_and_summary() {
    let wide = ClipboardApp::minimal_image_preview_size(Some(1920), Some(1080));
    assert!(wide.x <= 88.0 && wide.y <= 44.0);
    assert!(wide.x >= 16.0 && wide.y >= 16.0);

    let mut img = sample_image_item(Some("Hello\nWorld"), false, Vec::new());
    img.width = Some(640);
    img.height = Some(480);
    let summary = ClipboardApp::minimal_image_inline_summary(&img, "").unwrap();
    assert!(summary.contains("640"));
    assert!(summary.contains("Hello World"));
    assert!(!summary.contains('\n'));

    // Secret-looking OCR text must never leak into Minimal Mode inline summaries.
    let mut secret_img = sample_image_item(Some("sk-secret-token"), true, Vec::new());
    secret_img.width = Some(320);
    secret_img.height = Some(200);
    let secret_summary = ClipboardApp::minimal_image_inline_summary(&secret_img, "").unwrap();
    assert!(!secret_summary.contains("sk-secret-token"));
    assert!(secret_summary.contains("320"));
}

fn measure_card_content_height(item: &ClipboardItem, is_minimal: bool) -> f32 {
    let ctx = egui::Context::default();
    let mut height = 0.0_f32;
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(380.0, 600.0),
        )),
        ..Default::default()
    };
    let mode = crate::settings::InvisibleCharsMode::Off;
    let mut output = ctx.run_ui(raw, |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            let start_y = ui.cursor().min.y;
            match (is_minimal, item.kind) {
                (true, ItemKind::Url) => {
                    ClipboardApp::render_minimal_url(ui, &item.content, "", true, mode);
                }
                (true, ItemKind::Color) => {
                    ClipboardApp::render_minimal_color(ui, item, "", true);
                }
                (true, ItemKind::Secret) => {
                    ClipboardApp::render_minimal_secret(ui, &item.content, false, true, mode);
                }
                (true, ItemKind::Code) => {
                    ClipboardApp::render_minimal_code(ui, item, None, "", true, mode);
                }
                (true, _) => {
                    ClipboardApp::render_minimal_text(ui, &item.content, "", true, mode);
                }
                (false, ItemKind::Url) => {
                    let _ = ClipboardApp::render_url_content(ui, &item.content, "", true, mode);
                }
                (false, ItemKind::Color) => {
                    let _ = ClipboardApp::render_color_content(ui, item, "", true);
                }
                (false, ItemKind::Secret) => {
                    ClipboardApp::render_secret_content(ui, &item.content, false, true, mode);
                }
                (false, ItemKind::Code) => {
                    let _ = ClipboardApp::render_code_content(ui, item, None, "", true, mode);
                }
                (false, _) => {
                    ClipboardApp::render_text_content(ui, &item.content, "", true, mode);
                }
            }
            height = ui.cursor().min.y - start_y;
        });
    });
    output.textures_delta.clear();
    height
}

#[test]
fn test_minimal_mode_renders_compact_rows_across_kinds() {
    let items = [
        ClipboardItem {
            id: 1,
            notes: Some("Bookmark note".to_string()),
            ..crate::test_support::item(
                ItemKind::Url,
                "https://example.com/very/long/path/with/query?foo=bar&baz=qux",
            )
        },
        ClipboardItem {
            id: 2,
            ..crate::test_support::item(ItemKind::Color, "#3B82F6")
        },
        ClipboardItem {
            id: 3,
            ..crate::test_support::item(ItemKind::Secret, "super-secret-api-token-12345")
        },
        ClipboardItem {
            id: 4,
            ..crate::test_support::item(
                ItemKind::Code,
                "{\"a\":1,\"b\":2,\"c\":3,\"d\":4,\"e\":5,\"f\":6}",
            )
        },
        ClipboardItem {
            id: 5,
            notes: Some("Extra note line".to_string()),
            ..crate::test_support::item(
                ItemKind::Text,
                "Line 1 #ff0000\nLine 2 #00ff00\nLine 3 #0000ff\nLine 4",
            )
        },
    ];

    for item in &items {
        let minimal_h = measure_card_content_height(item, true);
        let full_h = measure_card_content_height(item, false);
        assert!(
            minimal_h < full_h,
            "Minimal height ({minimal_h}) should be strictly shorter than Full height ({full_h}) for {:?}",
            item.kind
        );
    }
}

#[test]
fn test_minimal_floating_overlay_adds_zero_vertical_height() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("test.db");
    let db = crate::db::Database::open(&db_path, "test_key_0123456789abcdef").unwrap();
    let item = ClipboardItem {
        id: 42,
        is_pinned: true,
        label: Some("Docs".to_string()),
        ..crate::test_support::item(ItemKind::Url, "https://example.com/some/path?x=1")
    };

    let measure_card = |is_selected: bool| -> f32 {
        let ctx = egui::Context::default();
        let mut texture_cache = ImageTextureCache::new();
        let mut code_meta_cache = std::collections::HashMap::new();
        let mut numeric_stats_cache = std::collections::HashMap::new();
        let qr_scan_results = std::collections::HashMap::new();
        let mut image_decode_budget = 4usize;
        let now = jiff::civil::date(2026, 12, 14).at(12, 0, 0, 0);
        let mut height = 0.0_f32;
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(380.0, 200.0),
            )),
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let start_y = ui.cursor().min.y;
                let mut render_ctx = CardRenderCtx {
                    db: &db,
                    ctx: &ctx,
                    texture_cache: &mut texture_cache,
                    code_meta_cache: &mut code_meta_cache,
                    numeric_stats_cache: &mut numeric_stats_cache,
                    qr_scan_results: &qr_scan_results,
                    image_decode_budget: &mut image_decode_budget,
                    search_query: "",
                    paste_next_badge: "Ctrl+Alt+V",
                    scripts: None,
                    invisible_chars_mode: crate::settings::InvisibleCharsMode::Off,
                };
                let state = ItemRenderState {
                    is_selected,
                    is_revealed: false,
                    is_dark: true,
                    is_minimal: true,
                    shortcut_num: Some(1),
                    should_scroll: false,
                    pulse_remaining: None,
                    now,
                    is_next_marker: false,
                    is_newest_item: true,
                    stack_mode: crate::app::StackMode::Lifo,
                    paste_next_enabled: true,
                    form_progress: None,
                    allow_drag: false,
                    show_source_app: false,
                    own_source_id: None,
                    duplicate_match: None,
                };
                let _ = ClipboardApp::render_item_card_inner(
                    ui,
                    &item,
                    &mut render_ctx,
                    state,
                    state.is_selected,
                );
                height = ui.cursor().min.y - start_y;
            });
        });
        output.textures_delta.clear();
        height
    };

    let unselected_h = measure_card(false);
    let selected_h = measure_card(true);
    assert!(
        (selected_h - unselected_h).abs() < 0.5,
        "Floating overlay should not grow row height on selection (unselected={unselected_h}, selected={selected_h})"
    );
    assert!(
        selected_h <= 28.0,
        "1-row Minimal card inner height should stay compact (got {selected_h})"
    );
}

#[test]
fn test_narrow_hovered_image_card_does_not_overflow_or_shift_on_hover() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = crate::db::Database::open(&dir.path().join("test.db"), "test_key_0123456789abcdef")
        .expect("test db");
    let item = ClipboardItem {
        id: 42,
        created_at: "2026-12-15T10:00:00".to_string(),
        ocr_text: Some("General OG OpenLab Grenoble Teams and channels".to_string()),
        source_app: Some("SnippingTool.exe".to_string()),
        ..crate::test_support::image_item(282, 185)
    };

    let measure = |show_action_bar: bool| -> egui::Rect {
        let ctx = egui::Context::default();
        let mut texture_cache = ImageTextureCache::new();
        let mut code_meta_cache = std::collections::HashMap::new();
        let mut numeric_stats_cache = std::collections::HashMap::new();
        let qr_scan_results = std::collections::HashMap::new();
        let mut image_decode_budget = 0usize;
        let now = jiff::civil::date(2026, 12, 15).at(10, 3, 0, 0);
        let mut min_rect = egui::Rect::NOTHING;
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(380.0, 400.0),
            )),
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let mut render_ctx = CardRenderCtx {
                            db: &db,
                            ctx: &ctx,
                            texture_cache: &mut texture_cache,
                            code_meta_cache: &mut code_meta_cache,
                            numeric_stats_cache: &mut numeric_stats_cache,
                            qr_scan_results: &qr_scan_results,
                            image_decode_budget: &mut image_decode_budget,
                            search_query: "",
                            paste_next_badge: "Ctrl+Alt+V",
                            scripts: None,
                            invisible_chars_mode: crate::settings::InvisibleCharsMode::Off,
                        };
                        let state = ItemRenderState {
                            is_selected: false,
                            is_revealed: false,
                            is_dark: false,
                            is_minimal: false,
                            shortcut_num: Some(1),
                            should_scroll: false,
                            pulse_remaining: None,
                            now,
                            is_next_marker: true,
                            is_newest_item: true,
                            stack_mode: crate::app::StackMode::Lifo,
                            paste_next_enabled: true,
                            form_progress: None,
                            allow_drag: false,
                            show_source_app: true,
                            own_source_id: None,
                            duplicate_match: Some(1),
                        };
                        let _ = ClipboardApp::render_item_card_inner(
                            ui,
                            &item,
                            &mut render_ctx,
                            state,
                            show_action_bar,
                        );
                        min_rect = ui.min_rect();
                    });
            });
        });
        output.textures_delta.clear();
        min_rect
    };

    let unhovered = measure(false);
    let hovered = measure(true);
    assert!(hovered.min.x >= 0.0, "overflowed left: {}", hovered.min.x);
    assert!(
        hovered.max.x <= 380.5,
        "overflowed right: {}",
        hovered.max.x
    );
    assert!((hovered.width() - unhovered.width()).abs() < 0.5);
    assert!((hovered.height() - unhovered.height()).abs() < 0.5);
}

#[test]
fn test_copy_action_breakpoint_edges_fit_at_min_default_and_max_zoom() {
    fn collect_text(clipped: &[egui::epaint::ClippedShape], out: &mut Vec<(String, egui::Rect)>) {
        for cs in clipped {
            match &cs.shape {
                egui::Shape::Text(text) => {
                    out.push((text.galley.text().to_owned(), text.visual_bounding_rect()));
                }
                egui::Shape::Vec(children) => {
                    for shape in children {
                        if let egui::Shape::Text(text) = shape {
                            out.push((text.galley.text().to_owned(), text.visual_bounding_rect()));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    let item = ClipboardItem {
        id: 1,
        created_at: "2026-12-15 10:00:00".to_string(),
        ..crate::test_support::item(
            ItemKind::Url,
            "https://example.com/a-long-url-for-header-width-testing",
        )
    };
    let now = jiff::civil::date(2026, 12, 15).at(10, 3, 0, 0);

    for zoom_percent in [
        crate::settings::MIN_UI_ZOOM_PERCENT,
        crate::settings::DEFAULT_UI_ZOOM_PERCENT,
        crate::settings::MAX_UI_ZOOM_PERCENT,
    ] {
        let zoom_factor = f32::from(zoom_percent) / 100.0;
        for width in [
            COMPACT_COPY_BUTTON_MAX_WIDTH - 1.0,
            COMPACT_COPY_BUTTON_MAX_WIDTH,
            COMPACT_COPY_BUTTON_MAX_WIDTH + 1.0,
        ] {
            let ctx = egui::Context::default();
            ctx.set_zoom_factor(zoom_factor);
            let viewport_width = width * zoom_factor;
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(viewport_width, 240.0 * zoom_factor),
                )),
                ..Default::default()
            };
            let mut header_rect = egui::Rect::NOTHING;
            let mut output = ctx.run_ui(raw, |ui| {
                ClipboardApp::render_item_header(ui, &item, Some(1), true, false, true, now);
                header_rect = ui.min_rect();
            });
            let mut shapes = Vec::new();
            collect_text(&output.shapes, &mut shapes);
            let content_rect = ctx.content_rect();
            output.textures_delta.clear();

            let shows_copy_label = shapes.iter().any(|(text, _)| text.contains("Copy"));
            assert_eq!(
                shows_copy_label,
                width >= COMPACT_COPY_BUTTON_MAX_WIDTH,
                "Copy label mode at width {width}, zoom {zoom_percent}%: {shapes:?}"
            );
            assert!(
                header_rect.min.x >= content_rect.min.x - 0.5
                    && header_rect.max.x <= content_rect.max.x + 0.5,
                "Card header overflowed at design width {width}, viewport {viewport_width}, content rect {content_rect:?}, zoom {zoom_percent}%: {header_rect:?}"
            );
        }
    }
}
