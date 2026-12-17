//! Card view module: text.

use super::{egui, icons, tinted_card_frame, ClipboardApp, ClipboardItem, ItemAction, ItemKind};

impl ClipboardApp {
    pub(super) fn render_secret_content(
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

                let display =
                    super::super::search_highlight::format_preview_for_search_with_invisibles(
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
                super::super::search_highlight::reveal_invisibles_in_job(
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

    pub(super) fn render_code_header_bar(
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

    pub(super) fn render_code_content(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        code_meta: Option<super::super::CodeCardMeta>,
        search_query: &str,
        is_dark: bool,
        invisible_mode: crate::settings::InvisibleCharsMode,
    ) -> ItemAction {
        let lang = code_meta
            .and_then(|meta| meta.lang)
            .or_else(|| item.code_language())
            .unwrap_or(crate::code::CodeLanguage::Rust);

        let mut action = ItemAction::None;

        let canvas_fill = crate::theme::code_card_fill(is_dark);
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
                    super::super::search_highlight::build_code_preview_for_search_with_invisibles(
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

    pub(in crate::app) fn format_display_preview(content: &str, max_chars: usize) -> String {
        super::super::search_highlight::format_plain_prefix(content, max_chars)
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "shared label helper encapsulating font, color, wrapping, and search highlight"
    )]
    pub(super) fn render_highlighted_label(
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
        let job = super::super::search_highlight::build_highlighted_job(
            text,
            search_query,
            base_format,
            is_dark,
        );
        ui.add(egui::Label::new(job).wrap_mode(wrap_mode));
    }

    pub(super) fn render_url_content(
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
                    super::super::search_highlight::format_preview_for_search_with_invisibles(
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
                let mut job = super::super::search_highlight::build_highlighted_job(
                    &raw_preview,
                    search_query,
                    base_format,
                    is_dark,
                );
                super::super::search_highlight::reveal_invisibles_in_job(
                    &mut job,
                    invisible_mode,
                    is_dark,
                );
                ui.add(egui::Label::new(job).wrap_mode(egui::TextWrapMode::Wrap));
            } else if !path_display.is_empty() {
                ui.add_space(2.0);
                let display_path = super::super::search_highlight::format_preview_for_search(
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

    pub(super) fn render_match_count_hint(
        ui: &mut egui::Ui,
        content: &str,
        search_query: &str,
        is_dark: bool,
    ) {
        if search_query.trim().is_empty() {
            return;
        }
        let count =
            super::super::search_highlight::count_case_insensitive_matches(content, search_query);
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

    pub(super) fn render_text_content(
        ui: &mut egui::Ui,
        content: &str,
        search_query: &str,
        is_dark: bool,
        invisible_mode: crate::settings::InvisibleCharsMode,
    ) {
        let preview = super::super::search_highlight::format_preview_for_search_with_invisibles(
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
        let mut job = super::super::search_highlight::build_highlighted_job(
            &preview,
            search_query,
            base_format,
            is_dark,
        );
        super::super::search_highlight::reveal_invisibles_in_job(&mut job, invisible_mode, is_dark);
        ui.add(egui::Label::new(job).wrap_mode(egui::TextWrapMode::Wrap));
        Self::render_match_count_hint(ui, content, search_query, is_dark);
    }
}
