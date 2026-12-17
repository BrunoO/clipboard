//! Card view module: minimal.

use super::{
    egui, icons, CardRenderCtx, ClipboardApp, ClipboardItem, ItemAction, ItemKind, ItemRenderState,
};

impl ClipboardApp {
    pub(super) fn render_minimal_card_row(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        code_meta: Option<super::super::CodeCardMeta>,
        render_ctx: &mut CardRenderCtx<'_>,
        state: ItemRenderState<'_>,
    ) -> ItemAction {
        let card = &crate::i18n::current().card;
        let mut pills_left_x = ui.max_rect().max.x;

        let row_resp = ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(num) = state.shortcut_num {
                    Self::render_shortcut_badge(ui, num, state.is_selected, state.is_dark);
                }
                if let Some((current, total)) = state.form_progress {
                    Self::render_form_progress_pill(
                        ui,
                        current,
                        total,
                        render_ctx.paste_next_badge,
                        state.is_dark,
                    );
                } else if state.paste_next_enabled && state.is_next_marker {
                    Self::render_next_marker_pill(
                        ui,
                        state.stack_mode,
                        render_ctx.paste_next_badge,
                        state.is_dark,
                    );
                }
                pills_left_x = ui.available_rect_before_wrap().max.x;

                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    if item.is_pinned {
                        ui.label(
                            egui::RichText::new(icons::PUSH_PIN)
                                .size(11.5)
                                .color(crate::theme::warning_color(state.is_dark)),
                        )
                        .on_hover_text(&card.pinned_icon_tooltip);
                    }
                    if item.kind == ItemKind::Secret {
                        ui.label(
                            egui::RichText::new(icons::LOCK)
                                .size(11.5)
                                .color(crate::theme::warning_color(state.is_dark)),
                        )
                        .on_hover_text(&card.masked_secret_tooltip);
                    }
                    if let Some(label) = item.label.as_deref() {
                        Self::render_highlighted_label(
                            ui,
                            label,
                            render_ctx.search_query,
                            egui::FontId::proportional(11.5),
                            crate::theme::text_primary(state.is_dark),
                            None,
                            state.is_dark,
                            egui::TextWrapMode::Truncate,
                        );
                        ui.label(
                            egui::RichText::new("·")
                                .size(11.5)
                                .color(crate::theme::text_secondary(state.is_dark)),
                        );
                    }
                    Self::render_minimal_item_content(ui, item, code_meta, render_ctx, state);
                });
            });
        });

        let row_rect = row_resp.response.rect;
        let menu_open_id = ui.make_persistent_id(("minimal_menu_open", item.id));
        let was_menu_open = ui
            .ctx()
            .data(|d| d.get_temp::<bool>(menu_open_id))
            .unwrap_or(false);
        let show_overlay = state.is_selected || was_menu_open || ui.rect_contains_pointer(row_rect);

        if show_overlay {
            let overlay_max_x = pills_left_x.clamp(row_rect.min.x, row_rect.max.x);
            let overlay_rect =
                egui::Rect::from_min_max(row_rect.min, egui::pos2(overlay_max_x, row_rect.max.y));
            let (action, is_menu_open) = Self::render_minimal_floating_actions(
                ui,
                overlay_rect,
                item,
                render_ctx.scripts,
                state,
            );
            ui.ctx()
                .data_mut(|d| d.insert_temp(menu_open_id, is_menu_open));
            action
        } else {
            ItemAction::None
        }
    }

    pub(super) fn render_minimal_floating_actions(
        ui: &mut egui::Ui,
        overlay_rect: egui::Rect,
        item: &ClipboardItem,
        scripts: Option<&crate::script::ScriptRegistry>,
        state: ItemRenderState<'_>,
    ) -> (ItemAction, bool) {
        let mut action = ItemAction::None;
        let mut is_menu_open = false;
        let pill_fill = crate::theme::card_fill(state.is_dark, state.is_selected);
        let pill_stroke = crate::theme::card_stroke(state.is_dark, state.is_selected);

        let mut overlay_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(overlay_rect)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        overlay_ui.spacing_mut().button_padding = egui::vec2(4.0, 0.0);
        overlay_ui.spacing_mut().interact_size.y = 14.0;
        egui::Frame::new()
            .fill(pill_fill)
            .stroke(pill_stroke)
            .corner_radius(4)
            .inner_margin(egui::Margin::symmetric(3, 1))
            .show(&mut overlay_ui, |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let (menu_act, menu_open) =
                    Self::render_overflow_menu_and_reveal(ui, item, scripts, state, Some(11.0));
                is_menu_open = menu_open;
                Self::merge_item_action(&mut action, menu_act);
            });

        (action, is_menu_open)
    }

    pub(super) fn render_minimal_item_content(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        code_meta: Option<super::super::CodeCardMeta>,
        render_ctx: &mut CardRenderCtx<'_>,
        state: ItemRenderState<'_>,
    ) {
        let invisible_mode = render_ctx.invisible_chars_mode;
        match item.kind {
            ItemKind::Text => Self::render_minimal_text(
                ui,
                &item.content,
                render_ctx.search_query,
                state.is_dark,
                invisible_mode,
            ),
            ItemKind::Url => Self::render_minimal_url(
                ui,
                &item.content,
                render_ctx.search_query,
                state.is_dark,
                invisible_mode,
            ),
            ItemKind::Code => Self::render_minimal_code(
                ui,
                item,
                code_meta,
                render_ctx.search_query,
                state.is_dark,
                invisible_mode,
            ),
            ItemKind::Color => {
                Self::render_minimal_color(ui, item, render_ctx.search_query, state.is_dark);
            }
            ItemKind::Secret => Self::render_minimal_secret(
                ui,
                &item.content,
                state.is_revealed,
                state.is_dark,
                invisible_mode,
            ),
            ItemKind::Image => Self::render_minimal_image(ui, item, render_ctx, state.is_dark),
            ItemKind::Files => {
                Self::render_files_content(ui, item, render_ctx.search_query, state.is_dark, true);
            }
        }
    }

    pub(super) fn render_minimal_text(
        ui: &mut egui::Ui,
        content: &str,
        search_query: &str,
        is_dark: bool,
        invisible_mode: crate::settings::InvisibleCharsMode,
    ) {
        let raw_preview = super::super::search_highlight::format_preview_for_search_with_invisibles(
            content,
            search_query,
            140,
            invisible_mode.is_enabled(),
        );
        let preview = if invisible_mode.is_enabled() {
            raw_preview
        } else {
            raw_preview.replace(['\r', '\n'], " ")
        };
        let base_format = egui::TextFormat::simple(
            egui::FontId::proportional(12.0),
            crate::theme::text_primary(is_dark),
        );
        let mut job = super::super::search_highlight::build_highlighted_job(
            &preview,
            search_query,
            base_format,
            is_dark,
        );
        super::super::search_highlight::reveal_invisibles_in_job(&mut job, invisible_mode, is_dark);
        ui.add(egui::Label::new(job).wrap_mode(egui::TextWrapMode::Truncate));
    }

    pub(super) fn render_minimal_url(
        ui: &mut egui::Ui,
        content: &str,
        search_query: &str,
        is_dark: bool,
        invisible_mode: crate::settings::InvisibleCharsMode,
    ) {
        let trimmed = content.trim();
        let display = if invisible_mode.is_enabled() {
            super::super::search_highlight::format_preview_for_search_with_invisibles(
                content,
                search_query,
                140,
                true,
            )
        } else {
            url::Url::parse(trimmed).map_or_else(
                |_| trimmed.to_string(),
                |parsed| {
                    let host = parsed.host_str().unwrap_or("link");
                    let mut out = host.to_string();
                    let path = parsed.path();
                    if !path.is_empty() && path != "/" {
                        out.push_str(path);
                    }
                    if let Some(q) = parsed.query() {
                        out.push('?');
                        out.push_str(q);
                    }
                    out
                },
            )
        };
        let link_color = crate::theme::link_color(is_dark);
        ui.horizontal(|ui| {
            ui.label(icons::outlined(icons::LINK).size(12.5).color(link_color));
            let base_format =
                egui::TextFormat::simple(egui::FontId::proportional(12.0), link_color);
            let mut job = super::super::search_highlight::build_highlighted_job(
                &display,
                search_query,
                base_format,
                is_dark,
            );
            super::super::search_highlight::reveal_invisibles_in_job(
                &mut job,
                invisible_mode,
                is_dark,
            );
            ui.add(egui::Label::new(job).wrap_mode(egui::TextWrapMode::Truncate));
        });
    }

    pub(super) fn render_minimal_code(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        code_meta: Option<super::super::CodeCardMeta>,
        search_query: &str,
        is_dark: bool,
        invisible_mode: crate::settings::InvisibleCharsMode,
    ) {
        let lang = code_meta
            .and_then(|meta| meta.lang)
            .or_else(|| item.code_language())
            .unwrap_or(crate::code::CodeLanguage::Rust);
        let display_text =
            super::super::search_highlight::build_code_preview_for_search_with_invisibles(
                &item.content,
                search_query,
                2,
                invisible_mode.is_enabled(),
            );
        let approx_rect = egui::Rect::from_min_size(
            ui.cursor().min,
            egui::vec2(ui.available_width().max(1.0), 34.0),
        );
        if ui.is_rect_visible(approx_rect) {
            let mut job = crate::code::highlight_code(ui.ctx(), ui.style(), &display_text, lang);
            super::super::search_highlight::apply_highlights_to_job(
                &mut job,
                search_query,
                is_dark,
            );
            super::super::search_highlight::reveal_invisibles_in_job(
                &mut job,
                invisible_mode,
                is_dark,
            );
            ui.add(egui::Label::new(job).wrap_mode(egui::TextWrapMode::Truncate));
        } else {
            ui.add(
                egui::Label::new(egui::RichText::new(&display_text).monospace().size(11.5))
                    .wrap_mode(egui::TextWrapMode::Truncate),
            );
        }
    }

    pub(super) fn render_minimal_color(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        search_query: &str,
        is_dark: bool,
    ) {
        let Some(parsed) = item.parsed_color() else {
            Self::render_minimal_text(
                ui,
                &item.content,
                search_query,
                is_dark,
                crate::settings::InvisibleCharsMode::Off,
            );
            return;
        };

        ui.horizontal(|ui| {
            let (swatch_rect, _) =
                ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
            let fill =
                egui::Color32::from_rgba_unmultiplied(parsed.r, parsed.g, parsed.b, parsed.a);
            let border = if is_dark {
                egui::Color32::from_white_alpha(60)
            } else {
                egui::Color32::from_black_alpha(60)
            };
            ui.painter().rect(
                swatch_rect,
                3.0,
                fill,
                egui::Stroke::new(1.0, border),
                egui::StrokeKind::Inside,
            );

            let hex = parsed.to_hex();
            Self::render_highlighted_label(
                ui,
                &hex,
                search_query,
                egui::FontId::monospace(12.0),
                crate::theme::text_primary(is_dark),
                None,
                is_dark,
                egui::TextWrapMode::Extend,
            );

            let opacity_note = if parsed.a < 255 {
                let opacity_pct = u32::from(parsed.a) * 100 / 255;
                format!(" • {opacity_pct}%")
            } else {
                String::new()
            };
            ui.add(
                egui::Label::new(
                    egui::RichText::new(format!("{}{}", parsed.to_rgb_string(), opacity_note))
                        .monospace()
                        .size(11.0)
                        .color(crate::theme::text_secondary(is_dark)),
                )
                .wrap_mode(egui::TextWrapMode::Truncate),
            );
        });
    }

    pub(super) fn render_minimal_secret(
        ui: &mut egui::Ui,
        content: &str,
        is_revealed: bool,
        is_dark: bool,
        invisible_mode: crate::settings::InvisibleCharsMode,
    ) {
        if is_revealed {
            let display = super::super::search_highlight::format_preview_for_search_with_invisibles(
                content,
                "",
                120,
                invisible_mode.is_enabled(),
            );
            let single_line = if invisible_mode.is_enabled() {
                display
            } else {
                display.replace(['\r', '\n'], " ")
            };
            let mut job = egui::text::LayoutJob::default();
            job.append(
                &single_line,
                0.0,
                egui::TextFormat::simple(
                    egui::FontId::monospace(12.0),
                    crate::theme::text_primary(is_dark),
                ),
            );
            super::super::search_highlight::reveal_invisibles_in_job(
                &mut job,
                invisible_mode,
                is_dark,
            );
            ui.add(egui::Label::new(job).wrap_mode(egui::TextWrapMode::Truncate));
        } else {
            let char_count = content.chars().take(20).count().max(8);
            let mut groups = Vec::new();
            let mut remaining = char_count;
            while remaining > 0 {
                let chunk = remaining.min(4);
                groups.push("•".repeat(chunk));
                remaining -= chunk;
            }
            ui.add(
                egui::Label::new(
                    egui::RichText::new(groups.join("  "))
                        .monospace()
                        .size(12.0)
                        .color(crate::theme::warning_color(is_dark)),
                )
                .wrap_mode(egui::TextWrapMode::Truncate),
            );
        }
    }

    pub(super) fn minimal_image_preview_size(
        width: Option<u32>,
        height: Option<u32>,
    ) -> egui::Vec2 {
        const MAX_W: f32 = 88.0;
        const MAX_H: f32 = 44.0;
        match (width, height) {
            (Some(w), Some(h)) if w > 0 && h > 0 => {
                #[allow(clippy::cast_precision_loss)]
                let (w, h) = (w as f32, h as f32);
                let scale = (MAX_W / w).min(MAX_H / h).min(1.0);
                egui::vec2((w * scale).max(16.0), (h * scale).max(16.0))
            }
            _ => egui::vec2(64.0, 36.0),
        }
    }

    pub(super) fn render_minimal_image(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        render_ctx: &mut CardRenderCtx<'_>,
        is_dark: bool,
    ) {
        let preview_size = Self::minimal_image_preview_size(item.width, item.height);
        let preview_rect = egui::Rect::from_min_size(ui.cursor().min, preview_size);
        let is_visible = ui.is_rect_visible(preview_rect);

        let should_decode = if render_ctx.texture_cache.is_cached(item.id) {
            true
        } else if !is_visible {
            false
        } else if *render_ctx.image_decode_budget == 0 {
            render_ctx.ctx.request_repaint();
            false
        } else {
            *render_ctx.image_decode_budget -= 1;
            true
        };

        let texture = should_decode.then(|| {
            render_ctx
                .texture_cache
                .get_or_load(item.id, render_ctx.db, render_ctx.ctx)
        });
        let summary = Self::minimal_image_inline_summary(item, render_ctx.search_query);

        ui.horizontal(|ui| {
            match texture.flatten() {
                Some(tex) => {
                    ui.add(egui::Image::new(tex).max_size(preview_size));
                }
                None => {
                    ui.allocate_exact_size(preview_size, egui::Sense::hover());
                }
            }
            if let Some(text) = summary {
                Self::render_highlighted_label(
                    ui,
                    &text,
                    render_ctx.search_query,
                    egui::FontId::proportional(11.0),
                    crate::theme::text_secondary(is_dark),
                    None,
                    is_dark,
                    egui::TextWrapMode::Truncate,
                );
            }
        });
    }

    pub(super) fn minimal_image_inline_summary(
        item: &ClipboardItem,
        search_query: &str,
    ) -> Option<String> {
        let dims = item
            .width
            .zip(item.height)
            .map(|(w, h)| crate::i18n::fmt2(&crate::i18n::current().card.dimensions_px, w, h));
        let snippet = item
            .ocr_text
            .as_deref()
            .filter(|_| !item.ocr_looks_secret)
            .map_or_else(
                || item.qr_payloads.first().cloned(),
                |ocr| {
                    let clean = super::super::search_highlight::format_preview_for_search(
                        ocr,
                        search_query,
                        80,
                    );
                    (!clean.is_empty()).then(|| clean.replace(['\r', '\n'], " "))
                },
            );
        match (dims, snippet) {
            (Some(d), Some(s)) => Some(format!("{d} · {s}")),
            (Some(d), None) => Some(d),
            (None, Some(s)) => Some(s),
            (None, None) => None,
        }
    }
}
