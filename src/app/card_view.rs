//! Individual clipboard item card rendering: headers, badges, overlays, and per-kind content.

use super::history_view::ItemAction;
use super::{ClipboardApp, ImageTextureCache};
use crate::db::{ClipboardItem, Database, ItemKind};
use crate::icons;
use eframe::egui;

#[derive(Clone, Copy)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "orthogonal per-frame card rendering flags"
)]
pub(super) struct ItemRenderState<'a> {
    pub(super) is_selected: bool,
    pub(super) shortcut_num: Option<usize>,
    pub(super) should_scroll: bool,
    pub(super) is_revealed: bool,
    pub(super) is_dark: bool,
    pub(super) pulse_remaining: Option<std::time::Duration>,
    pub(super) paste_next_enabled: bool,
    pub(super) is_next_marker: bool,
    pub(super) form_progress: Option<(usize, usize)>,
    pub(super) is_newest_item: bool,
    pub(super) is_minimal: bool,
    pub(super) allow_drag: bool,
    pub(super) stack_mode: super::StackMode,
    pub(super) now: jiff::civil::DateTime,
    /// Whether the source-app segment may be shown on cards (display toggle).
    pub(super) show_source_app: bool,
    /// This app's own source id, used to hide self-copies.
    pub(super) own_source_id: Option<&'a str>,
    /// Set when the latest OS clipboard copy matched this entry byte-for-byte (`repeat_count`).
    pub(super) duplicate_match: Option<u32>,
}

pub(super) struct CardRenderCtx<'a> {
    pub(super) db: &'a Database,
    pub(super) texture_cache: &'a mut ImageTextureCache,
    pub(super) code_meta_cache: &'a mut std::collections::HashMap<i64, super::CodeCardMeta>,
    pub(super) numeric_stats_cache:
        &'a mut std::collections::HashMap<i64, Option<crate::num_stats::NumericSummary>>,
    pub(super) qr_scan_results: &'a std::collections::HashMap<i64, super::QrScanStatus>,
    pub(super) image_decode_budget: &'a mut usize,
    pub(super) ctx: &'a egui::Context,
    pub(super) paste_next_badge: &'a str,
    pub(super) scripts: Option<&'a crate::script::ScriptRegistry>,
    pub(super) search_query: &'a str,
    pub(super) invisible_chars_mode: crate::settings::InvisibleCharsMode,
}

pub(super) struct ImageIndexBadge {
    pub(super) icon: &'static str,
    pub(super) label: String,
    pub(super) is_warning: bool,
    pub(super) is_ocr_snippet: bool,
}

/// Card header width threshold below which the `Copy` action button slims to
/// icon-only (`📋`) to preserve horizontal space for card metadata.
const COMPACT_COPY_BUTTON_MAX_WIDTH: f32 = 680.0;

impl ClipboardApp {
    fn cached_card_meta(
        item: &ClipboardItem,
        cache: &mut std::collections::HashMap<i64, super::CodeCardMeta>,
    ) -> Option<super::CodeCardMeta> {
        matches!(item.kind, ItemKind::Code | ItemKind::Text | ItemKind::Url).then(|| {
            *cache.entry(item.id).or_insert_with(|| {
                let hidden_char_count =
                    super::search_highlight::count_hidden_warning_chars(&item.content);
                match item.kind {
                    ItemKind::Code => super::CodeCardMeta {
                        lang: item.code_language(),
                        line_count: item.content.lines().count(),
                        table_dims: None,
                        hidden_char_count,
                    },
                    ItemKind::Text => super::CodeCardMeta {
                        lang: None,
                        line_count: 0,
                        table_dims: crate::transform::tabular_dimensions(
                            &item.content,
                            item.is_excel,
                        ),
                        hidden_char_count,
                    },
                    _ => super::CodeCardMeta {
                        lang: None,
                        line_count: 0,
                        table_dims: None,
                        hidden_char_count,
                    },
                }
            })
        })
    }

    pub(super) fn cached_numeric_stats<'a>(
        item: &ClipboardItem,
        cache: &'a mut std::collections::HashMap<i64, Option<crate::num_stats::NumericSummary>>,
    ) -> Option<&'a crate::num_stats::NumericSummary> {
        if item.kind != ItemKind::Text {
            return None;
        }
        cache
            .entry(item.id)
            .or_insert_with(|| {
                crate::num_stats::analyze_numeric_data(&item.content, item.kind, item.is_excel)
            })
            .as_ref()
    }

    pub(super) fn render_stat_copy_pill(
        ui: &mut egui::Ui,
        label: &str,
        display_value: &str,
        raw_value: &str,
        extra_tooltip: Option<&str>,
        is_dark: bool,
    ) -> ItemAction {
        let card = &crate::i18n::current().card;
        let pill_fill = if is_dark {
            egui::Color32::from_rgba_unmultiplied(16, 185, 129, 24)
        } else {
            egui::Color32::from_rgba_unmultiplied(5, 150, 105, 18)
        };
        let pill_stroke = if is_dark {
            egui::Color32::from_rgba_unmultiplied(52, 211, 153, 60)
        } else {
            egui::Color32::from_rgba_unmultiplied(5, 150, 105, 55)
        };
        let label_color = crate::theme::text_secondary(is_dark);
        let value_color = if is_dark {
            egui::Color32::from_rgb(110, 231, 183)
        } else {
            egui::Color32::from_rgb(4, 120, 87)
        };

        let mut job = egui::text::LayoutJob::default();
        job.append(
            label,
            0.0,
            egui::TextFormat {
                font_id: egui::FontId::proportional(10.0),
                color: label_color,
                ..Default::default()
            },
        );
        job.append(
            " ",
            0.0,
            egui::TextFormat {
                font_id: egui::FontId::proportional(10.0),
                color: label_color,
                ..Default::default()
            },
        );
        job.append(
            display_value,
            0.0,
            egui::TextFormat {
                font_id: egui::FontId::monospace(10.5),
                color: value_color,
                ..Default::default()
            },
        );

        let tip = extra_tooltip.map_or_else(
            || crate::i18n::fmt1(&card.stat_copy_tooltip, raw_value),
            |extra| {
                format!(
                    "{}\n{extra}",
                    crate::i18n::fmt1(&card.stat_copy_tooltip, raw_value)
                )
            },
        );

        let btn = egui::Button::new(job)
            .fill(pill_fill)
            .stroke(egui::Stroke::new(1.0, pill_stroke))
            .corner_radius(crate::theme::pill_rounding())
            .small();
        if ui.add(btn).on_hover_text(tip).clicked() {
            ItemAction::CopyTransformed {
                content: raw_value.to_string(),
                toast: format!(
                    "{} {}",
                    icons::CHECK,
                    crate::i18n::fmt1(&card.stat_copied_toast, raw_value)
                ),
                is_secret: false,
            }
        } else {
            ItemAction::None
        }
    }

    fn format_series_detail_tooltip(stats: &crate::num_stats::NumericSeriesStats) -> String {
        let card = &crate::i18n::current().card;
        format!(
            "{}: {}  ·  {}: {}  ·  {}: {}",
            card.stat_min,
            stats.format_display(stats.min, false),
            card.stat_max,
            stats.format_display(stats.max, false),
            card.stat_median,
            stats.format_display(stats.median, true),
        )
    }

    fn render_card_numeric_stats_strip(
        ui: &mut egui::Ui,
        summary: &crate::num_stats::NumericSummary,
        is_dark: bool,
    ) -> ItemAction {
        let card = &crate::i18n::current().card;
        let mut action = ItemAction::None;
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.spacing_mut().item_spacing.y = 2.0;

            if let Some(stats) = summary.primary() {
                if let Some(col_name) = stats.label.as_deref() {
                    ui.label(
                        egui::RichText::new(format!("{col_name}:"))
                            .size(10.0)
                            .color(crate::theme::text_secondary(is_dark)),
                    );
                }
                let detail = Self::format_series_detail_tooltip(stats);
                let sum_disp = stats.format_display(stats.sum, false);
                let sum_raw = stats.format_raw(stats.sum, false);
                let act = Self::render_stat_copy_pill(
                    ui,
                    &card.stat_sum,
                    &sum_disp,
                    &sum_raw,
                    Some(&detail),
                    is_dark,
                );
                if !matches!(act, ItemAction::None) {
                    action = act;
                }

                let avg_disp = stats.format_display(stats.average, true);
                let avg_raw = stats.format_raw(stats.average, true);
                let act = Self::render_stat_copy_pill(
                    ui,
                    &card.stat_avg,
                    &avg_disp,
                    &avg_raw,
                    Some(&detail),
                    is_dark,
                );
                if !matches!(act, ItemAction::None) {
                    action = act;
                }

                let count_str = stats.count.to_string();
                let act = Self::render_stat_copy_pill(
                    ui,
                    &card.stat_count,
                    &count_str,
                    &count_str,
                    Some(&detail),
                    is_dark,
                );
                if !matches!(act, ItemAction::None) {
                    action = act;
                }
            } else {
                let mut tip_lines = Vec::with_capacity(summary.series.len());
                for (i, stats) in summary.series.iter().enumerate() {
                    let name = stats
                        .label
                        .as_deref()
                        .map_or_else(|| format!("#{}", i + 1), str::to_string);
                    tip_lines.push(format!(
                        "{name}: {} {} · {} {} ({} {})",
                        card.stat_sum,
                        stats.format_display(stats.sum, false),
                        card.stat_avg,
                        stats.format_display(stats.average, true),
                        card.stat_count,
                        stats.count,
                    ));
                }
                let label = crate::i18n::fmt1(&card.stat_numeric_cols, summary.series.len());
                ui.label(
                    egui::RichText::new(format!("Σ {label}"))
                        .size(10.5)
                        .color(crate::theme::text_secondary(is_dark)),
                )
                .on_hover_text(tip_lines.join("\n"));
            }
        });
        action
    }

    fn render_text_card_body(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        render_ctx: &mut CardRenderCtx<'_>,
        state: ItemRenderState<'_>,
    ) -> ItemAction {
        Self::render_text_content(
            ui,
            &item.content,
            render_ctx.search_query,
            state.is_dark,
            render_ctx.invisible_chars_mode,
        );
        Self::cached_numeric_stats(item, render_ctx.numeric_stats_cache)
            .map_or(ItemAction::None, |summary| {
                Self::render_card_numeric_stats_strip(ui, summary, state.is_dark)
            })
    }

    fn render_item_card_inner(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        render_ctx: &mut CardRenderCtx<'_>,
        state: ItemRenderState<'_>,
        show_action_bar: bool,
    ) -> (ItemAction, bool) {
        let code_meta = Self::cached_card_meta(item, render_ctx.code_meta_cache);
        if state.is_minimal {
            return (
                Self::render_minimal_card_row(ui, item, code_meta, render_ctx, state),
                false,
            );
        }

        let (mut action, kind_meta, is_menu_open) = Self::render_item_header_with_stack(
            ui,
            item,
            render_ctx.paste_next_badge,
            render_ctx.scripts,
            code_meta,
            render_ctx.search_query,
            state,
            show_action_bar,
        );

        ui.add_space(4.0);

        let invisible_mode = render_ctx.invisible_chars_mode;
        let content_action = match item.kind {
            ItemKind::Text => Self::render_text_card_body(ui, item, render_ctx, state),
            ItemKind::Url => Self::render_url_content(
                ui,
                &item.content,
                render_ctx.search_query,
                state.is_dark,
                invisible_mode,
            ),
            ItemKind::Code => Self::render_code_content(
                ui,
                item,
                code_meta,
                render_ctx.search_query,
                state.is_dark,
                invisible_mode,
            ),
            ItemKind::Color => {
                Self::render_color_content(ui, item, render_ctx.search_query, state.is_dark)
            }
            ItemKind::Secret => {
                Self::render_secret_content(
                    ui,
                    &item.content,
                    state.is_revealed,
                    state.is_dark,
                    invisible_mode,
                );
                ItemAction::None
            }
            ItemKind::Image => Self::render_image_content(ui, item, render_ctx, state),
            ItemKind::Files => {
                Self::render_files_content(ui, item, render_ctx.search_query, state.is_dark, false);
                ItemAction::None
            }
        };
        if !matches!(content_action, ItemAction::None) {
            action = content_action;
        }

        if matches!(item.kind, ItemKind::Text | ItemKind::Code) {
            let embedded = item.embedded_colors();
            if !embedded.is_empty() {
                ui.add_space(4.0);
                let color_action = Self::render_embedded_colors(ui, embedded, state.is_dark);
                if !matches!(color_action, ItemAction::None) {
                    action = color_action;
                }
            }
        }

        if let Some(notes) = item.notes.as_deref() {
            ui.add_space(4.0);
            Self::render_highlighted_label(
                ui,
                notes,
                render_ctx.search_query,
                egui::FontId::proportional(11.0),
                crate::theme::text_secondary(state.is_dark),
                None,
                state.is_dark,
                egui::TextWrapMode::Wrap,
            );
        }

        ui.add_space(4.0);
        Self::render_item_footer_meta(
            ui,
            item,
            code_meta,
            kind_meta.as_deref(),
            render_ctx.search_query,
            state,
        );

        (action, is_menu_open)
    }

    fn render_paste_next_menu_items(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        state: ItemRenderState<'_>,
    ) -> ItemAction {
        if !state.paste_next_enabled || item.kind == ItemKind::Files {
            return ItemAction::None;
        }
        let mut action = ItemAction::None;
        let card = &crate::i18n::current().card;
        let dir_arrow = if state.is_newest_item { "↓" } else { "↑" };
        let shortcut_hint = format!("{}+Shift+M", crate::platform::PRIMARY_MODIFIER_NAME);
        if ui
            .button(format!(
                "{dir_arrow} {}",
                crate::i18n::fmt1(&card.menu_paste_next_here, &shortcut_hint)
            ))
            .clicked()
        {
            action = ItemAction::SetPasteNextMarker(item.id);
            ui.close();
        }
        if let Some(cells) = crate::transform::extract_form_mode_cells(item) {
            let count = cells.len();
            if ui
                .button(icons::button_label_job(
                    ui,
                    icons::STACK,
                    &crate::i18n::fmt1(&card.menu_form_queue, count),
                ))
                .on_hover_text(&card.menu_form_queue_tooltip)
                .clicked()
            {
                action = ItemAction::StartFormQueue(item.id);
                ui.close();
            }
        }
        ui.separator();
        action
    }

    fn attach_card_context_menu(
        response: &egui::Response,
        item: &ClipboardItem,
        scripts: Option<&crate::script::ScriptRegistry>,
        state: ItemRenderState<'_>,
    ) -> ItemAction {
        let mut context_action = ItemAction::None;
        response.context_menu(|ui| {
            let paste_act = Self::render_paste_next_menu_items(ui, item, state);
            if !matches!(paste_act, ItemAction::None) {
                context_action = paste_act;
            }
            let menu_act = Self::render_card_transform_menu(ui, item, state.is_revealed, scripts);
            if !matches!(menu_act, ItemAction::None) {
                context_action = menu_act;
            }
        });
        context_action
    }

    fn paint_card_overlays(
        ui: &egui::Ui,
        card_rect: egui::Rect,
        rounding: egui::CornerRadius,
        state: ItemRenderState<'_>,
    ) {
        if state.is_selected {
            // Crisp vertical accent indicator along the left edge of the selected card
            let strip_rect = egui::Rect::from_min_size(
                egui::pos2(card_rect.min.x, card_rect.min.y + 3.0),
                egui::vec2(3.0, (card_rect.height() - 6.0).max(4.0)),
            );
            ui.painter().rect_filled(
                strip_rect,
                egui::CornerRadius {
                    nw: 2,
                    ne: 0,
                    sw: 2,
                    se: 0,
                },
                crate::theme::accent_color(state.is_dark),
            );
        }

        if let Some(remaining) = state.pulse_remaining {
            ui.painter().rect_stroke(
                card_rect,
                rounding,
                egui::Stroke::new(2.0, crate::theme::success_color(state.is_dark)),
                egui::StrokeKind::Inside,
            );
            ui.ctx().request_repaint_after(remaining);
        }
    }

    fn card_frame_colors(
        is_dark: bool,
        is_selected: bool,
        is_hovered: bool,
    ) -> (egui::Color32, egui::Stroke) {
        if is_selected {
            (
                crate::theme::card_fill(is_dark, true),
                crate::theme::card_stroke(is_dark, true),
            )
        } else if is_hovered {
            (
                crate::theme::card_hover_fill(is_dark),
                crate::theme::card_hover_stroke(is_dark),
            )
        } else {
            (
                crate::theme::card_fill(is_dark, false),
                crate::theme::card_stroke(is_dark, false),
            )
        }
    }

    pub(super) fn render_clipboard_item(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        render_ctx: &mut CardRenderCtx<'_>,
        state: ItemRenderState<'_>,
    ) -> (ItemAction, bool) {
        const DRAG_THRESHOLD_PX: f32 = 6.0;

        let card_rect_id = ui.make_persistent_id(("history_card_rect", item.id));
        let card_menu_id = ui.make_persistent_id(("history_card_menu_open", item.id));
        let last_card_rect = ui.ctx().data(|d| d.get_temp::<egui::Rect>(card_rect_id));
        let was_menu_open = ui
            .ctx()
            .data(|d| d.get_temp::<bool>(card_menu_id))
            .unwrap_or(false);
        let is_hovered =
            !state.is_minimal && last_card_rect.is_some_and(|r| ui.rect_contains_pointer(r));
        let show_action_bar = state.is_selected || is_hovered || was_menu_open;
        let (fill, stroke) = Self::card_frame_colors(
            state.is_dark,
            state.is_selected,
            is_hovered || was_menu_open,
        );
        let rounding = crate::theme::card_rounding();
        let shadow = crate::theme::card_shadow(state.is_dark, state.is_selected);
        let card_margin = if state.is_minimal {
            egui::Margin::symmetric(8, 4)
        } else {
            egui::Margin::symmetric(10, 8)
        };
        let can_drag = crate::platform::native_drag_supported()
            && crate::platform::is_item_draggable(item.kind);
        let card_sense = if can_drag {
            egui::Sense::click_and_drag()
        } else {
            egui::Sense::click()
        };

        let scope_resp = ui.scope_builder(
            egui::UiBuilder::new()
                .id_salt(("history_card", item.id))
                .sense(card_sense),
            |ui| {
                ui.style_mut().interaction.selectable_labels = false;
                egui::Frame::group(ui.style())
                    .corner_radius(rounding)
                    .stroke(stroke)
                    .fill(fill)
                    .shadow(shadow)
                    .inner_margin(card_margin)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        Self::render_item_card_inner(ui, item, render_ctx, state, show_action_bar)
                    })
                    .inner
            },
        );

        let (mut action, is_menu_open) = scope_resp.inner;
        let card_resp = scope_resp.response;
        if !state.is_minimal {
            ui.ctx().data_mut(|d| {
                d.insert_temp(card_rect_id, card_resp.rect);
                d.insert_temp(card_menu_id, is_menu_open);
            });
        }

        if state.should_scroll {
            card_resp.scroll_to_me(Some(egui::Align::Center));
        }

        let context_action =
            Self::attach_card_context_menu(&card_resp, item, render_ctx.scripts, state);
        if !matches!(context_action, ItemAction::None) {
            action = context_action;
        }

        let double_clicked = card_resp.double_clicked();
        if double_clicked && matches!(action, ItemAction::None) {
            action = Self::item_copy_action(item);
        }

        if can_drag
            && state.allow_drag
            && matches!(action, ItemAction::None)
            && card_resp.dragged_by(egui::PointerButton::Primary)
        {
            let drag_pos = render_ctx.ctx.input(|i| {
                let origin = i.pointer.press_origin()?;
                let current = i.pointer.interact_pos()?;
                (origin.distance(current) >= DRAG_THRESHOLD_PX).then_some(current)
            });
            if let Some(pointer_pos) = drag_pos {
                action = ItemAction::StartDrag {
                    item_id: item.id,
                    pointer_pos,
                };
            }
        }

        let clicked = card_resp.clicked()
            || double_clicked
            || card_resp.secondary_clicked()
            || !matches!(action, ItemAction::None | ItemAction::Delete(_));

        Self::paint_card_overlays(ui, card_resp.rect, rounding, state);

        (action, clicked)
    }

    fn build_timestamp_galley(
        ui: &egui::Ui,
        item: &ClipboardItem,
        source: Option<&str>,
        search_query: &str,
        is_dark: bool,
        now: jiff::civil::DateTime,
        leading_bullet: bool,
    ) -> std::sync::Arc<egui::Galley> {
        let relative = super::history_view::format_relative_time_from(&item.created_at, now);
        let prefix = if leading_bullet { "• " } else { "" };
        let base_format = egui::TextFormat::simple(
            egui::FontId::proportional(10.0_f32),
            crate::theme::text_secondary(is_dark),
        );
        let mut ts_job = egui::text::LayoutJob::default();
        if let Some(source) = source.filter(|s| !s.is_empty()) {
            ts_job.append(&format!("{prefix}{relative} • "), 0.0, base_format.clone());
            super::search_highlight::append_highlighted_segment(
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

    fn render_timestamp_label(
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

    fn render_hidden_chars_badge(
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
            let summary = super::search_highlight::summarize_hidden_warning_chars(&item.content);
            ui.label(crate::i18n::fmt1(&card.hidden_chars_tooltip, summary));
        });
    }

    fn render_identical_badge(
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

    /// Computes the `via …` segment for the card metadata line, applying the decluttering
    /// rules from `docs/FEATURE_SOURCE_APP.md`: hidden in Minimal mode and when the
    /// display toggle is off, hidden for self-copies, and truncated.
    fn source_segment(item: &ClipboardItem, state: &ItemRenderState<'_>) -> Option<String> {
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
    fn render_item_footer_meta(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        code_meta: Option<super::CodeCardMeta>,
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
                super::search_highlight::count_hidden_warning_chars(&item.content)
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
        });
    }

    fn embedded_color_hint(item: &ClipboardItem) -> String {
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

    fn render_category_pill(
        ui: &mut egui::Ui,
        is_dark: bool,
        kind: ItemKind,
        icon: &str,
        label: &str,
    ) {
        let (text_c, bg_c, stroke_c) = crate::theme::category_pill_colors(is_dark, kind);
        crate::theme::render_pill_tag(ui, icon, label, text_c, bg_c, stroke_c);
    }

    fn render_text_kind_pill(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        code_meta: Option<super::CodeCardMeta>,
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

    fn render_kind_pill_and_meta(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        code_meta: Option<super::CodeCardMeta>,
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
    pub(super) fn render_item_header(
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
            stack_mode: super::StackMode::Lifo,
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

    fn render_form_progress_pill(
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

    fn render_next_marker_pill(
        ui: &mut egui::Ui,
        mode: super::StackMode,
        hotkey_badge: &str,
        is_dark: bool,
    ) {
        let is_fifo = mode == super::StackMode::Fifo;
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

    fn render_item_header_left_meta(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        code_meta: Option<super::CodeCardMeta>,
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
    fn render_item_header_with_stack(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        paste_next_badge: &str,
        scripts: Option<&crate::script::ScriptRegistry>,
        code_meta: Option<super::CodeCardMeta>,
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

    fn render_shortcut_badge(ui: &mut egui::Ui, num: usize, is_selected: bool, is_dark: bool) {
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

    fn merge_item_action(dst: &mut ItemAction, candidate: ItemAction) {
        if !matches!(candidate, ItemAction::None) {
            *dst = candidate;
        }
    }

    fn render_overflow_menu_and_reveal(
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

    fn render_pin_and_copy_buttons(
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

    fn render_item_header_actions(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        scripts: Option<&crate::script::ScriptRegistry>,
        code_meta: Option<super::CodeCardMeta>,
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

    fn render_paste_next_hover_button(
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

    pub(super) fn render_secret_reveal_button(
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

    pub(super) fn render_secret_toggle_button(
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

    pub(super) fn item_copy_action(item: &ClipboardItem) -> ItemAction {
        match item.kind {
            ItemKind::Text | ItemKind::Url | ItemKind::Code | ItemKind::Color => {
                ItemAction::CopyText(item.content.clone())
            }
            ItemKind::Secret => ItemAction::CopySecret(item.content.clone()),
            ItemKind::Image => ItemAction::CopyImage(item.id),
            ItemKind::Files => ItemAction::CopyFiles(item.content.clone()),
        }
    }

    fn render_header_action_button(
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

    fn render_kind_extra_buttons(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        code_meta: Option<super::CodeCardMeta>,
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

    fn render_secret_content(
        ui: &mut egui::Ui,
        content: &str,
        is_revealed: bool,
        is_dark: bool,
        invisible_mode: crate::settings::InvisibleCharsMode,
    ) {
        let warn_c = crate::theme::warning_color(is_dark);
        let card = &crate::i18n::current().card;

        tinted_card_frame(
            is_dark,
            [36, 28, 16, 140],
            [254, 249, 238, 220],
            [120, 90, 40, 140],
            [230, 200, 140, 200],
            egui::Margin::symmetric(10, 8),
        )
        .show(ui, |ui| {
            if is_revealed {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("{} {}", icons::WARNING, card.sensitive))
                            .size(10.5)
                            .color(warn_c)
                            .strong(),
                    );
                    ui.label(
                        egui::RichText::new(&card.double_click_copy)
                            .size(10.0)
                            .color(crate::theme::text_secondary(is_dark)),
                    );
                });
                ui.add_space(4.0);

                let display = super::search_highlight::format_preview_for_search_with_invisibles(
                    content,
                    "",
                    180,
                    invisible_mode.is_enabled(),
                );
                let mut job = egui::text::LayoutJob::default();
                job.append(
                    &display,
                    0.0,
                    egui::TextFormat::simple(
                        egui::FontId::monospace(12.0),
                        crate::theme::text_primary(is_dark),
                    ),
                );
                super::search_highlight::reveal_invisibles_in_job(
                    &mut job,
                    invisible_mode,
                    is_dark,
                );
                ui.add(egui::Label::new(job).wrap());
            } else {
                let char_count = content.chars().take(24).count().max(8);
                let mut bullet_groups = Vec::new();
                let mut remaining = char_count;
                while remaining > 0 {
                    let chunk = remaining.min(4);
                    bullet_groups.push("•".repeat(chunk));
                    remaining -= chunk;
                }
                let bullets_display = bullet_groups.join("  ");

                ui.horizontal(|ui| {
                    ui.label(icons::outlined(icons::LOCK).size(14.0).color(warn_c));
                    ui.add_space(2.0);
                    ui.label(
                        egui::RichText::new(bullets_display)
                            .monospace()
                            .size(13.0)
                            .strong()
                            .color(warn_c),
                    );
                });

                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(&card.encrypted_entry_hint)
                        .size(10.0)
                        .color(crate::theme::text_secondary(is_dark)),
                );
            }
        });
    }

    fn render_code_header_bar(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        lang: crate::code::CodeLanguage,
        is_dark: bool,
    ) -> ItemAction {
        let mut action = ItemAction::None;
        ui.horizontal(|ui| {
            let (dot_rect, _) =
                ui.allocate_exact_size(egui::vec2(36.0, 10.0), egui::Sense::hover());
            let p = ui.painter();
            let cy = dot_rect.center().y;
            let r = 3.5_f32;
            p.circle_filled(
                egui::pos2(dot_rect.min.x + 4.0, cy),
                r,
                egui::Color32::from_rgb(255, 95, 86),
            );
            p.circle_filled(
                egui::pos2(dot_rect.min.x + 15.0, cy),
                r,
                egui::Color32::from_rgb(255, 189, 46),
            );
            p.circle_filled(
                egui::pos2(dot_rect.min.x + 26.0, cy),
                r,
                egui::Color32::from_rgb(39, 201, 63),
            );

            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(lang.name())
                    .monospace()
                    .size(10.0)
                    .color(crate::theme::text_secondary(is_dark)),
            );

            if matches!(
                lang,
                crate::code::CodeLanguage::Json
                    | crate::code::CodeLanguage::Dax
                    | crate::code::CodeLanguage::PowerQuery
            ) {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let card = &crate::i18n::current().card;
                    let hover = match lang {
                        crate::code::CodeLanguage::Dax => card.prettify_dax_tooltip.as_str(),
                        crate::code::CodeLanguage::PowerQuery => card.prettify_pq_tooltip.as_str(),
                        _ => card.prettify_json_tooltip.as_str(),
                    };
                    if ui
                        .small_button(icons::button_label_job(
                            ui,
                            icons::BRACKETS_CURLY,
                            &card.prettify,
                        ))
                        .on_hover_text(hover)
                        .clicked()
                    {
                        let transform = match lang {
                            crate::code::CodeLanguage::Dax => {
                                crate::transform::TextTransform::DaxPrettify
                            }
                            crate::code::CodeLanguage::PowerQuery => {
                                crate::transform::TextTransform::PowerQueryPrettify
                            }
                            _ => crate::transform::TextTransform::JsonPrettify,
                        };
                        if let Ok(out) = transform.apply_with_summary(&item.content) {
                            action = ItemAction::CopyTransformed {
                                content: out.text,
                                toast: transform.toast_for_output(out.summary.as_deref()),
                                is_secret: item.kind == ItemKind::Secret,
                            };
                        }
                    }
                });
            }
        });
        action
    }

    fn render_code_content(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        code_meta: Option<super::CodeCardMeta>,
        search_query: &str,
        is_dark: bool,
        invisible_mode: crate::settings::InvisibleCharsMode,
    ) -> ItemAction {
        let lang = code_meta
            .and_then(|meta| meta.lang)
            .or_else(|| item.code_language())
            .unwrap_or(crate::code::CodeLanguage::Rust);

        let mut action = ItemAction::None;

        let canvas_fill = if is_dark {
            egui::Color32::from_rgb(20, 21, 26)
        } else {
            egui::Color32::from_rgb(243, 244, 248)
        };
        let canvas_stroke = if is_dark {
            egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(45, 48, 58))
        } else {
            egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(218, 220, 228))
        };

        egui::Frame::canvas(ui.style())
            .corner_radius(6)
            .fill(canvas_fill)
            .stroke(canvas_stroke)
            .inner_margin(egui::Margin {
                left: 8,
                right: 8,
                top: 6,
                bottom: 8,
            })
            .show(ui, |ui| {
                action = Self::render_code_header_bar(ui, item, lang, is_dark);

                ui.add_space(3.0);
                let sep_color = if is_dark {
                    egui::Color32::from_rgb(38, 40, 48)
                } else {
                    egui::Color32::from_rgb(228, 230, 236)
                };
                let (sep_rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 1.0),
                    egui::Sense::hover(),
                );
                ui.painter().rect_filled(sep_rect, 0, sep_color);
                ui.add_space(4.0);

                let display_text =
                    super::search_highlight::build_code_preview_for_search_with_invisibles(
                        &item.content,
                        search_query,
                        8,
                        invisible_mode.is_enabled(),
                    );

                // Skip syntax highlighting for offscreen code cards so summoning a large history
                // stays fast; plain monospace preserves identical line height for scrolling.
                let approx_rect = egui::Rect::from_min_size(
                    ui.cursor().min,
                    egui::vec2(ui.available_width().max(1.0), 140.0),
                );
                if ui.is_rect_visible(approx_rect) {
                    let mut job =
                        crate::code::highlight_code(ui.ctx(), ui.style(), &display_text, lang);
                    super::search_highlight::apply_highlights_to_job(
                        &mut job,
                        search_query,
                        is_dark,
                    );
                    super::search_highlight::reveal_invisibles_in_job(
                        &mut job,
                        invisible_mode,
                        is_dark,
                    );
                    ui.add(egui::Label::new(job));
                } else {
                    ui.add(egui::Label::new(
                        egui::RichText::new(&display_text).monospace().size(11.5),
                    ));
                }

                Self::render_match_count_hint(ui, &item.content, search_query, is_dark);
            });

        action
    }

    fn render_color_content(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        search_query: &str,
        is_dark: bool,
    ) -> ItemAction {
        let Some(parsed) = item.parsed_color() else {
            Self::render_text_content(
                ui,
                &item.content,
                search_query,
                is_dark,
                crate::settings::InvisibleCharsMode::Off,
            );
            return ItemAction::None;
        };

        let mut action = ItemAction::None;

        ui.horizontal(|ui| {
            Self::render_color_swatch(ui, parsed);

            ui.vertical(|ui| {
                Self::render_color_hex_row(ui, parsed, search_query, is_dark);

                let btn_action = Self::render_color_format_buttons(ui, parsed, &item.content);
                if !matches!(btn_action, ItemAction::None) {
                    action = btn_action;
                }
            });
        });

        action
    }

    fn render_color_hex_row(
        ui: &mut egui::Ui,
        parsed: crate::color::ParsedColor,
        search_query: &str,
        is_dark: bool,
    ) {
        ui.horizontal(|ui| {
            let hex = parsed.to_hex();
            Self::render_highlighted_label(
                ui,
                &hex,
                search_query,
                egui::FontId::monospace(13.0),
                crate::theme::text_primary(is_dark),
                None,
                is_dark,
                egui::TextWrapMode::Extend,
            );

            let opacity_pct = u32::from(parsed.a) * 100 / 255;
            let opacity_note = if parsed.a < 255 {
                format!(" • {opacity_pct}% alpha")
            } else {
                String::new()
            };

            ui.label(
                egui::RichText::new(format!("{}{}", parsed.to_rgb_string(), opacity_note))
                    .monospace()
                    .size(11.0)
                    .color(crate::theme::text_secondary(is_dark)),
            );
        });
    }

    fn render_basic_color_copy_buttons(
        ui: &mut egui::Ui,
        color: crate::color::ParsedColor,
    ) -> ItemAction {
        let mut action = ItemAction::None;
        let card = &crate::i18n::current().card;
        for (btn_label, value, kind_label) in [
            ("# HEX", color.to_hex(), "HEX"),
            ("RGB", color.to_rgb_string(), "RGB"),
            ("HSL", color.to_hsl_string(), "HSL"),
        ] {
            if ui
                .small_button(btn_label)
                .on_hover_text(crate::i18n::fmt1(&card.copy_value, &value))
                .clicked()
            {
                action = ItemAction::CopyColor(value, kind_label.to_string());
            }
        }
        action
    }

    fn render_color_format_buttons(
        ui: &mut egui::Ui,
        parsed: crate::color::ParsedColor,
        raw_content: &str,
    ) -> ItemAction {
        let mut action = ItemAction::None;
        ui.horizontal(|ui| {
            action = Self::render_basic_color_copy_buttons(ui, parsed);

            if crate::color::is_eight_digit_hex(raw_content) {
                if let Some(argb) = crate::color::parse_argb_hex(raw_content) {
                    if ui
                        .small_button("ARGB")
                        .on_hover_text(&crate::i18n::current().card.argb_tooltip)
                        .clicked()
                    {
                        action = ItemAction::CopyColor(argb.to_rgb_string(), "ARGB".to_string());
                    }
                }
            }
        });
        action
    }

    fn paint_color_swatch(
        painter: &egui::Painter,
        rect: egui::Rect,
        parsed: crate::color::ParsedColor,
        r_radius: u8,
    ) {
        if parsed.a == 255 {
            // Fully opaque color: clean solid rounded fill
            painter.rect_filled(rect, r_radius, parsed.to_color32());
        } else {
            // Semi-transparent color:
            // Left half: Pure opaque base color (clearly identifies true hue)
            // Right half: Translucent color rendered over a standard light checkerboard
            let half_w = rect.width() / 2.0;
            let left_rect = egui::Rect::from_min_size(rect.min, egui::vec2(half_w, rect.height()));
            let right_rect = egui::Rect::from_min_size(
                rect.min + egui::vec2(half_w, 0.0),
                egui::vec2(half_w, rect.height()),
            );

            // Left half: Opaque base color
            painter.rect_filled(
                left_rect,
                egui::CornerRadius {
                    nw: r_radius,
                    ne: 0,
                    sw: r_radius,
                    se: 0,
                },
                egui::Color32::from_rgb(parsed.r, parsed.g, parsed.b),
            );

            // Right half: Light checkerboard base
            painter.rect_filled(
                right_rect,
                egui::CornerRadius {
                    nw: 0,
                    ne: r_radius,
                    sw: 0,
                    se: r_radius,
                },
                egui::Color32::from_gray(245),
            );

            let cell = (rect.height() / 4.0).clamp(3.0, 6.0);
            let q_top_left = egui::Rect::from_min_size(right_rect.min, egui::vec2(cell, cell));
            let q_mid = egui::Rect::from_min_size(
                right_rect.min + egui::vec2(cell, cell),
                egui::vec2(cell, cell),
            );
            painter.rect_filled(q_top_left, 0, egui::Color32::from_gray(190));
            painter.rect_filled(q_mid, 0, egui::Color32::from_gray(190));

            // Alpha overlay on right half
            painter.rect_filled(
                right_rect,
                egui::CornerRadius {
                    nw: 0,
                    ne: r_radius,
                    sw: 0,
                    se: r_radius,
                },
                parsed.to_color32(),
            );

            // Subtle divider line between opaque and alpha preview
            painter.line_segment(
                [
                    egui::pos2(rect.min.x + half_w, rect.min.y),
                    egui::pos2(rect.min.x + half_w, rect.max.y),
                ],
                egui::Stroke::new(1.0_f32, egui::Color32::from_black_alpha(50)),
            );
        }

        // Tactile enameled tile sheen on top 38%
        if rect.height() >= 12.0 && rect.width() >= 12.0 {
            let sheen_h = (rect.height() * 0.38).round().max(3.0);
            let sheen_rect = egui::Rect::from_min_size(
                rect.min + egui::vec2(1.0, 1.0),
                egui::vec2(rect.width() - 2.0, sheen_h),
            );
            painter.rect_filled(
                sheen_rect,
                egui::CornerRadius {
                    nw: r_radius.saturating_sub(1),
                    ne: r_radius.saturating_sub(1),
                    sw: 0,
                    se: 0,
                },
                egui::Color32::from_white_alpha(32),
            );
        }

        // Crisp double border: dark inner shadow stroke + soft white outer highlight
        painter.rect_stroke(
            rect,
            r_radius,
            egui::Stroke::new(1.0_f32, egui::Color32::from_black_alpha(35)),
            egui::StrokeKind::Inside,
        );
        painter.rect_stroke(
            rect,
            r_radius,
            egui::Stroke::new(1.0_f32, egui::Color32::from_white_alpha(45)),
            egui::StrokeKind::Inside,
        );
    }

    fn render_color_tooltip(ui: &mut egui::Ui, parsed: crate::color::ParsedColor) {
        let card = &crate::i18n::current().card;
        if parsed.a == 255 {
            ui.label(crate::i18n::fmt1(&card.color_label, parsed.to_hex()));
            ui.label(crate::i18n::fmt1(&card.rgb_label, parsed.to_rgb_string()));
            ui.label(crate::i18n::fmt1(&card.hsl_label, parsed.to_hsl_string()));
        } else {
            let opacity_pct = u32::from(parsed.a) * 100 / 255;
            let hex = format!("{:02X}{:02X}{:02X}", parsed.r, parsed.g, parsed.b);
            ui.label(crate::i18n::fmt1(&card.opaque_left_label, hex));
            ui.label(crate::i18n::fmt1(&card.opacity_right_label, opacity_pct));
            ui.label(crate::i18n::fmt1(&card.rgba_label, parsed.to_rgb_string()));
            ui.label(crate::i18n::fmt1(&card.hsla_label, parsed.to_hsl_string()));
        }
    }

    fn render_color_swatch(ui: &mut egui::Ui, parsed: crate::color::ParsedColor) {
        let (rect, response) = ui.allocate_exact_size(egui::vec2(48.0, 34.0), egui::Sense::hover());
        Self::paint_color_swatch(ui.painter(), rect, parsed, 6);
        response.on_hover_ui(|ui| {
            Self::render_color_tooltip(ui, parsed);
        });
    }

    fn render_mini_color_swatch(
        ui: &mut egui::Ui,
        parsed: crate::color::ParsedColor,
    ) -> egui::Response {
        let (rect, response) = ui.allocate_exact_size(egui::vec2(22.0, 16.0), egui::Sense::click());
        Self::paint_color_swatch(ui.painter(), rect, parsed, 3);
        response.on_hover_ui(|ui| {
            Self::render_color_tooltip(ui, parsed);
        })
    }

    fn render_embedded_colors(
        ui: &mut egui::Ui,
        colors: &[crate::color::ParsedColor],
        is_dark: bool,
    ) -> ItemAction {
        const VISIBLE: usize = 3;
        let mut action = ItemAction::None;

        ui.vertical(|ui| {
            ui.label(
                egui::RichText::new(format!(
                    "{} {}",
                    icons::PALETTE,
                    crate::i18n::current().card.colors_heading
                ))
                .size(11.0)
                .color(crate::theme::warning_color(is_dark))
                .strong(),
            );

            let (bg, stroke) = if is_dark {
                (
                    egui::Color32::from_white_alpha(8),
                    egui::Stroke::new(1.0_f32, egui::Color32::from_white_alpha(24)),
                )
            } else {
                (
                    egui::Color32::from_black_alpha(10),
                    egui::Stroke::new(1.0_f32, egui::Color32::from_black_alpha(25)),
                )
            };

            for &color in colors.iter().take(VISIBLE) {
                let chip_action = Self::render_embedded_color_chip(ui, color, bg, stroke, is_dark);
                if !matches!(chip_action, ItemAction::None) {
                    action = chip_action;
                }
            }
            if colors.len() > VISIBLE {
                egui::CollapsingHeader::new(crate::i18n::fmt1(
                    &crate::i18n::current().card.more_colors,
                    colors.len() - VISIBLE,
                ))
                .id_salt(("more_colors", colors.len(), colors[0].to_hex()))
                .show(ui, |ui| {
                    for &color in &colors[VISIBLE..] {
                        let chip_action =
                            Self::render_embedded_color_chip(ui, color, bg, stroke, is_dark);
                        if !matches!(chip_action, ItemAction::None) {
                            action = chip_action;
                        }
                    }
                });
            }
        });

        action
    }

    fn render_embedded_color_chip(
        ui: &mut egui::Ui,
        color: crate::color::ParsedColor,
        bg: egui::Color32,
        stroke: egui::Stroke,
        is_dark: bool,
    ) -> ItemAction {
        let mut action = ItemAction::None;
        egui::Frame::new()
            .fill(bg)
            .stroke(stroke)
            .corner_radius(4)
            .inner_margin(egui::Margin::symmetric(5, 2))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let swatch_res = Self::render_mini_color_swatch(ui, color);
                    if swatch_res.clicked() {
                        action = ItemAction::CopyColor(color.to_hex(), "HEX".to_string());
                    } else if swatch_res.hovered() {
                        ui.output_mut(|o| o.cursor_icon = egui::CursorIcon::PointingHand);
                    }

                    let hex_label = ui.add(
                        egui::Label::new(
                            egui::RichText::new(color.to_hex())
                                .monospace()
                                .size(11.0)
                                .strong()
                                .color(crate::theme::text_primary(is_dark)),
                        )
                        .sense(egui::Sense::click()),
                    );
                    if hex_label.clicked() {
                        action = ItemAction::CopyColor(color.to_hex(), "HEX".to_string());
                    } else if hex_label.hovered() {
                        ui.output_mut(|o| o.cursor_icon = egui::CursorIcon::PointingHand);
                    }

                    let format_action = Self::render_basic_color_copy_buttons(ui, color);
                    if !matches!(format_action, ItemAction::None) {
                        action = format_action;
                    }
                    if color.a < 255
                        && ui
                            .small_button("ARGB")
                            .on_hover_text(&crate::i18n::current().card.argb_tooltip)
                            .clicked()
                    {
                        let argb_hex = format!(
                            "#{:02X}{:02X}{:02X}{:02X}",
                            color.a, color.r, color.g, color.b
                        );
                        action = ItemAction::CopyColor(argb_hex, "ARGB".to_string());
                    }
                });
            });
        action
    }

    pub(super) fn format_display_preview(content: &str, max_chars: usize) -> String {
        super::search_highlight::format_plain_prefix(content, max_chars)
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "shared label helper encapsulating font, color, wrapping, and search highlight"
    )]
    fn render_highlighted_label(
        ui: &mut egui::Ui,
        text: &str,
        search_query: &str,
        font_id: egui::FontId,
        color: egui::Color32,
        line_height: Option<f32>,
        is_dark: bool,
        wrap_mode: egui::TextWrapMode,
    ) {
        let mut base_format = egui::TextFormat::simple(font_id, color);
        base_format.line_height = line_height;
        let job = super::search_highlight::build_highlighted_job(
            text,
            search_query,
            base_format,
            is_dark,
        );
        ui.add(egui::Label::new(job).wrap_mode(wrap_mode));
    }

    fn render_url_content(
        ui: &mut egui::Ui,
        content: &str,
        search_query: &str,
        is_dark: bool,
        invisible_mode: crate::settings::InvisibleCharsMode,
    ) -> ItemAction {
        let trimmed = content.trim();
        let (host, path_display) = url::Url::parse(trimmed).map_or_else(
            |_| ("link".to_string(), trimmed.to_string()),
            |parsed_url| {
                let h = parsed_url.host_str().unwrap_or("link").to_string();
                let mut p = parsed_url.path().to_string();
                if let Some(q) = parsed_url.query() {
                    p.push('?');
                    p.push_str(q);
                }
                if p == "/" {
                    p = String::new();
                }
                (h, p)
            },
        );

        let mut action = ItemAction::None;
        let link_color = crate::theme::link_color(is_dark);

        tinted_card_frame(
            is_dark,
            [20, 35, 60, 60],
            [235, 243, 255, 180],
            [40, 70, 120, 70],
            [180, 210, 250, 180],
            egui::Margin::symmetric(8, 6),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(icons::outlined(icons::LINK).size(13.0).color(link_color));

                Self::render_highlighted_label(
                    ui,
                    &host,
                    search_query,
                    egui::FontId::proportional(12.5),
                    link_color,
                    None,
                    is_dark,
                    egui::TextWrapMode::Extend,
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .small_button(icons::button_label_job(
                            ui,
                            icons::ARROW_SQUARE_OUT,
                            &crate::i18n::current().card.open,
                        ))
                        .on_hover_text(&crate::i18n::current().card.open_link_tooltip)
                        .clicked()
                    {
                        action = ItemAction::OpenBrowser(trimmed.to_string());
                    }
                });
            });

            if invisible_mode.is_enabled() {
                ui.add_space(2.0);
                let raw_preview =
                    super::search_highlight::format_preview_for_search_with_invisibles(
                        content,
                        search_query,
                        140,
                        true,
                    );
                let mut base_format = egui::TextFormat::simple(
                    egui::FontId::monospace(10.5),
                    crate::theme::text_secondary(is_dark),
                );
                base_format.line_height = Some(15.0);
                let mut job = super::search_highlight::build_highlighted_job(
                    &raw_preview,
                    search_query,
                    base_format,
                    is_dark,
                );
                super::search_highlight::reveal_invisibles_in_job(
                    &mut job,
                    invisible_mode,
                    is_dark,
                );
                ui.add(egui::Label::new(job).wrap_mode(egui::TextWrapMode::Wrap));
            } else if !path_display.is_empty() {
                ui.add_space(2.0);
                let display_path = super::search_highlight::format_preview_for_search(
                    &path_display,
                    search_query,
                    120,
                );
                Self::render_highlighted_label(
                    ui,
                    &display_path,
                    search_query,
                    egui::FontId::proportional(11.0),
                    crate::theme::text_secondary(is_dark),
                    Some(15.0),
                    is_dark,
                    egui::TextWrapMode::Wrap,
                );
            }
        });

        action
    }

    fn render_match_count_hint(
        ui: &mut egui::Ui,
        content: &str,
        search_query: &str,
        is_dark: bool,
    ) {
        if search_query.trim().is_empty() {
            return;
        }
        let count = super::search_highlight::count_case_insensitive_matches(content, search_query);
        if count > 1 {
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new(crate::i18n::fmt1(
                    &crate::i18n::current().chrome.match_plural,
                    count,
                ))
                .size(10.0)
                .color(crate::theme::text_secondary(is_dark)),
            );
        }
    }

    fn render_text_content(
        ui: &mut egui::Ui,
        content: &str,
        search_query: &str,
        is_dark: bool,
        invisible_mode: crate::settings::InvisibleCharsMode,
    ) {
        let preview = super::search_highlight::format_preview_for_search_with_invisibles(
            content,
            search_query,
            180,
            invisible_mode.is_enabled(),
        );

        let mut base_format = egui::TextFormat::simple(
            egui::FontId::proportional(12.5),
            crate::theme::text_primary(is_dark),
        );
        base_format.line_height = Some(17.0);
        let mut job = super::search_highlight::build_highlighted_job(
            &preview,
            search_query,
            base_format,
            is_dark,
        );
        super::search_highlight::reveal_invisibles_in_job(&mut job, invisible_mode, is_dark);
        ui.add(egui::Label::new(job).wrap_mode(egui::TextWrapMode::Wrap));
        Self::render_match_count_hint(ui, content, search_query, is_dark);
    }

    fn image_preview_size(width: Option<u32>, height: Option<u32>, max_width: f32) -> egui::Vec2 {
        const MAX_H: f32 = 160.0;
        let max_w = max_width.clamp(80.0, 340.0);
        match (width, height) {
            (Some(w), Some(h)) if w > 0 && h > 0 => {
                #[allow(clippy::cast_precision_loss)]
                let (w, h) = (w as f32, h as f32);
                let scale = (max_w / w).min(MAX_H / h).min(1.0);
                egui::vec2(w * scale, h * scale)
            }
            _ => egui::vec2(max_w, 120.0),
        }
    }

    /// Computes an adaptive OCR snippet character budget based on the available pane width
    /// and height so wide windows display substantially more extracted text.
    #[must_use]
    pub(super) fn ocr_snippet_char_budget(
        pane_width: f32,
        max_height: f32,
        side_by_side: bool,
    ) -> usize {
        let chars_per_line = (pane_width.max(120.0) / 6.2).floor();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        if side_by_side {
            let lines = (max_height.max(48.0) / 15.0).floor().clamp(3.0, 8.0);
            let raw = (chars_per_line * lines * 0.88) as usize;
            raw.clamp(80, 480)
        } else {
            let raw = (chars_per_line * 2.0) as usize;
            raw.clamp(60, 200)
        }
    }

    fn render_image_qr_section(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        qr_scan_results: &std::collections::HashMap<i64, super::QrScanStatus>,
        search_query: &str,
        is_dark: bool,
    ) -> ItemAction {
        let card = &crate::i18n::current().card;
        if let Some(status) = qr_scan_results.get(&item.id) {
            match status {
                super::QrScanStatus::Scanning => {
                    ui.label(&card.qr_scanning);
                    ItemAction::None
                }
                super::QrScanStatus::Complete(payloads) if payloads.is_empty() => {
                    ui.label(&card.qr_none);
                    ItemAction::None
                }
                super::QrScanStatus::Complete(payloads) => {
                    Self::render_qr_payloads(ui, payloads, search_query, is_dark)
                }
                super::QrScanStatus::Failed => {
                    ui.label(&card.qr_failed);
                    ItemAction::None
                }
            }
        } else if !item.qr_payloads.is_empty() {
            Self::render_qr_payloads(ui, &item.qr_payloads, search_query, is_dark)
        } else {
            ItemAction::None
        }
    }

    fn render_image_thumbnail(
        ui: &mut egui::Ui,
        texture: Option<&egui::TextureHandle>,
        item: &ClipboardItem,
        max_width: f32,
        is_dark: bool,
    ) {
        if let Some(texture) = texture {
            ui.add(
                egui::Image::new(texture).max_size(egui::vec2(max_width.clamp(80.0, 340.0), 160.0)),
            );
            if let (Some(w), Some(h)) = (item.width, item.height) {
                ui.label(
                    egui::RichText::new(crate::i18n::fmt2(
                        &crate::i18n::current().card.dimensions_px,
                        w,
                        h,
                    ))
                    .size(10.0)
                    .color(crate::theme::text_secondary(is_dark)),
                );
            }
        } else {
            ui.label(
                egui::RichText::new(&crate::i18n::current().card.image_preview_failed)
                    .color(crate::theme::text_secondary(is_dark)),
            );
        }
    }

    fn render_image_content(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        render_ctx: &mut CardRenderCtx<'_>,
        state: ItemRenderState<'_>,
    ) -> ItemAction {
        const SIDE_GAP: f32 = 12.0;
        const MIN_SIDE_WIDTH: f32 = 180.0;

        let mut action = ItemAction::None;
        let max_thumb_width = ui.available_width().clamp(80.0, 340.0);
        let preview_size = Self::image_preview_size(item.width, item.height, max_thumb_width);
        let preview_rect = egui::Rect::from_min_size(ui.cursor().min, preview_size);
        let is_visible = ui.is_rect_visible(preview_rect);

        if !render_ctx.texture_cache.is_cached(item.id) {
            if !is_visible {
                // Offscreen image: reserve exact layout space without fetching or decoding PNG.
                ui.allocate_exact_size(preview_size, egui::Sense::hover());
                if let (Some(w), Some(h)) = (item.width, item.height) {
                    ui.label(
                        egui::RichText::new(crate::i18n::fmt2(
                            &crate::i18n::current().card.dimensions_px,
                            w,
                            h,
                        ))
                        .size(10.0)
                        .color(crate::theme::text_secondary(state.is_dark)),
                    );
                }
                return action;
            }
            if *render_ctx.image_decode_budget == 0 {
                // Defer remaining visible image decodes to the next frame for instant first paint.
                ui.allocate_exact_size(preview_size, egui::Sense::hover());
                if let (Some(w), Some(h)) = (item.width, item.height) {
                    ui.label(
                        egui::RichText::new(crate::i18n::fmt2(
                            &crate::i18n::current().card.dimensions_px,
                            w,
                            h,
                        ))
                        .size(10.0)
                        .color(crate::theme::text_secondary(state.is_dark)),
                    );
                }
                render_ctx.ctx.request_repaint();
                return action;
            }
            *render_ctx.image_decode_budget -= 1;
        }

        let texture = render_ctx
            .texture_cache
            .get_or_load(item.id, render_ctx.db, render_ctx.ctx);
        let qr_scan_results = render_ctx.qr_scan_results;
        let search_query = render_ctx.search_query;

        let has_side_content = item.ocr_text.is_some()
            || !item.qr_payloads.is_empty()
            || qr_scan_results.contains_key(&item.id);
        let right_width = ui.available_width() - preview_size.x - SIDE_GAP;

        if has_side_content && right_width >= MIN_SIDE_WIDTH {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    Self::render_image_thumbnail(ui, texture, item, max_thumb_width, state.is_dark);
                });
                ui.add_space(SIDE_GAP);
                ui.allocate_ui_with_layout(
                    egui::vec2(right_width, preview_size.y),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        let budget =
                            Self::ocr_snippet_char_budget(right_width, preview_size.y, true);
                        Self::render_image_index_badge(
                            ui,
                            item,
                            search_query,
                            state.is_dark,
                            budget,
                            true,
                        );
                        action = Self::render_image_qr_section(
                            ui,
                            item,
                            qr_scan_results,
                            search_query,
                            state.is_dark,
                        );
                    },
                );
            });
        } else {
            Self::render_image_thumbnail(ui, texture, item, max_thumb_width, state.is_dark);
            let budget = Self::ocr_snippet_char_budget(ui.available_width(), 32.0, false);
            Self::render_image_index_badge(ui, item, search_query, state.is_dark, budget, false);
            action = Self::render_image_qr_section(
                ui,
                item,
                qr_scan_results,
                search_query,
                state.is_dark,
            );
        }

        action
    }

    /// Collapses OCR text into a single-line preview capped at `max_chars` characters.
    /// When `search_query` matches inside the text, centers the snippet around the match.
    pub(super) fn format_ocr_snippet(
        ocr_text: &str,
        search_query: &str,
        max_chars: usize,
    ) -> Option<String> {
        if max_chars == 0 {
            return None;
        }
        let mut normalized = String::with_capacity(ocr_text.len().min(512));
        let mut prev_space = true;
        for ch in ocr_text.chars() {
            if matches!(
                ch,
                '\u{FE0E}' | '\u{FE0F}' | '\u{200B}' | '\u{200D}' | '\u{FEFF}'
            ) {
                continue;
            }
            if ch.is_whitespace() {
                if !prev_space {
                    normalized.push(' ');
                    prev_space = true;
                }
            } else {
                normalized.push(ch);
                prev_space = false;
            }
        }
        if normalized.ends_with(' ') {
            normalized.pop();
        }
        if normalized.is_empty() {
            return None;
        }

        let chars: Vec<char> = normalized.chars().collect();
        if chars.len() <= max_chars {
            return Some(normalized);
        }

        let query = search_query.trim();
        let start_char =
            if query.is_empty() {
                0
            } else {
                super::search_highlight::find_first_case_insensitive_range(&normalized, query)
                    .map_or(0, |(byte_start, _)| {
                        let match_char = normalized[..byte_start].chars().count().min(chars.len());
                        let max_start = chars.len().saturating_sub(max_chars);
                        match_char.saturating_sub(max_chars / 3).min(max_start)
                    })
            };

        let end_char = (start_char + max_chars).min(chars.len());
        let mut out = String::with_capacity(max_chars * 4 + 6);
        if start_char > 0 {
            out.push('…');
        }
        for &ch in &chars[start_char..end_char] {
            out.push(ch);
        }
        if end_char < chars.len() {
            out.push('…');
        }
        Some(out)
    }

    /// Computes the derived-text badge for an image card using the default 60-character cap.
    /// Suppresses any OCR snippet when `item.ocr_looks_secret` is set.
    #[cfg(test)]
    pub(super) fn image_index_badge_parts(
        item: &ClipboardItem,
        search_query: &str,
    ) -> Option<ImageIndexBadge> {
        Self::image_index_badge_parts_with_budget(item, search_query, 60)
    }

    /// Computes the derived-text badge for an image card with a caller-supplied character budget.
    /// Suppresses any OCR snippet when `item.ocr_looks_secret` is set.
    pub(super) fn image_index_badge_parts_with_budget(
        item: &ClipboardItem,
        search_query: &str,
        max_chars: usize,
    ) -> Option<ImageIndexBadge> {
        if item.ocr_text.is_none() && item.qr_payloads.is_empty() {
            return None;
        }
        if item.ocr_looks_secret {
            return Some(ImageIndexBadge {
                icon: icons::WARNING,
                label: crate::i18n::current().card.possible_secret_ocr.clone(),
                is_warning: true,
                is_ocr_snippet: false,
            });
        }
        let snippet = item
            .ocr_text
            .as_deref()
            .and_then(|text| Self::format_ocr_snippet(text, search_query, max_chars));
        let (label, is_ocr_snippet) = snippet.map_or_else(
            || (crate::i18n::current().card.searchable_text.clone(), false),
            |s| (s, true),
        );
        Some(ImageIndexBadge {
            icon: icons::MAGNIFYING_GLASS,
            label,
            is_warning: false,
            is_ocr_snippet,
        })
    }

    /// Shows a responsive OCR preview (wrapped side-by-side when space allows, or compact stacked)
    /// when this image has derived text, with a warning disclosure and no snippet when OCR text
    /// looks like a credential.
    fn render_image_index_badge(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        search_query: &str,
        is_dark: bool,
        max_chars: usize,
        wrap_multiline: bool,
    ) {
        let Some(badge) = Self::image_index_badge_parts_with_budget(item, search_query, max_chars)
        else {
            return;
        };
        let color = if badge.is_warning {
            crate::theme::warning_color(is_dark)
        } else {
            crate::theme::text_secondary(is_dark)
        };
        let text = format!("{} {}", badge.icon, badge.label);
        let highlight_query = if badge.is_ocr_snippet {
            search_query
        } else {
            ""
        };
        Self::render_highlighted_label(
            ui,
            &text,
            highlight_query,
            egui::FontId::proportional(10.5),
            color,
            wrap_multiline.then_some(15.0),
            is_dark,
            egui::TextWrapMode::Wrap,
        );
    }

    fn render_qr_payloads(
        ui: &mut egui::Ui,
        payloads: &[String],
        search_query: &str,
        is_dark: bool,
    ) -> ItemAction {
        let mut action = ItemAction::None;
        let text_color = crate::theme::text_primary(is_dark);
        for payload in payloads {
            ui.horizontal_wrapped(|ui| {
                let display =
                    super::search_highlight::format_preview_for_search(payload, search_query, 120);
                Self::render_highlighted_label(
                    ui,
                    &display,
                    search_query,
                    egui::FontId::proportional(10.5),
                    text_color,
                    None,
                    is_dark,
                    egui::TextWrapMode::Wrap,
                );
                let card = &crate::i18n::current().card;
                if super::history_view::sanitize_browser_url(payload).is_some()
                    && ui.small_button(&card.open).clicked()
                {
                    action = ItemAction::OpenBrowser(payload.clone());
                }
                if ui.small_button(&card.copy).clicked() {
                    action = ItemAction::CopyText(payload.clone());
                }
            });
        }
        action
    }

    fn render_files_content(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        search_query: &str,
        is_dark: bool,
        is_minimal: bool,
    ) {
        const MAX_PREVIEW_FILES: usize = 3;

        let files = item.file_refs();
        if files.is_empty() {
            ui.label(
                egui::RichText::new(&crate::i18n::current().card.invalid_file_ref)
                    .size(11.5)
                    .color(crate::theme::text_secondary(is_dark)),
            );
            return;
        }

        let (accent_c, _, _) = crate::theme::category_pill_colors(is_dark, ItemKind::Files);
        let text_primary = crate::theme::text_primary(is_dark);
        let text_secondary = crate::theme::text_secondary(is_dark);

        if is_minimal {
            let start = super::search_highlight::files_preview_start_index(
                files,
                1,
                search_query,
                |entry| entry.display_name.as_str(),
            );
            let shown = &files[start];
            let icon = if shown.is_dir_hint {
                icons::FOLDER
            } else {
                icons::FILE_GENERIC
            };
            let summary = if files.len() > 1 {
                format!("{}  (+{} more)", shown.display_name, files.len() - 1)
            } else {
                shown.display_name.clone()
            };
            ui.horizontal(|ui| {
                ui.label(icons::outlined(icon).size(12.5).color(accent_c));
                Self::render_highlighted_label(
                    ui,
                    &summary,
                    search_query,
                    egui::FontId::proportional(12.0),
                    text_primary,
                    None,
                    is_dark,
                    egui::TextWrapMode::Truncate,
                );
            });
            return;
        }

        let start = super::search_highlight::files_preview_start_index(
            files,
            MAX_PREVIEW_FILES,
            search_query,
            |entry| entry.display_name.as_str(),
        );
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for entry in files.iter().skip(start).take(MAX_PREVIEW_FILES) {
                let icon = if entry.is_dir_hint {
                    icons::FOLDER
                } else {
                    icons::FILE_GENERIC
                };
                ui.horizontal(|ui| {
                    ui.label(icons::outlined(icon).size(13.0).color(accent_c));
                    Self::render_highlighted_label(
                        ui,
                        &entry.display_name,
                        search_query,
                        egui::FontId::proportional(12.0),
                        text_primary,
                        None,
                        is_dark,
                        egui::TextWrapMode::Truncate,
                    );
                });
            }
            if files.len() > MAX_PREVIEW_FILES {
                let remaining = files.len() - MAX_PREVIEW_FILES;
                ui.label(
                    egui::RichText::new(crate::i18n::fmt1(
                        &crate::i18n::current().card.and_more,
                        remaining,
                    ))
                    .size(11.0)
                    .italics()
                    .color(text_secondary),
                );
            }
        });
    }

    fn render_minimal_card_row(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        code_meta: Option<super::CodeCardMeta>,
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

    fn render_minimal_floating_actions(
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

    fn render_minimal_item_content(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        code_meta: Option<super::CodeCardMeta>,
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

    fn render_minimal_text(
        ui: &mut egui::Ui,
        content: &str,
        search_query: &str,
        is_dark: bool,
        invisible_mode: crate::settings::InvisibleCharsMode,
    ) {
        let raw_preview = super::search_highlight::format_preview_for_search_with_invisibles(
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
        let mut job = super::search_highlight::build_highlighted_job(
            &preview,
            search_query,
            base_format,
            is_dark,
        );
        super::search_highlight::reveal_invisibles_in_job(&mut job, invisible_mode, is_dark);
        ui.add(egui::Label::new(job).wrap_mode(egui::TextWrapMode::Truncate));
    }

    fn render_minimal_url(
        ui: &mut egui::Ui,
        content: &str,
        search_query: &str,
        is_dark: bool,
        invisible_mode: crate::settings::InvisibleCharsMode,
    ) {
        let trimmed = content.trim();
        let display = if invisible_mode.is_enabled() {
            super::search_highlight::format_preview_for_search_with_invisibles(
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
            let mut job = super::search_highlight::build_highlighted_job(
                &display,
                search_query,
                base_format,
                is_dark,
            );
            super::search_highlight::reveal_invisibles_in_job(&mut job, invisible_mode, is_dark);
            ui.add(egui::Label::new(job).wrap_mode(egui::TextWrapMode::Truncate));
        });
    }

    fn render_minimal_code(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        code_meta: Option<super::CodeCardMeta>,
        search_query: &str,
        is_dark: bool,
        invisible_mode: crate::settings::InvisibleCharsMode,
    ) {
        let lang = code_meta
            .and_then(|meta| meta.lang)
            .or_else(|| item.code_language())
            .unwrap_or(crate::code::CodeLanguage::Rust);
        let display_text = super::search_highlight::build_code_preview_for_search_with_invisibles(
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
            super::search_highlight::apply_highlights_to_job(&mut job, search_query, is_dark);
            super::search_highlight::reveal_invisibles_in_job(&mut job, invisible_mode, is_dark);
            ui.add(egui::Label::new(job).wrap_mode(egui::TextWrapMode::Truncate));
        } else {
            ui.add(
                egui::Label::new(egui::RichText::new(&display_text).monospace().size(11.5))
                    .wrap_mode(egui::TextWrapMode::Truncate),
            );
        }
    }

    fn render_minimal_color(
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

    fn render_minimal_secret(
        ui: &mut egui::Ui,
        content: &str,
        is_revealed: bool,
        is_dark: bool,
        invisible_mode: crate::settings::InvisibleCharsMode,
    ) {
        if is_revealed {
            let display = super::search_highlight::format_preview_for_search_with_invisibles(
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
            super::search_highlight::reveal_invisibles_in_job(&mut job, invisible_mode, is_dark);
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

    fn minimal_image_preview_size(width: Option<u32>, height: Option<u32>) -> egui::Vec2 {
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

    fn render_minimal_image(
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

    fn minimal_image_inline_summary(item: &ClipboardItem, search_query: &str) -> Option<String> {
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
                    let clean =
                        super::search_highlight::format_preview_for_search(ocr, search_query, 80);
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

const fn themed_rgba(is_dark: bool, dark: [u8; 4], light: [u8; 4]) -> egui::Color32 {
    let [r, g, b, a] = if is_dark { dark } else { light };
    egui::Color32::from_rgba_premultiplied(r, g, b, a)
}

fn tinted_card_frame(
    is_dark: bool,
    dark_fill: [u8; 4],
    light_fill: [u8; 4],
    dark_stroke: [u8; 4],
    light_stroke: [u8; 4],
    inner_margin: egui::Margin,
) -> egui::Frame {
    egui::Frame::new()
        .fill(themed_rgba(is_dark, dark_fill, light_fill))
        .stroke(egui::Stroke::new(
            1.0,
            themed_rgba(is_dark, dark_stroke, light_stroke),
        ))
        .corner_radius(6)
        .inner_margin(inner_margin)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_image_item(
        ocr_text: Option<&str>,
        ocr_looks_secret: bool,
        qr_payloads: Vec<String>,
    ) -> ClipboardItem {
        ClipboardItem {
            id: 1,
            kind: ItemKind::Image,
            content: String::new(),
            width: Some(100),
            height: Some(100),
            created_at: String::new(),
            embedded_colors: Vec::new(),
            file_refs: Vec::new(),
            label: None,
            notes: None,
            is_pinned: false,
            is_excel: false,
            ocr_text: ocr_text.map(str::to_string),
            ocr_looks_secret,
            qr_payloads,
            source_app: None,
            source_app_id: None,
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
                kind: ItemKind::Url,
                content: "https://example.com/very/long/path/with/query?foo=bar&baz=qux"
                    .to_string(),
                notes: Some("Bookmark note".to_string()),
                ..Default::default()
            },
            ClipboardItem {
                id: 2,
                kind: ItemKind::Color,
                content: "#3B82F6".to_string(),
                ..Default::default()
            },
            ClipboardItem {
                id: 3,
                kind: ItemKind::Secret,
                content: "super-secret-api-token-12345".to_string(),
                ..Default::default()
            },
            ClipboardItem {
                id: 4,
                kind: ItemKind::Code,
                content: "{\"a\":1,\"b\":2,\"c\":3,\"d\":4,\"e\":5,\"f\":6}".to_string(),
                ..Default::default()
            },
            ClipboardItem {
                id: 5,
                kind: ItemKind::Text,
                content: "Line 1 #ff0000\nLine 2 #00ff00\nLine 3 #0000ff\nLine 4".to_string(),
                notes: Some("Extra note line".to_string()),
                ..Default::default()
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
            kind: ItemKind::Url,
            content: "https://example.com/some/path?x=1".to_string(),
            is_pinned: true,
            label: Some("Docs".to_string()),
            ..Default::default()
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
        let db =
            crate::db::Database::open(&dir.path().join("test.db"), "test_key_0123456789abcdef")
                .expect("test db");
        let item = ClipboardItem {
            id: 42,
            kind: ItemKind::Image,
            created_at: "2026-12-15T10:00:00".to_string(),
            width: Some(282),
            height: Some(185),
            ocr_text: Some("General OG OpenLab Grenoble Teams and channels".to_string()),
            source_app: Some("SnippingTool.exe".to_string()),
            ..Default::default()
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
        fn collect_text(
            clipped: &[egui::epaint::ClippedShape],
            out: &mut Vec<(String, egui::Rect)>,
        ) {
            for cs in clipped {
                match &cs.shape {
                    egui::Shape::Text(text) => {
                        out.push((text.galley.text().to_owned(), text.visual_bounding_rect()));
                    }
                    egui::Shape::Vec(children) => {
                        for shape in children {
                            if let egui::Shape::Text(text) = shape {
                                out.push((
                                    text.galley.text().to_owned(),
                                    text.visual_bounding_rect(),
                                ));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        let item = ClipboardItem {
            id: 1,
            kind: ItemKind::Url,
            content: "https://example.com/a-long-url-for-header-width-testing".to_string(),
            created_at: "2026-12-15 10:00:00".to_string(),
            ..Default::default()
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
}
