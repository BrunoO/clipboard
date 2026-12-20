//! Card view module: header.

use super::{
    egui, icons, ClipboardApp, ClipboardItem, ItemAction, ItemKind, ItemRenderState,
    COMPACT_COPY_BUTTON_MAX_WIDTH,
};

impl ClipboardApp {
    pub(super) fn build_timestamp_galley(
        ui: &egui::Ui,
        item: &ClipboardItem,
        source: Option<&str>,
        search_query: &str,
        is_dark: bool,
        now: jiff::civil::DateTime,
        leading_bullet: bool,
    ) -> std::sync::Arc<egui::Galley> {
        let relative = super::super::history_view::format_relative_time_from(&item.created_at, now);
        let prefix = if leading_bullet { "• " } else { "" };
        let base_format = egui::TextFormat::simple(
            egui::FontId::proportional(10.0_f32),
            crate::theme::text_secondary(is_dark),
        );
        let mut ts_job = egui::text::LayoutJob::default();
        if let Some(source) = source.filter(|s| !s.is_empty()) {
            ts_job.append(&format!("{prefix}{relative} • "), 0.0, base_format.clone());
            super::super::search_highlight::append_highlighted_segment(
                &mut ts_job,
                source,
                search_query,
                base_format,
                is_dark,
            );
        } else {
            ts_job.append(&format!("{prefix}{relative}"), 0.0, base_format);
        }
        egui::WidgetText::from(ts_job).into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Body,
        )
    }

    pub(super) fn render_timestamp_label(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        galley: std::sync::Arc<egui::Galley>,
    ) {
        let hover = match (&item.source_app, &item.source_app_id) {
            (Some(name), Some(id)) => format!("{}\nvia {name} ({id})", item.created_at),
            _ => item.created_at.clone(),
        };
        ui.add(egui::Label::new(galley).selectable(false))
            .on_hover_text(hover);
    }

    pub(super) fn render_hidden_chars_badge(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        hidden_count: usize,
        is_dark: bool,
        leading_bullet: bool,
    ) {
        let card = &crate::i18n::current().card;
        let prefix = if leading_bullet { "• " } else { "" };
        let label = format!(
            "{prefix}{} {}",
            icons::WARNING,
            crate::i18n::fmt1(&card.hidden_chars, hidden_count)
        );
        ui.label(
            egui::RichText::new(label)
                .size(10.0_f32)
                .color(crate::theme::warning_color(is_dark))
                .strong(),
        )
        .on_hover_ui(|ui| {
            let summary =
                super::super::search_highlight::summarize_hidden_warning_chars(&item.content);
            ui.label(crate::i18n::fmt1(&card.hidden_chars_tooltip, summary));
        });
    }

    pub(super) fn render_identical_badge(
        ui: &mut egui::Ui,
        repeat_count: u32,
        is_dark: bool,
        leading_bullet: bool,
    ) {
        let card = &crate::i18n::current().card;
        let prefix = if leading_bullet { "• " } else { "" };
        let label = if repeat_count > 1 {
            format!(
                "{prefix}{} {}",
                icons::CHECK,
                crate::i18n::fmt1(&card.identical_count, repeat_count)
            )
        } else {
            format!("{prefix}{} {}", icons::CHECK, card.identical)
        };
        ui.label(
            egui::RichText::new(label)
                .size(10.0_f32)
                .color(crate::theme::success_color(is_dark))
                .strong(),
        )
        .on_hover_text(&card.identical_tooltip);
    }

    pub(super) fn render_formatted_badge(ui: &mut egui::Ui, is_dark: bool) {
        let card = &crate::i18n::current().card;
        let label = format!("• {}", card.formatted);
        ui.label(
            egui::RichText::new(label)
                .size(10.0_f32)
                .color(crate::theme::text_secondary(is_dark))
                .strong(),
        )
        .on_hover_text(&card.formatted_tooltip);
    }

    /// Computes the `via …` segment for the card metadata line, applying the decluttering
    /// rules from `docs/FEATURE_SOURCE_APP.md`: hidden in Minimal mode and when the
    /// display toggle is off, hidden for self-copies, and truncated.
    pub(super) fn source_segment(
        item: &ClipboardItem,
        state: &ItemRenderState<'_>,
    ) -> Option<String> {
        if !state.show_source_app || state.is_minimal {
            return None;
        }
        let name = item.source_app.as_deref()?.trim();
        if name.is_empty() {
            return None;
        }
        // Hide self-copies (copied from CipherClipboard itself).
        if item.source_app_id.as_deref() == state.own_source_id {
            return None;
        }
        let short: String = name.chars().take(24).collect();
        let short = short.trim_end();
        if short.is_empty() {
            return None;
        }
        Some(format!("via {short}"))
    }

    /// Renders the quiet metadata footer below the card's primary content:
    /// kind-specific summary, relative timestamp + source app, hidden-char alert, and identical badge.
    pub(super) fn render_item_footer_meta(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        code_meta: Option<super::super::CodeCardMeta>,
        kind_meta: Option<&str>,
        search_query: &str,
        state: ItemRenderState<'_>,
    ) {
        let source = Self::source_segment(item, &state);
        let hidden_count = match item.kind {
            ItemKind::Text | ItemKind::Code | ItemKind::Url => {
                code_meta.map_or(0, |m| m.hidden_char_count)
            }
            ItemKind::Secret if state.is_revealed => {
                super::super::search_highlight::count_hidden_warning_chars(&item.content)
            }
            _ => 0,
        };

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let has_kind_meta = kind_meta
                .map(|s| s.trim_start_matches('•').trim())
                .filter(|s| !s.is_empty())
                .is_some_and(|meta_text| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(meta_text)
                                .size(10.0_f32)
                                .color(crate::theme::text_secondary(state.is_dark)),
                        )
                        .truncate(),
                    );
                    true
                });

            let galley = Self::build_timestamp_galley(
                ui,
                item,
                source.as_deref(),
                search_query,
                state.is_dark,
                state.now,
                has_kind_meta,
            );
            Self::render_timestamp_label(ui, item, galley);

            if hidden_count > 0 {
                Self::render_hidden_chars_badge(ui, item, hidden_count, state.is_dark, true);
            }
            if let Some(repeat_count) = state.duplicate_match {
                Self::render_identical_badge(ui, repeat_count, state.is_dark, true);
            }
            if item.has_formatted_text && !state.is_minimal {
                Self::render_formatted_badge(ui, state.is_dark);
            }
        });
    }

    pub(super) fn embedded_color_hint(item: &ClipboardItem) -> String {
        let card = &crate::i18n::current().card;
        match item.embedded_colors().len() {
            0 => String::new(),
            1 => format!(" • {} {}", icons::PALETTE, card.meta_color_one),
            n => format!(
                " • {} {}",
                icons::PALETTE,
                crate::i18n::fmt1(&card.meta_color_other, n)
            ),
        }
    }

    pub(super) fn render_category_pill(
        ui: &mut egui::Ui,
        is_dark: bool,
        kind: ItemKind,
        icon: &str,
        label: &str,
    ) {
        let (text_c, bg_c, stroke_c) = crate::theme::category_pill_colors(is_dark, kind);
        crate::theme::render_pill_tag(ui, icon, label, text_c, bg_c, stroke_c);
    }

    pub(super) fn render_text_kind_pill(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        code_meta: Option<super::super::CodeCardMeta>,
        is_dark: bool,
    ) -> Option<String> {
        let card = &crate::i18n::current().card;
        let table_dims = code_meta.map_or_else(
            || crate::transform::tabular_dimensions(&item.content, item.is_excel),
            |meta| meta.table_dims,
        );
        let color_hint = Self::embedded_color_hint(item);
        if let Some((rows, cols)) = table_dims {
            let (text_c, bg_c, stroke_c) = crate::theme::table_pill_colors(is_dark);
            crate::theme::render_pill_tag(
                ui,
                icons::STACK,
                &card.kind_table,
                text_c,
                bg_c,
                stroke_c,
            );
            Some(format!("• {rows}×{cols}{color_hint}"))
        } else {
            Self::render_category_pill(
                ui,
                is_dark,
                ItemKind::Text,
                icons::FILE_TEXT,
                &card.kind_text,
            );
            (!color_hint.is_empty()).then(|| color_hint.trim_start().to_string())
        }
    }

    pub(super) fn render_kind_pill_and_meta(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        code_meta: Option<super::super::CodeCardMeta>,
        is_dark: bool,
    ) -> Option<String> {
        let card = &crate::i18n::current().card;
        match item.kind {
            ItemKind::Text => Self::render_text_kind_pill(ui, item, code_meta, is_dark),
            ItemKind::Url => {
                let host = item.url_host().unwrap_or_else(|| "link".to_string());
                Self::render_category_pill(
                    ui,
                    is_dark,
                    ItemKind::Url,
                    icons::LINK,
                    &card.kind_link,
                );
                Some(format!("• {host}"))
            }
            ItemKind::Code => {
                let (lang, line_count) = code_meta.map_or_else(
                    || (item.code_language(), item.content.lines().count()),
                    |meta| (meta.lang, meta.line_count),
                );
                let (icon, lang_name) =
                    lang.map_or((icons::CODE, "Code"), |l| (l.icon(), l.name()));
                let color_hint = Self::embedded_color_hint(item);
                Self::render_category_pill(ui, is_dark, ItemKind::Code, icon, lang_name);
                Some(format!(
                    "• {}{color_hint}",
                    crate::i18n::fmt1(&card.meta_lines, line_count)
                ))
            }
            ItemKind::Color => {
                let hex = item
                    .parsed_color()
                    .map_or_else(|| item.content.clone(), crate::color::ParsedColor::to_hex);
                Self::render_category_pill(
                    ui,
                    is_dark,
                    ItemKind::Color,
                    icons::PALETTE,
                    &card.kind_color,
                );
                Some(format!("• {hex}"))
            }
            ItemKind::Files => {
                let count = item.file_refs().len();
                let meta = if count == 1 {
                    format!("• {}", card.meta_item_one)
                } else {
                    format!("• {}", crate::i18n::fmt1(&card.meta_item_other, count))
                };
                Self::render_category_pill(
                    ui,
                    is_dark,
                    ItemKind::Files,
                    icons::FOLDER,
                    &card.kind_files,
                );
                Some(meta)
            }
            ItemKind::Secret => {
                Self::render_category_pill(
                    ui,
                    is_dark,
                    ItemKind::Secret,
                    icons::LOCK,
                    &card.kind_secret,
                );
                None
            }
            ItemKind::Image => {
                let dims = match (item.width, item.height) {
                    (Some(w), Some(h)) => format!("{} ({w}x{h})", card.kind_image),
                    _ => card.kind_image.clone(),
                };
                Self::render_category_pill(ui, is_dark, ItemKind::Image, icons::IMAGE, &dims);
                None
            }
        }
    }

    #[cfg(test)]
    pub(in crate::app) fn render_item_header(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        shortcut_num: Option<usize>,
        is_selected: bool,
        is_revealed: bool,
        is_dark: bool,
        now: jiff::civil::DateTime,
    ) -> ItemAction {
        let state = ItemRenderState {
            is_selected,
            shortcut_num,
            should_scroll: false,
            is_revealed,
            is_dark,
            pulse_remaining: None,
            paste_next_enabled: false,
            is_next_marker: false,
            form_progress: None,
            is_newest_item: false,
            is_minimal: false,
            allow_drag: false,
            stack_mode: super::super::StackMode::Lifo,
            now,
            show_source_app: false,
            own_source_id: None,
            duplicate_match: None,
        };
        let (action, kind_meta, _) =
            Self::render_item_header_with_stack(ui, item, "", None, None, "", state, is_selected);
        Self::render_item_footer_meta(ui, item, None, kind_meta.as_deref(), "", state);
        action
    }

    pub(super) fn render_form_progress_pill(
        ui: &mut egui::Ui,
        current: usize,
        total: usize,
        hotkey_badge: &str,
        is_dark: bool,
    ) {
        let (text_c, bg_c, stroke_c) = crate::theme::paste_stack_pill_colors(is_dark, true);
        let card = &crate::i18n::current().card;
        let tip = crate::i18n::fmt3(&card.form_mode_active_tooltip, current, total, hotkey_badge);
        egui::Frame::new()
            .corner_radius(crate::theme::pill_rounding())
            .fill(bg_c)
            .stroke(egui::Stroke::new(1.0, stroke_c))
            .inner_margin(egui::Margin::symmetric(6, 2))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new(crate::i18n::fmt2(&card.form_progress, current, total))
                        .size(10.0_f32)
                        .color(text_c)
                        .strong(),
                );
            })
            .response
            .on_hover_text(tip);
    }

    pub(super) fn render_next_marker_pill(
        ui: &mut egui::Ui,
        mode: super::super::StackMode,
        hotkey_badge: &str,
        is_dark: bool,
    ) {
        let is_fifo = mode == super::super::StackMode::Fifo;
        let (text_c, bg_c, stroke_c) = crate::theme::paste_stack_pill_colors(is_dark, is_fifo);
        let card = &crate::i18n::current().card;
        let (label, tip) = if is_fifo {
            (
                "↑ NEXT",
                crate::i18n::fmt1(&card.next_marker_up_tooltip, hotkey_badge),
            )
        } else {
            (
                "↓ NEXT",
                crate::i18n::fmt1(&card.next_marker_down_tooltip, hotkey_badge),
            )
        };
        egui::Frame::new()
            .corner_radius(crate::theme::pill_rounding())
            .fill(bg_c)
            .stroke(egui::Stroke::new(1.0, stroke_c))
            .inner_margin(egui::Margin::symmetric(6, 2))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new(label)
                        .size(10.0_f32)
                        .color(text_c)
                        .strong(),
                );
            })
            .response
            .on_hover_text(tip);
    }

    pub(super) fn render_item_header_left_meta(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        code_meta: Option<super::super::CodeCardMeta>,
        search_query: &str,
        state: ItemRenderState<'_>,
    ) -> Option<String> {
        let card = &crate::i18n::current().card;
        if item.is_pinned {
            ui.label(
                egui::RichText::new(icons::PUSH_PIN)
                    .size(12.0)
                    .color(crate::theme::warning_color(state.is_dark)),
            )
            .on_hover_text(&card.pinned_icon_tooltip);
        }

        if let Some(label) = item.label.as_deref() {
            Self::render_highlighted_label(
                ui,
                label,
                search_query,
                egui::FontId::proportional(13.0),
                crate::theme::text_primary(state.is_dark),
                None,
                state.is_dark,
                egui::TextWrapMode::Truncate,
            );
            ui.add_space(4.0);
        }

        Self::render_kind_pill_and_meta(ui, item, code_meta, state.is_dark)
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "card header coordinates item, stack state, and hover action bar"
    )]
    pub(super) fn render_item_header_with_stack(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        paste_next_badge: &str,
        scripts: Option<&crate::script::ScriptRegistry>,
        code_meta: Option<super::super::CodeCardMeta>,
        search_query: &str,
        state: ItemRenderState<'_>,
        show_action_bar: bool,
    ) -> (ItemAction, Option<String>, bool) {
        let mut action = ItemAction::None;
        let mut is_menu_open = false;
        let row_width = ui.available_width().max(0.0);
        let compact_actions = row_width < COMPACT_COPY_BUTTON_MAX_WIDTH;
        let row_height = ui.spacing().interact_size.y.max(22.0) + 4.0;
        let (row_rect, _) =
            ui.allocate_exact_size(egui::vec2(row_width, row_height), egui::Sense::hover());

        // Lay out right-aligned shortcut/status pills and the hover/selected action bar inside
        // a clipped exact-width child so a busy header can never overflow past the left edge,
        // widen the ScrollArea, or shift card height when hover toggles.
        let mut header_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(row_rect)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        header_ui.set_clip_rect(ui.clip_rect().intersect(row_rect));

        if let Some(num) = state.shortcut_num {
            Self::render_shortcut_badge(&mut header_ui, num, state.is_selected, state.is_dark);
        }

        if let Some((current, total)) = state.form_progress {
            Self::render_form_progress_pill(
                &mut header_ui,
                current,
                total,
                paste_next_badge,
                state.is_dark,
            );
        } else if state.paste_next_enabled && state.is_next_marker {
            Self::render_next_marker_pill(
                &mut header_ui,
                state.stack_mode,
                paste_next_badge,
                state.is_dark,
            );
        }

        if show_action_bar {
            let (act, menu_open) = Self::render_item_header_actions(
                &mut header_ui,
                item,
                scripts,
                code_meta,
                state,
                compact_actions,
            );
            action = act;
            is_menu_open = menu_open;
        }

        let remaining = header_ui.available_rect_before_wrap();
        let left_rect = egui::Rect::from_min_max(
            egui::pos2(row_rect.min.x, row_rect.min.y),
            egui::pos2(remaining.max.x.max(row_rect.min.x), row_rect.max.y),
        );
        let mut left_ui = header_ui.new_child(
            egui::UiBuilder::new()
                .max_rect(left_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        left_ui.set_clip_rect(header_ui.clip_rect().intersect(left_rect));
        let kind_meta =
            Self::render_item_header_left_meta(&mut left_ui, item, code_meta, search_query, state);

        (action, kind_meta, is_menu_open)
    }

    pub(super) fn render_shortcut_badge(
        ui: &mut egui::Ui,
        num: usize,
        is_selected: bool,
        is_dark: bool,
    ) {
        let shortcut_str = crate::platform::format_item_shortcut(num);

        let (text_c, bg_c, stroke_c) = crate::theme::shortcut_badge_colors(is_dark, is_selected);

        egui::Frame::new()
            .corner_radius(crate::theme::pill_rounding())
            .fill(bg_c)
            .stroke(egui::Stroke::new(1.0_f32, stroke_c))
            .inner_margin(egui::Margin::symmetric(5, 2))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new(shortcut_str)
                        .size(10.0_f32)
                        .color(text_c)
                        .strong(),
                );
            });
    }

    pub(super) fn merge_item_action(dst: &mut ItemAction, candidate: ItemAction) {
        if !matches!(candidate, ItemAction::None) {
            *dst = candidate;
        }
    }

    pub(super) fn render_overflow_menu_and_reveal(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        scripts: Option<&crate::script::ScriptRegistry>,
        state: ItemRenderState<'_>,
        glyph_size: Option<f32>,
    ) -> (ItemAction, bool) {
        let mut action = ItemAction::None;
        let mut overflow_action = ItemAction::None;
        let menu_label = glyph_size.map_or_else(
            || egui::WidgetText::from("⋯"),
            |sz| egui::RichText::new("⋯").size(sz).into(),
        );
        let menu_resp = ui.menu_button(menu_label, |ui| {
            Self::merge_item_action(
                &mut overflow_action,
                Self::render_paste_next_menu_items(ui, item, state),
            );
            Self::merge_item_action(
                &mut overflow_action,
                Self::render_card_transform_menu(ui, item, state.is_revealed, scripts),
            );
        });
        let is_menu_open = menu_resp.inner.is_some();
        Self::merge_item_action(&mut action, overflow_action);
        Self::merge_item_action(
            &mut action,
            Self::render_secret_reveal_button(ui, item, state.is_revealed),
        );
        (action, is_menu_open)
    }

    pub(super) fn render_pin_and_copy_buttons(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        compact_copy: bool,
    ) -> ItemAction {
        let card = &crate::i18n::current().card;
        let mut action = ItemAction::None;

        let pin_tip = if item.is_pinned {
            &card.unpin_tooltip
        } else {
            &card.pin_tooltip
        };
        let pin_text = if item.is_pinned {
            icons::button_icon(icons::PUSH_PIN)
                .color(crate::theme::warning_color(ui.visuals().dark_mode))
        } else {
            icons::button_icon(icons::PUSH_PIN)
        };
        if ui.small_button(pin_text).on_hover_text(pin_tip).clicked() {
            action = ItemAction::TogglePin(item.id);
        }

        let copy_clicked = if compact_copy {
            ui.small_button(icons::button_icon(icons::COPY))
                .on_hover_text(&card.copy_tooltip)
                .clicked()
        } else {
            ui.small_button(icons::button_label_job(ui, icons::COPY, &card.copy))
                .on_hover_text(&card.copy_tooltip)
                .clicked()
        };
        if copy_clicked {
            action = Self::item_copy_action(item);
        }

        action
    }

    pub(super) fn render_item_header_actions(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        scripts: Option<&crate::script::ScriptRegistry>,
        code_meta: Option<super::super::CodeCardMeta>,
        state: ItemRenderState<'_>,
        compact_copy: bool,
    ) -> (ItemAction, bool) {
        let mut action = ItemAction::None;
        let mut is_menu_open = false;

        egui::Frame::new()
            .corner_radius(crate::theme::pill_rounding())
            .fill(crate::theme::card_action_bar_fill(
                state.is_dark,
                state.is_selected,
            ))
            .stroke(crate::theme::card_action_bar_stroke(
                state.is_dark,
                state.is_selected,
            ))
            .inner_margin(egui::Margin::symmetric(4, 1))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;

                let (menu_act, menu_open) =
                    Self::render_overflow_menu_and_reveal(ui, item, scripts, state, None);
                is_menu_open = menu_open;
                Self::merge_item_action(&mut action, menu_act);
                Self::merge_item_action(
                    &mut action,
                    Self::render_paste_next_hover_button(ui, item, state),
                );

                let card = &crate::i18n::current().card;
                if ui
                    .small_button(icons::button_icon(icons::TRASH))
                    .on_hover_text(&card.delete_tooltip)
                    .clicked()
                {
                    action = ItemAction::Delete(item.id);
                }

                Self::merge_item_action(&mut action, Self::render_secret_toggle_button(ui, item));

                if ui
                    .small_button(icons::button_icon(icons::PENCIL))
                    .on_hover_text(&card.edit_annotation_tooltip)
                    .clicked()
                {
                    action = ItemAction::EditAnnotation(item.id);
                }

                Self::merge_item_action(
                    &mut action,
                    Self::render_pin_and_copy_buttons(ui, item, compact_copy),
                );
                Self::merge_item_action(
                    &mut action,
                    Self::render_kind_extra_buttons(ui, item, code_meta, compact_copy),
                );
            });

        (action, is_menu_open)
    }

    pub(super) fn render_paste_next_hover_button(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        state: ItemRenderState<'_>,
    ) -> ItemAction {
        if item.kind == ItemKind::Files || !state.paste_next_enabled || state.is_next_marker {
            return ItemAction::None;
        }
        let is_fifo_target = !state.is_newest_item;
        let (text_c, bg_c, stroke_c) =
            crate::theme::paste_stack_pill_colors(state.is_dark, is_fifo_target);
        let card = &crate::i18n::current().card;
        let (arrow, tip) = if state.is_newest_item {
            (
                "↓",
                crate::i18n::fmt1(
                    &card.paste_here_lifo_tooltip,
                    crate::platform::PRIMARY_MODIFIER_NAME,
                ),
            )
        } else {
            (
                "↑",
                crate::i18n::fmt1(
                    &card.paste_here_fifo_tooltip,
                    crate::platform::PRIMARY_MODIFIER_NAME,
                ),
            )
        };
        let btn = egui::Button::new(egui::RichText::new(arrow).size(11.0).color(text_c).strong())
            .fill(bg_c)
            .stroke(egui::Stroke::new(1.0, stroke_c))
            .corner_radius(crate::theme::pill_rounding())
            .small();
        if ui.add(btn).on_hover_text(tip).clicked() {
            ItemAction::SetPasteNextMarker(item.id)
        } else {
            ItemAction::None
        }
    }

    pub(in crate::app) fn render_secret_reveal_button(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        is_revealed: bool,
    ) -> ItemAction {
        if item.kind == ItemKind::Secret {
            let card = &crate::i18n::current().card;
            let (eye_icon, eye_tip) = if is_revealed {
                (icons::EYE_SLASH, card.secret_mask_tooltip.as_str())
            } else {
                (icons::EYE, card.secret_reveal_tooltip.as_str())
            };
            if ui
                .small_button(icons::button_icon(eye_icon))
                .on_hover_text(eye_tip)
                .clicked()
            {
                return ItemAction::ToggleRevealSecret(item.id);
            }
        }
        ItemAction::None
    }

    pub(in crate::app) fn render_secret_toggle_button(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
    ) -> ItemAction {
        if !matches!(item.kind, ItemKind::Image | ItemKind::Files) {
            let card = &crate::i18n::current().card;
            let is_secret = item.kind == ItemKind::Secret;
            let (lock_icon, lock_tip) = if is_secret {
                (
                    icons::LOCK_OPEN,
                    crate::i18n::fmt1(
                        &card.unmark_secret_tooltip,
                        crate::platform::PRIMARY_MODIFIER_NAME,
                    ),
                )
            } else {
                (
                    icons::LOCK,
                    crate::i18n::fmt1(
                        &card.mark_secret_tooltip,
                        crate::platform::PRIMARY_MODIFIER_NAME,
                    ),
                )
            };
            if ui
                .small_button(icons::button_icon(lock_icon))
                .on_hover_text(lock_tip)
                .clicked()
            {
                return ItemAction::ToggleSecret(item.id, !is_secret);
            }
        }
        ItemAction::None
    }

    pub(in crate::app) fn item_copy_action(item: &ClipboardItem) -> ItemAction {
        match item.kind {
            ItemKind::Text | ItemKind::Url | ItemKind::Code | ItemKind::Color => {
                ItemAction::CopyItemText(item.id)
            }
            ItemKind::Secret => ItemAction::CopySecret(item.content.clone()),
            ItemKind::Image => ItemAction::CopyImage(item.id),
            ItemKind::Files => ItemAction::CopyFiles(item.content.clone()),
        }
    }

    pub(super) fn render_header_action_button(
        ui: &mut egui::Ui,
        icon: &'static str,
        label: &str,
        tooltip: &str,
        compact: bool,
    ) -> bool {
        let resp = if compact {
            ui.small_button(icons::button_icon(icon))
        } else {
            ui.small_button(icons::button_label_job(ui, icon, label))
        };
        resp.on_hover_text(tooltip).clicked()
    }

    pub(super) fn render_kind_extra_buttons(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        code_meta: Option<super::super::CodeCardMeta>,
        compact: bool,
    ) -> ItemAction {
        let card = &crate::i18n::current().card;
        let mut action = if item.kind == ItemKind::Url
            && Self::render_header_action_button(
                ui,
                icons::ARROW_SQUARE_OUT,
                &card.open,
                &card.open_link_tooltip,
                compact,
            ) {
            ItemAction::OpenBrowser(item.content.trim().to_string())
        } else {
            ItemAction::None
        };

        // Reuse cached language metadata; only parse/pretty-print after the click.
        let is_json = code_meta
            .and_then(|meta| meta.lang)
            .or_else(|| item.code_language())
            == Some(crate::code::CodeLanguage::Json);
        if is_json
            && Self::render_header_action_button(
                ui,
                icons::BRACKETS_CURLY,
                &card.prettify,
                &card.prettify_json_tooltip,
                compact,
            )
        {
            if let Some(pretty) = crate::code::format_json(&item.content) {
                action = ItemAction::CopyTransformed {
                    content: pretty,
                    toast: format!("{} {}", icons::CHECK, card.toast_json_copied),
                    is_secret: item.kind == ItemKind::Secret,
                };
            }
        }

        if crate::transform::has_strippable_formatting(item)
            && Self::render_header_action_button(
                ui,
                icons::FILE_TEXT,
                &card.raw,
                &card.raw_tooltip,
                compact,
            )
        {
            let raw = crate::transform::strip_source_formatting(&item.content);
            action = ItemAction::CopyTransformed {
                content: raw,
                toast: format!("{} {}", icons::CHECK, card.toast_raw_copied),
                is_secret: item.kind == ItemKind::Secret,
            };
        }

        if item.kind == ItemKind::Image
            && crate::platform::supports_image_ocr()
            && Self::render_header_action_button(
                ui,
                icons::FILE_TEXT,
                &card.extract_text,
                &card.extract_text_tooltip,
                compact,
            )
        {
            action = ItemAction::ExtractTextFromImage(item.id);
        }

        action
    }
}
