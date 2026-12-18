//! Card view module: media.

use super::{
    egui, icons, CardRenderCtx, ClipboardApp, ClipboardItem, ImageIndexBadge, ItemAction, ItemKind,
    ItemRenderState,
};

impl ClipboardApp {
    pub(super) fn image_preview_size(
        width: Option<u32>,
        height: Option<u32>,
        max_width: f32,
    ) -> egui::Vec2 {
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
    pub(in crate::app) fn ocr_snippet_char_budget(
        pane_width: f32,
        max_height: f32,
        side_by_side: bool,
    ) -> usize {
        let chars_per_line = (pane_width.max(120.0) / 6.2).floor();
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "casts from f32 to usize are bounded by pane dimensions and clamped to valid ranges"
        )]
        if side_by_side {
            let lines = (max_height.max(48.0) / 15.0).floor().clamp(3.0, 8.0);
            let raw = (chars_per_line * lines * 0.88) as usize;
            raw.clamp(80, 480)
        } else {
            let raw = (chars_per_line * 2.0) as usize;
            raw.clamp(60, 200)
        }
    }

    pub(super) fn render_image_qr_section(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        qr_scan_results: &std::collections::HashMap<i64, super::super::QrScanStatus>,
        search_query: &str,
        is_dark: bool,
    ) -> ItemAction {
        let card = &crate::i18n::current().card;
        if let Some(status) = qr_scan_results.get(&item.id) {
            match status {
                super::super::QrScanStatus::Scanning => {
                    ui.label(&card.qr_scanning);
                    ItemAction::None
                }
                super::super::QrScanStatus::Complete(payloads) if payloads.is_empty() => {
                    ui.label(&card.qr_none);
                    ItemAction::None
                }
                super::super::QrScanStatus::Complete(payloads) => {
                    Self::render_qr_payloads(ui, payloads, search_query, is_dark)
                }
                super::super::QrScanStatus::Failed => {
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

    pub(super) fn render_image_thumbnail(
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

    pub(super) fn render_image_content(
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
    pub(in crate::app) fn format_ocr_snippet(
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
        let start_char = if query.is_empty() {
            0
        } else {
            super::super::search_highlight::find_first_case_insensitive_range(&normalized, query)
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
    pub(in crate::app) fn image_index_badge_parts(
        item: &ClipboardItem,
        search_query: &str,
    ) -> Option<ImageIndexBadge> {
        Self::image_index_badge_parts_with_budget(item, search_query, 60)
    }

    /// Computes the derived-text badge for an image card with a caller-supplied character budget.
    /// Suppresses any OCR snippet when `item.ocr_looks_secret` is set.
    pub(in crate::app) fn image_index_badge_parts_with_budget(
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
    pub(super) fn render_image_index_badge(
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

    pub(super) fn render_qr_payloads(
        ui: &mut egui::Ui,
        payloads: &[String],
        search_query: &str,
        is_dark: bool,
    ) -> ItemAction {
        let mut action = ItemAction::None;
        let text_color = crate::theme::text_primary(is_dark);
        for payload in payloads {
            ui.horizontal_wrapped(|ui| {
                let display = super::super::search_highlight::format_preview_for_search(
                    payload,
                    search_query,
                    120,
                );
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
                if super::super::history_view::sanitize_browser_url(payload).is_some()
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

    pub(super) fn render_files_content(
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
            let start = super::super::search_highlight::files_preview_start_index(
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

        let start = super::super::search_highlight::files_preview_start_index(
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
}
