//! Card view module: color.

use super::{egui, icons, ClipboardApp, ClipboardItem, ItemAction};

impl ClipboardApp {
    pub(super) fn render_color_content(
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

    pub(super) fn render_color_hex_row(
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

    pub(super) fn render_basic_color_copy_buttons(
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

    pub(super) fn render_color_format_buttons(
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

    pub(super) fn paint_color_swatch(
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
                crate::theme::color_swatch_checker_base(),
            );

            let cell = (rect.height() / 4.0).clamp(3.0, 6.0);
            let q_top_left = egui::Rect::from_min_size(right_rect.min, egui::vec2(cell, cell));
            let q_mid = egui::Rect::from_min_size(
                right_rect.min + egui::vec2(cell, cell),
                egui::vec2(cell, cell),
            );
            painter.rect_filled(q_top_left, 0, crate::theme::color_swatch_checker_cell());
            painter.rect_filled(q_mid, 0, crate::theme::color_swatch_checker_cell());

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

    pub(super) fn render_color_tooltip(ui: &mut egui::Ui, parsed: crate::color::ParsedColor) {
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

    pub(super) fn render_color_swatch(ui: &mut egui::Ui, parsed: crate::color::ParsedColor) {
        let (rect, response) = ui.allocate_exact_size(egui::vec2(48.0, 34.0), egui::Sense::hover());
        Self::paint_color_swatch(ui.painter(), rect, parsed, 6);
        response.on_hover_ui(|ui| {
            Self::render_color_tooltip(ui, parsed);
        });
    }

    pub(super) fn render_mini_color_swatch(
        ui: &mut egui::Ui,
        parsed: crate::color::ParsedColor,
    ) -> egui::Response {
        let (rect, response) = ui.allocate_exact_size(egui::vec2(22.0, 16.0), egui::Sense::click());
        Self::paint_color_swatch(ui.painter(), rect, parsed, 3);
        response.on_hover_ui(|ui| {
            Self::render_color_tooltip(ui, parsed);
        })
    }

    pub(super) fn render_embedded_colors(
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

    pub(super) fn render_embedded_color_chip(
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
}
