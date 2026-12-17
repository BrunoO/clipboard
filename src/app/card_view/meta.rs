//! Card view module: meta.

use super::{egui, icons, ClipboardApp, ClipboardItem, ItemAction, ItemKind};

impl ClipboardApp {
    pub(super) fn cached_card_meta(
        item: &ClipboardItem,
        cache: &mut std::collections::HashMap<i64, super::super::CodeCardMeta>,
    ) -> Option<super::super::CodeCardMeta> {
        matches!(item.kind, ItemKind::Code | ItemKind::Text | ItemKind::Url).then(|| {
            *cache.entry(item.id).or_insert_with(|| {
                let hidden_char_count =
                    super::super::search_highlight::count_hidden_warning_chars(&item.content);
                match item.kind {
                    ItemKind::Code => super::super::CodeCardMeta {
                        lang: item.code_language(),
                        line_count: item.content.lines().count(),
                        table_dims: None,
                        hidden_char_count,
                    },
                    ItemKind::Text => super::super::CodeCardMeta {
                        lang: None,
                        line_count: 0,
                        table_dims: crate::transform::tabular_dimensions(
                            &item.content,
                            item.is_excel,
                        ),
                        hidden_char_count,
                    },
                    _ => super::super::CodeCardMeta {
                        lang: None,
                        line_count: 0,
                        table_dims: None,
                        hidden_char_count,
                    },
                }
            })
        })
    }

    pub(in crate::app) fn cached_numeric_stats<'a>(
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

    pub(in crate::app) fn render_stat_copy_pill(
        ui: &mut egui::Ui,
        label: &str,
        display_value: &str,
        raw_value: &str,
        extra_tooltip: Option<&str>,
        is_dark: bool,
    ) -> ItemAction {
        let card = &crate::i18n::current().card;
        let pill_fill = crate::theme::stat_pill_fill(is_dark);
        let pill_stroke = crate::theme::stat_pill_stroke(is_dark);
        let label_color = crate::theme::text_secondary(is_dark);
        let value_color = crate::theme::stat_pill_value_color(is_dark);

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

    pub(super) fn format_series_detail_tooltip(
        stats: &crate::num_stats::NumericSeriesStats,
    ) -> String {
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

    pub(super) fn render_card_numeric_stats_strip(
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
}
