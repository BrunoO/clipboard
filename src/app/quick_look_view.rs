//! Responsive Split Preview (wide windows >= 720px) and `Space` Quick Look detail inspector.
//!
//! Renders full syntax-highlighted code with line numbers, structured TSV/Excel grids,
//! zoomable screenshots with selectable OCR/QR text, and full item metadata.

use super::history_view::ItemAction;
use super::{format_byte_size, ClipboardApp};
use crate::db::{ClipboardItem, ItemKind};
use crate::icons;
use eframe::egui;

/// Minimum viewport width (in logical points) at which the right-hand split preview
/// automatically opens alongside the history list in Full mode.
pub(super) const SPLIT_PREVIEW_MIN_WIDTH: f32 = 720.0;

const MAX_PREVIEW_TABLE_ROWS: usize = 200;
const MAX_PREVIEW_TABLE_COLS: usize = 32;
const MAX_SYNTAX_HIGHLIGHT_BYTES: usize = 64 * 1024;
const ZOOM_STEPS: &[f32] = &[0.5, 0.75, 1.0, 1.5, 2.0, 3.0];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum QuickLookVisibility {
    /// Responsive default: open as a split pane when width >= 720px (Full mode), closed when narrower.
    #[default]
    Auto,
    /// Explicitly opened by the user (`Space` or header toggle): split pane on wide windows,
    /// overlay drawer on narrow windows or Minimal mode.
    ForceOpen,
    /// Explicitly dismissed by the user: stays closed on wide windows until toggled back on.
    ForceClosed,
}

/// Cached code inspection payload for a single `(item_id, is_dark, show_raw_json)` tuple.
struct CachedCodePreview {
    item_id: i64,
    is_dark: bool,
    show_raw_json: bool,
    /// `true` when the item is valid JSON whose pretty-printed form differs from raw.
    can_prettify_json: bool,
    line_count: usize,
    gutter_text: String,
    /// Formatted display text (pretty JSON when active, otherwise `None` to borrow `item.content`).
    formatted_text: Option<String>,
    highlighted_job: Option<egui::text::LayoutJob>,
}

#[derive(Default)]
pub(super) struct QuickLookState {
    pub(super) visibility: QuickLookVisibility,
    /// `None` fits the image to the inspector width; `Some(scale)` applies explicit pixel zoom.
    pub(super) image_zoom: Option<f32>,
    /// Tracks the last inspected item id so zoom, table view, and caches reset when switching selection.
    pub(super) last_item_id: Option<i64>,
    /// When `true`, tabular items render as raw text instead of a structured grid.
    pub(super) show_raw_table: bool,
    /// When `true`, JSON items render as raw unformatted text instead of auto-prettified JSON.
    pub(super) show_raw_json: bool,
    /// When `true`, code previews wrap to the pane width (hiding the line-number gutter).
    pub(super) wrap_code: bool,
    /// Cached parsed tabular rows for the currently inspected item `(item_id, rows)`.
    cached_table: Option<(i64, Option<Vec<Vec<String>>>)>,
    /// Cached code gutter, optional pretty JSON, and syntax-highlighted `LayoutJob`.
    cached_code: Option<CachedCodePreview>,
}

impl QuickLookState {
    #[must_use]
    pub(super) fn is_open(&self, viewport_width: f32, is_minimal: bool) -> bool {
        match self.visibility {
            QuickLookVisibility::ForceOpen => true,
            QuickLookVisibility::ForceClosed => false,
            QuickLookVisibility::Auto => !is_minimal && viewport_width >= SPLIT_PREVIEW_MIN_WIDTH,
        }
    }

    #[must_use]
    pub(super) fn is_split_mode(&self, viewport_width: f32, is_minimal: bool) -> bool {
        self.is_open(viewport_width, is_minimal)
            && !is_minimal
            && viewport_width >= SPLIT_PREVIEW_MIN_WIDTH
    }

    #[must_use]
    pub(super) fn is_overlay_mode(&self, viewport_width: f32, is_minimal: bool) -> bool {
        self.is_open(viewport_width, is_minimal)
            && (is_minimal || viewport_width < SPLIT_PREVIEW_MIN_WIDTH)
    }

    pub(super) fn toggle(&mut self, viewport_width: f32, is_minimal: bool) {
        if self.is_open(viewport_width, is_minimal) {
            self.close(viewport_width, is_minimal);
        } else {
            self.visibility = QuickLookVisibility::ForceOpen;
        }
    }

    pub(super) fn close(&mut self, viewport_width: f32, is_minimal: bool) {
        self.visibility = if !is_minimal && viewport_width >= SPLIT_PREVIEW_MIN_WIDTH {
            QuickLookVisibility::ForceClosed
        } else {
            QuickLookVisibility::Auto
        };
    }

    fn sync_selected_item(&mut self, item_id: i64) {
        if self.last_item_id != Some(item_id) {
            self.last_item_id = Some(item_id);
            self.image_zoom = None;
            self.show_raw_table = false;
            self.show_raw_json = false;
            self.wrap_code = false;
            self.cached_table = None;
            self.cached_code = None;
        }
    }

    fn step_zoom(&mut self, delta: i32) {
        let current = self.image_zoom.unwrap_or(1.0);
        let idx = ZOOM_STEPS
            .iter()
            .position(|&z| (z - current).abs() < 0.05)
            .unwrap_or(2);
        let next_idx = if delta > 0 {
            (idx + 1).min(ZOOM_STEPS.len() - 1)
        } else {
            idx.saturating_sub(1)
        };
        self.image_zoom = Some(ZOOM_STEPS[next_idx]);
    }

    #[cfg(test)]
    pub(super) fn cached_code_line_count(&self) -> Option<usize> {
        self.cached_code.as_ref().map(|c| c.line_count)
    }
}

impl ClipboardApp {
    pub(super) fn selected_history_item(&self) -> Option<ClipboardItem> {
        let filtered = self.get_filtered_indices();
        let &idx = filtered.get(self.selected_index)?;
        self.items.get(idx).cloned()
    }

    /// Renders the right-hand split inspector when the viewport is wide enough (`>= 720px`).
    pub(super) fn render_quick_look_split_panel(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        is_dark: bool,
    ) {
        let viewport_w = ctx.content_rect().width();
        let is_minimal = self.is_minimal_ui();
        if !self.quick_look.is_split_mode(viewport_w, is_minimal) {
            return;
        }
        let Some(item) = self.selected_history_item() else {
            return;
        };
        self.quick_look.sync_selected_item(item.id);

        let default_w = (viewport_w * 0.44).clamp(290.0, 480.0);
        let max_w = (viewport_w * 0.62).max(320.0);
        let mut action = ItemAction::None;
        let mut close_requested = false;

        egui::Panel::right("quick_look_split_panel")
            .resizable(true)
            .default_size(default_w)
            .min_size(260.0)
            .max_size(max_w)
            .frame(
                egui::Frame::new()
                    .fill(crate::theme::card_fill(is_dark, false))
                    .stroke(egui::Stroke::new(
                        1.0,
                        crate::theme::bottom_panel_stroke(is_dark),
                    ))
                    .inner_margin(egui::Margin::symmetric(12, 10)),
            )
            .show(ui, |ui| {
                let (act, closed) = self.render_quick_look_contents(ui, ctx, &item, is_dark);
                action = act;
                close_requested = closed;
            });

        if close_requested {
            self.quick_look.close(viewport_w, is_minimal);
        }
        self.dispatch_item_action(action, ctx);
    }

    /// Renders the `Space` Quick Look overlay modal on narrow viewports (`< 720px`) or Minimal mode.
    pub(super) fn render_quick_look_overlay(&mut self, ctx: &egui::Context, is_dark: bool) {
        if self.active_view != super::ActiveView::History {
            return;
        }
        let viewport_rect = ctx.content_rect();
        let viewport_w = viewport_rect.width();
        let is_minimal = self.is_minimal_ui();
        if !self.quick_look.is_overlay_mode(viewport_w, is_minimal) {
            return;
        }
        let Some(item) = self.selected_history_item() else {
            return;
        };
        self.quick_look.sync_selected_item(item.id);

        let backdrop_clicked = Self::render_modal_backdrop(ctx, "quick_look_backdrop");
        let modal_w = (viewport_w * 0.90).clamp(290.0, 640.0);
        let modal_h = (viewport_rect.height() * 0.82).clamp(280.0, 540.0);
        let mut action = ItemAction::None;
        let mut close_requested = backdrop_clicked;

        egui::Area::new(egui::Id::unique("quick_look_overlay_modal"))
            .order(egui::Order::Foreground)
            .movable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .corner_radius(crate::theme::card_rounding())
                    .fill(crate::theme::card_fill(is_dark, false))
                    .stroke(crate::theme::card_stroke(is_dark, true))
                    .shadow(crate::theme::card_shadow(is_dark, true))
                    .inner_margin(egui::Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        ui.set_width(modal_w);
                        ui.set_height(modal_h);
                        let (act, closed) =
                            self.render_quick_look_contents(ui, ctx, &item, is_dark);
                        action = act;
                        if closed {
                            close_requested = true;
                        }
                    });
            });

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close_requested = true;
        }

        if close_requested {
            self.quick_look.close(viewport_w, is_minimal);
        }
        self.dispatch_item_action(action, ctx);
    }

    fn render_quick_look_contents(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        item: &ClipboardItem,
        is_dark: bool,
    ) -> (ItemAction, bool) {
        let (mut action, close_clicked) = Self::render_quick_look_header(ui, item, is_dark);
        ui.add_space(6.0);
        ui.separator();
        ui.add_space(6.0);

        let footer_reserve = if item.notes.is_some() { 82.0 } else { 54.0 };
        let body_height = (ui.available_height() - footer_reserve).max(120.0);

        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), body_height),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                let body_act = self.render_quick_look_body(ui, ctx, item, is_dark);
                if !matches!(body_act, ItemAction::None) {
                    action = body_act;
                }
            },
        );

        ui.add_space(6.0);
        ui.separator();
        ui.add_space(4.0);
        let footer_act = Self::render_quick_look_metadata_footer(ui, item, is_dark);
        if !matches!(footer_act, ItemAction::None) {
            action = footer_act;
        }

        (action, close_clicked)
    }

    fn render_quick_look_header(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        is_dark: bool,
    ) -> (ItemAction, bool) {
        let mut action = ItemAction::None;
        let mut close_clicked = false;
        let ql = &crate::i18n::current().quick_look;
        let card = &crate::i18n::current().card;

        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .small_button(icons::button_icon(icons::X))
                    .on_hover_text(&ql.close_tooltip)
                    .clicked()
                {
                    close_clicked = true;
                }
                if item.kind != ItemKind::Files
                    && ui
                        .small_button(icons::button_icon(icons::SLIDERS))
                        .on_hover_text(&card.open_workbench_tooltip)
                        .clicked()
                {
                    action = ItemAction::OpenInWorkbench(item.id);
                }
                if ui
                    .small_button(icons::button_icon(icons::PENCIL))
                    .on_hover_text(&card.edit_annotation_tooltip)
                    .clicked()
                {
                    action = ItemAction::EditAnnotation(item.id);
                }
                let pin_icon = if item.is_pinned {
                    icons::button_icon(icons::PUSH_PIN).color(crate::theme::warning_color(is_dark))
                } else {
                    icons::button_icon(icons::PUSH_PIN)
                };
                let pin_tip = if item.is_pinned {
                    &card.unpin_tooltip
                } else {
                    &card.pin_tooltip
                };
                if ui.small_button(pin_icon).on_hover_text(pin_tip).clicked() {
                    action = ItemAction::TogglePin(item.id);
                }
                if ui
                    .small_button(icons::button_label_job(ui, icons::COPY, &card.copy))
                    .on_hover_text(&card.copy_tooltip)
                    .clicked()
                {
                    action = Self::quick_look_copy_action(item);
                }

                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let (text_c, bg_c, stroke_c) =
                        crate::theme::category_pill_colors(is_dark, item.kind);
                    let (icon, kind_label) = Self::quick_look_kind_badge(item);
                    crate::theme::render_pill_tag(ui, icon, &kind_label, text_c, bg_c, stroke_c);
                    if let Some(label) = item.label.as_deref() {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(label)
                                    .size(13.0)
                                    .strong()
                                    .color(crate::theme::text_primary(is_dark)),
                            )
                            .truncate(),
                        );
                    }
                });
            });
        });

        (action, close_clicked)
    }

    fn quick_look_kind_badge(item: &ClipboardItem) -> (&'static str, String) {
        let card = &crate::i18n::current().card;
        match item.kind {
            ItemKind::Text => {
                if crate::transform::tabular_dimensions(&item.content, item.is_excel).is_some() {
                    (icons::STACK, card.kind_table.clone())
                } else {
                    (icons::FILE_TEXT, card.kind_text.clone())
                }
            }
            ItemKind::Url => (icons::LINK, card.kind_link.clone()),
            ItemKind::Code => {
                let (icon, name) = item
                    .code_language()
                    .map_or((icons::CODE, "Code"), |l| (l.icon(), l.name()));
                (icon, name.to_string())
            }
            ItemKind::Color => (icons::PALETTE, card.kind_color.clone()),
            ItemKind::Files => (icons::FOLDER, card.kind_files.clone()),
            ItemKind::Secret => (icons::LOCK, card.kind_secret.clone()),
            ItemKind::Image => (icons::IMAGE, card.kind_image.clone()),
        }
    }

    fn quick_look_copy_action(item: &ClipboardItem) -> ItemAction {
        match item.kind {
            ItemKind::Image => ItemAction::CopyImage(item.id),
            ItemKind::Secret => ItemAction::CopySecret(item.content.clone()),
            ItemKind::Files => ItemAction::CopyFiles(item.content.clone()),
            _ => ItemAction::CopyText(item.content.clone()),
        }
    }

    fn render_quick_look_body(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        item: &ClipboardItem,
        is_dark: bool,
    ) -> ItemAction {
        let mut action = ItemAction::None;
        if matches!(
            item.kind,
            ItemKind::Text | ItemKind::Code | ItemKind::Url | ItemKind::Color
        ) {
            action = Self::render_text_transforms_menu(ui, item, true, Some(&self.script_registry));
            ui.add_space(4.0);
        }
        let body_action = match item.kind {
            ItemKind::Code => {
                self.render_quick_look_code(ui, ctx, item, is_dark);
                ItemAction::None
            }
            ItemKind::Text => self.render_quick_look_text_or_table(ui, item, is_dark),
            ItemKind::Image => self.render_quick_look_image(ui, ctx, item, is_dark),
            ItemKind::Url => Self::render_quick_look_url(ui, item, is_dark),
            ItemKind::Color => Self::render_quick_look_color(ui, item, is_dark),
            ItemKind::Secret => self.render_quick_look_secret(ui, item, is_dark),
            ItemKind::Files => {
                Self::render_quick_look_files(ui, item, is_dark);
                ItemAction::None
            }
        };
        if !matches!(body_action, ItemAction::None) {
            action = body_action;
        }
        action
    }

    fn ensure_cached_code_preview(
        &mut self,
        ctx: &egui::Context,
        style: &egui::Style,
        item: &ClipboardItem,
        is_dark: bool,
    ) {
        let show_raw_json = self.quick_look.show_raw_json;
        let cache_hit = self.quick_look.cached_code.as_ref().is_some_and(|c| {
            c.item_id == item.id && c.is_dark == is_dark && c.show_raw_json == show_raw_json
        });
        if cache_hit {
            return;
        }

        let lang = item.code_language();
        let pretty_json = (lang == Some(crate::code::CodeLanguage::Json)
            && item.content.len() <= MAX_SYNTAX_HIGHLIGHT_BYTES)
            .then(|| crate::code::format_json(&item.content))
            .flatten();
        let can_prettify_json = pretty_json
            .as_deref()
            .is_some_and(|p| p.trim() != item.content.trim());
        let formatted_text = if can_prettify_json && !show_raw_json {
            pretty_json
        } else {
            None
        };
        let display_text = formatted_text.as_deref().unwrap_or(&item.content);

        let line_count = display_text.lines().count().max(1);
        let gutter_digits = line_count.to_string().len().max(2);
        let gutter_text: String = (1..=line_count)
            .map(|n| format!("{n:>gutter_digits$}"))
            .collect::<Vec<_>>()
            .join("\n");
        let highlighted_job = (display_text.len() <= MAX_SYNTAX_HIGHLIGHT_BYTES)
            .then_some(lang)
            .flatten()
            .map(|language| {
                let mut highlighted =
                    crate::code::highlight_code(ctx, style, display_text, language);
                highlighted.wrap.max_width = f32::INFINITY;
                highlighted
            });

        self.quick_look.cached_code = Some(CachedCodePreview {
            item_id: item.id,
            is_dark,
            show_raw_json,
            can_prettify_json,
            line_count,
            gutter_text,
            formatted_text,
            highlighted_job,
        });
    }

    fn render_quick_look_code_toolbar(
        &mut self,
        ui: &mut egui::Ui,
        can_prettify_json: bool,
        line_count: usize,
        is_dark: bool,
    ) {
        let ql = &crate::i18n::current().quick_look;
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(crate::i18n::fmt1(
                    &crate::i18n::current().card.meta_lines,
                    line_count,
                ))
                .size(11.0)
                .color(crate::theme::text_secondary(is_dark)),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .selectable_label(self.quick_look.wrap_code, &ql.wrap_lines)
                    .clicked()
                {
                    self.quick_look.wrap_code = !self.quick_look.wrap_code;
                }
                if can_prettify_json {
                    ui.separator();
                    if ui
                        .selectable_label(self.quick_look.show_raw_json, &ql.view_raw)
                        .clicked()
                    {
                        self.quick_look.show_raw_json = true;
                    }
                    if ui
                        .selectable_label(!self.quick_look.show_raw_json, &ql.view_pretty)
                        .clicked()
                    {
                        self.quick_look.show_raw_json = false;
                    }
                }
            });
        });
    }

    pub(super) fn render_quick_look_code(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        item: &ClipboardItem,
        is_dark: bool,
    ) {
        self.ensure_cached_code_preview(ctx, ui.style(), item, is_dark);

        let (can_prettify_json, line_count) = self
            .quick_look
            .cached_code
            .as_ref()
            .map_or((false, 1), |c| (c.can_prettify_json, c.line_count));

        self.render_quick_look_code_toolbar(ui, can_prettify_json, line_count, is_dark);
        ui.add_space(4.0);

        // Refresh cache immediately if Pretty/Raw was toggled on this frame.
        self.ensure_cached_code_preview(ctx, ui.style(), item, is_dark);
        let Some(cached) = self.quick_look.cached_code.as_ref() else {
            return;
        };
        let wrap = self.quick_look.wrap_code;
        let code_bg = crate::theme::quick_look_code_bg(is_dark);
        let display_text = cached.formatted_text.as_deref().unwrap_or(&item.content);

        egui::Frame::new()
            .corner_radius(6)
            .fill(code_bg)
            .stroke(crate::theme::card_stroke(is_dark, false))
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                let scroll = if wrap {
                    egui::ScrollArea::vertical()
                } else {
                    egui::ScrollArea::both()
                };
                scroll
                    .id_salt(("ql_code_scroll", item.id, wrap))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if wrap {
                            let avail_w = ui.available_width().max(120.0);
                            if let Some(job) = &cached.highlighted_job {
                                let mut wrapped = job.clone();
                                wrapped.wrap.max_width = avail_w;
                                ui.add(egui::Label::new(wrapped).selectable(true));
                            } else {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(display_text)
                                            .monospace()
                                            .size(12.0)
                                            .color(crate::theme::text_primary(is_dark)),
                                    )
                                    .selectable(true)
                                    .wrap(),
                                );
                            }
                        } else {
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 10.0;
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&cached.gutter_text)
                                            .monospace()
                                            .size(12.0)
                                            .color(
                                                crate::theme::text_secondary(is_dark)
                                                    .gamma_multiply(0.7),
                                            ),
                                    )
                                    .selectable(false),
                                );

                                if let Some(job) = &cached.highlighted_job {
                                    ui.add(egui::Label::new(job.clone()).selectable(true));
                                } else {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(display_text)
                                                .monospace()
                                                .size(12.0)
                                                .color(crate::theme::text_primary(is_dark)),
                                        )
                                        .selectable(true)
                                        .extend(),
                                    );
                                }
                            });
                        }
                    });
            });
    }

    fn render_quick_look_numeric_bar(
        ui: &mut egui::Ui,
        stats: &crate::num_stats::NumericSeriesStats,
        is_dark: bool,
    ) -> ItemAction {
        let card = &crate::i18n::current().card;
        let mut action = ItemAction::None;

        egui::Frame::new()
            .corner_radius(6)
            .fill(crate::theme::panel_background(is_dark))
            .stroke(crate::theme::card_stroke(is_dark, false))
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.spacing_mut().item_spacing.y = 4.0;

                    let count_str = stats.count.to_string();
                    let pills: [(&str, String, String); 6] = [
                        (
                            &card.stat_sum,
                            stats.format_display(stats.sum, false),
                            stats.format_raw(stats.sum, false),
                        ),
                        (
                            &card.stat_avg,
                            stats.format_display(stats.average, true),
                            stats.format_raw(stats.average, true),
                        ),
                        (
                            &card.stat_min,
                            stats.format_display(stats.min, false),
                            stats.format_raw(stats.min, false),
                        ),
                        (
                            &card.stat_max,
                            stats.format_display(stats.max, false),
                            stats.format_raw(stats.max, false),
                        ),
                        (
                            &card.stat_median,
                            stats.format_display(stats.median, true),
                            stats.format_raw(stats.median, true),
                        ),
                        (&card.stat_count, count_str.clone(), count_str),
                    ];

                    for (label, disp, raw) in pills {
                        let act =
                            Self::render_stat_copy_pill(ui, label, &disp, &raw, None, is_dark);
                        if !matches!(act, ItemAction::None) {
                            action = act;
                        }
                    }
                });
            });

        action
    }

    fn render_quick_look_text_or_table(
        &mut self,
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        is_dark: bool,
    ) -> ItemAction {
        let mut action = ItemAction::None;
        let numeric_summary =
            Self::cached_numeric_stats(item, &mut self.numeric_stats_cache).cloned();

        let table_hit = self
            .quick_look
            .cached_table
            .as_ref()
            .is_some_and(|(id, _)| *id == item.id);
        if !table_hit {
            let parsed = crate::transform::parse_tabular_preview(&item.content, item.is_excel);
            self.quick_look.cached_table = Some((item.id, parsed));
        }

        if let Some((_, Some(rows))) = self.quick_look.cached_table.as_ref() {
            let total_rows = rows.len();
            let total_cols = rows.iter().map(Vec::len).max().unwrap_or(0);
            let ql = &crate::i18n::current().quick_look;

            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!("{total_rows}×{total_cols}"))
                        .size(11.0)
                        .strong()
                        .color(crate::theme::text_secondary(is_dark)),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .selectable_label(self.quick_look.show_raw_table, &ql.view_raw)
                        .clicked()
                    {
                        self.quick_look.show_raw_table = true;
                    }
                    if ui
                        .selectable_label(!self.quick_look.show_raw_table, &ql.view_table)
                        .clicked()
                    {
                        self.quick_look.show_raw_table = false;
                    }
                });
            });
            ui.add_space(4.0);

            if !self.quick_look.show_raw_table {
                return Self::render_quick_look_table_grid(
                    ui,
                    item.id,
                    rows,
                    numeric_summary.as_ref(),
                    is_dark,
                );
            }
        }

        if let Some(stats) = numeric_summary
            .as_ref()
            .and_then(crate::num_stats::NumericSummary::primary)
        {
            let act = Self::render_quick_look_numeric_bar(ui, stats, is_dark);
            if !matches!(act, ItemAction::None) {
                action = act;
            }
            ui.add_space(6.0);
        }

        egui::ScrollArea::vertical()
            .id_salt(("ql_text_scroll", item.id))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if self.settings.invisible_chars_mode.is_enabled() {
                    let mut job = egui::text::LayoutJob::simple(
                        item.content.clone(),
                        egui::FontId::proportional(13.0),
                        crate::theme::text_primary(is_dark),
                        ui.available_width(),
                    );
                    super::search_highlight::reveal_invisibles_in_job(
                        &mut job,
                        self.settings.invisible_chars_mode,
                        is_dark,
                    );
                    ui.add(egui::Label::new(job).selectable(true));
                } else {
                    let mut readonly_text = item.content.as_str();
                    ui.add_sized(
                        ui.available_size(),
                        egui::TextEdit::multiline(&mut readonly_text)
                            .font(egui::FontId::proportional(13.0))
                            .frame(egui::Frame::NONE),
                    );
                }
            });
        action
    }

    fn render_quick_look_table_summary_rows(
        ui: &mut egui::Ui,
        summary: &crate::num_stats::NumericSummary,
        shown_cols: usize,
        is_dark: bool,
    ) -> ItemAction {
        let has_visible_numeric = (0..shown_cols).any(|c| summary.for_column(c).is_some());
        if !has_visible_numeric {
            return ItemAction::None;
        }
        let card = &crate::i18n::current().card;
        let mut action = ItemAction::None;

        // Sum footer row
        for c_idx in 0..shown_cols {
            if let Some(stats) = summary.for_column(c_idx) {
                let detail = format!(
                    "{}: {} · {}: {} · {}: {} · {}: {}",
                    card.stat_min,
                    stats.format_display(stats.min, false),
                    card.stat_max,
                    stats.format_display(stats.max, false),
                    card.stat_median,
                    stats.format_display(stats.median, true),
                    card.stat_count,
                    stats.count,
                );
                let disp = stats.format_display(stats.sum, false);
                let raw = stats.format_raw(stats.sum, false);
                let act = Self::render_stat_copy_pill(
                    ui,
                    &card.stat_sum,
                    &disp,
                    &raw,
                    Some(&detail),
                    is_dark,
                );
                if !matches!(act, ItemAction::None) {
                    action = act;
                }
            } else {
                ui.label("");
            }
        }
        ui.end_row();

        // Average footer row
        for c_idx in 0..shown_cols {
            if let Some(stats) = summary.for_column(c_idx) {
                let detail = format!(
                    "{}: {} · {}: {} · {}: {} · {}: {}",
                    card.stat_min,
                    stats.format_display(stats.min, false),
                    card.stat_max,
                    stats.format_display(stats.max, false),
                    card.stat_median,
                    stats.format_display(stats.median, true),
                    card.stat_count,
                    stats.count,
                );
                let disp = stats.format_display(stats.average, true);
                let raw = stats.format_raw(stats.average, true);
                let act = Self::render_stat_copy_pill(
                    ui,
                    &card.stat_avg,
                    &disp,
                    &raw,
                    Some(&detail),
                    is_dark,
                );
                if !matches!(act, ItemAction::None) {
                    action = act;
                }
            } else {
                ui.label("");
            }
        }
        ui.end_row();

        action
    }

    fn render_quick_look_table_cell(
        ui: &mut egui::Ui,
        cell: String,
        is_header: bool,
        header_bg: egui::Color32,
        is_dark: bool,
    ) {
        if is_header {
            egui::Frame::new()
                .fill(header_bg)
                .corner_radius(3)
                .inner_margin(egui::Margin::symmetric(5, 2))
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(cell)
                                .size(11.0)
                                .strong()
                                .color(crate::theme::text_primary(is_dark)),
                        )
                        .selectable(true),
                    );
                });
        } else {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(cell)
                        .size(11.0)
                        .color(crate::theme::text_primary(is_dark)),
                )
                .selectable(true),
            );
        }
    }

    fn render_quick_look_table_grid(
        ui: &mut egui::Ui,
        item_id: i64,
        rows: &[Vec<String>],
        numeric_summary: Option<&crate::num_stats::NumericSummary>,
        is_dark: bool,
    ) -> ItemAction {
        let mut action = ItemAction::None;
        let total_rows = rows.len();
        let total_cols = rows.iter().map(Vec::len).max().unwrap_or(0);
        let shown_rows = total_rows.min(MAX_PREVIEW_TABLE_ROWS);
        let shown_cols = total_cols.min(MAX_PREVIEW_TABLE_COLS);
        let header_bg = crate::theme::quick_look_table_header_bg(is_dark);
        let table_bg = crate::theme::quick_look_table_bg(is_dark);

        egui::Frame::new()
            .corner_radius(6)
            .fill(table_bg)
            .stroke(crate::theme::card_stroke(is_dark, false))
            .inner_margin(egui::Margin::same(6))
            .show(ui, |ui| {
                egui::ScrollArea::both()
                    .id_salt(("ql_table_scroll", item_id))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Grid::new(("ql_table_grid", item_id))
                            .striped(true)
                            .spacing([10.0, 4.0])
                            .min_col_width(48.0)
                            .show(ui, |ui| {
                                for (r_idx, row) in rows.iter().take(shown_rows).enumerate() {
                                    let is_header = r_idx == 0 && shown_rows > 1;
                                    for c_idx in 0..shown_cols {
                                        let cell = row
                                            .get(c_idx)
                                            .map(String::as_str)
                                            .unwrap_or_default()
                                            .replace('\n', " ↵ ");
                                        Self::render_quick_look_table_cell(
                                            ui, cell, is_header, header_bg, is_dark,
                                        );
                                    }
                                    ui.end_row();
                                }

                                if let Some(summary) = numeric_summary {
                                    let footer_act = Self::render_quick_look_table_summary_rows(
                                        ui, summary, shown_cols, is_dark,
                                    );
                                    if !matches!(footer_act, ItemAction::None) {
                                        action = footer_act;
                                    }
                                }
                            });

                        if total_rows > shown_rows || total_cols > shown_cols {
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new(crate::i18n::fmt2(
                                    &crate::i18n::current().quick_look.table_truncated,
                                    shown_rows,
                                    total_rows,
                                ))
                                .size(10.0)
                                .color(crate::theme::text_secondary(is_dark)),
                            );
                        }
                    });
            });
        action
    }

    fn render_quick_look_image(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        item: &ClipboardItem,
        is_dark: bool,
    ) -> ItemAction {
        let mut action = ItemAction::None;
        let ql = &crate::i18n::current().quick_look;

        ui.horizontal(|ui| {
            let zoom_label = self
                .quick_look
                .image_zoom
                .map_or_else(|| ql.zoom_fit.clone(), |z| format!("{:.0}%", z * 100.0));
            if ui.small_button("−").clicked() {
                self.quick_look.step_zoom(-1);
            }
            if ui
                .selectable_label(self.quick_look.image_zoom.is_none(), &ql.zoom_fit)
                .clicked()
            {
                self.quick_look.image_zoom = None;
            }
            if ui.small_button("+").clicked() {
                self.quick_look.step_zoom(1);
            }
            ui.label(
                egui::RichText::new(zoom_label)
                    .size(11.0)
                    .color(crate::theme::text_secondary(is_dark)),
            );
            if let (Some(w), Some(h)) = (item.width, item.height) {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(format!("{w}×{h} px"))
                            .size(10.0)
                            .color(crate::theme::text_secondary(is_dark)),
                    );
                });
            }
        });
        let transform_action = Self::render_image_transforms_menu(ui, item);
        if !matches!(transform_action, ItemAction::None) {
            action = transform_action;
        }
        let script_action = Self::render_image_scripts_menu(ui, item, Some(&self.script_registry));
        if !matches!(script_action, ItemAction::None) {
            action = script_action;
        }
        ui.add_space(4.0);

        let has_ocr_or_qr = item.ocr_text.is_some() || !item.qr_payloads.is_empty();
        let img_area_h = if has_ocr_or_qr {
            (ui.available_height() * 0.56).max(110.0)
        } else {
            (ui.available_height() - 34.0).max(120.0)
        };

        let texture = self.texture_cache.get_or_load(item.id, &self.db, ctx);
        egui::Frame::new()
            .corner_radius(6)
            .fill(crate::theme::preview_stage_fill(is_dark))
            .stroke(crate::theme::card_stroke(is_dark, false))
            .inner_margin(egui::Margin::same(6))
            .show(ui, |ui| {
                ui.set_height(img_area_h);
                egui::ScrollArea::both()
                    .id_salt(("ql_image_scroll", item.id))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if let Some(tex) = texture {
                            let natural = tex.resolution_vec2();
                            let display_size = self.quick_look.image_zoom.map_or_else(
                                || {
                                    let avail = ui.available_size();
                                    let scale = (avail.x / natural.x.max(1.0))
                                        .min(avail.y / natural.y.max(1.0))
                                        .min(1.0);
                                    natural * scale
                                },
                                |zoom| natural * zoom,
                            );
                            ui.image(egui::load::SizedTexture::new(tex.id(), display_size));
                        } else {
                            ui.label(
                                egui::RichText::new(&crate::i18n::current().card.kind_image)
                                    .size(11.0)
                                    .color(crate::theme::text_secondary(is_dark)),
                            );
                        }
                    });
            });

        ui.add_space(6.0);
        let ocr_act = Self::render_quick_look_image_ocr_qr(ui, item, is_dark);
        if !matches!(ocr_act, ItemAction::None) {
            action = ocr_act;
        }
        action
    }

    fn render_quick_look_image_ocr_qr(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        is_dark: bool,
    ) -> ItemAction {
        let mut action = ItemAction::None;
        let ql = &crate::i18n::current().quick_look;
        let card = &crate::i18n::current().card;

        if let Some(ocr) = item.ocr_text.as_deref().filter(|s| !s.trim().is_empty()) {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(&ql.ocr_heading)
                        .size(11.0)
                        .strong()
                        .color(crate::theme::text_secondary(is_dark)),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .small_button(icons::button_label_job(ui, icons::COPY, &ql.copy_ocr))
                        .clicked()
                    {
                        action = ItemAction::CopyText(ocr.to_string());
                    }
                });
            });
            ui.add_space(2.0);
            egui::ScrollArea::vertical()
                .id_salt(("ql_ocr_scroll", item.id))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let mut readonly_ocr = ocr;
                    ui.add_sized(
                        egui::vec2(ui.available_width(), ui.available_height().max(64.0)),
                        egui::TextEdit::multiline(&mut readonly_ocr)
                            .font(egui::FontId::monospace(11.5)),
                    );
                });
            return action;
        }

        if !item.qr_payloads.is_empty() {
            ui.label(
                egui::RichText::new(&ql.qr_heading)
                    .size(11.0)
                    .strong()
                    .color(crate::theme::text_secondary(is_dark)),
            );
            for payload in &item.qr_payloads {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(payload)
                                .monospace()
                                .size(11.0)
                                .color(crate::theme::text_primary(is_dark)),
                        )
                        .selectable(true)
                        .wrap(),
                    );
                    if ui
                        .small_button(icons::button_icon(icons::COPY))
                        .on_hover_text(&card.copy_tooltip)
                        .clicked()
                    {
                        action = ItemAction::CopyText(payload.clone());
                    }
                });
            }
            return action;
        }

        ui.horizontal(|ui| {
            if crate::platform::supports_image_ocr()
                && ui
                    .small_button(icons::button_label_job(
                        ui,
                        icons::FILE_TEXT,
                        &card.extract_text,
                    ))
                    .clicked()
            {
                action = ItemAction::ExtractTextFromImage(item.id);
            }
            if ui
                .small_button(icons::button_label_job(
                    ui,
                    icons::MAGNIFYING_GLASS,
                    &card.scan_qr,
                ))
                .clicked()
            {
                action = ItemAction::ScanQr(item.id);
            }
        });
        action
    }

    fn render_quick_look_url(ui: &mut egui::Ui, item: &ClipboardItem, is_dark: bool) -> ItemAction {
        let mut action = ItemAction::None;
        let card = &crate::i18n::current().card;
        if ui
            .button(icons::button_label_job(
                ui,
                icons::ARROW_SQUARE_OUT,
                &card.open,
            ))
            .on_hover_text(&card.open_link_tooltip)
            .clicked()
        {
            action = ItemAction::OpenBrowser(item.content.trim().to_string());
        }
        ui.add_space(6.0);
        egui::ScrollArea::vertical()
            .id_salt(("ql_url_scroll", item.id))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&item.content)
                            .monospace()
                            .size(13.0)
                            .color(crate::theme::link_color(is_dark)),
                    )
                    .selectable(true)
                    .wrap(),
                );
            });
        action
    }

    fn render_quick_look_color(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        is_dark: bool,
    ) -> ItemAction {
        let mut action = ItemAction::None;
        if let Some(parsed) = item.parsed_color() {
            let swatch_color =
                egui::Color32::from_rgba_unmultiplied(parsed.r, parsed.g, parsed.b, parsed.a);
            let (rect, _) = ui
                .allocate_exact_size(egui::vec2(ui.available_width(), 96.0), egui::Sense::hover());
            ui.painter().rect(
                rect,
                8.0,
                swatch_color,
                crate::theme::card_stroke(is_dark, false),
                egui::StrokeKind::Inside,
            );
            ui.add_space(8.0);
            for (label, val) in [
                ("HEX", parsed.to_hex()),
                ("RGB", parsed.to_rgb_string()),
                ("HSL", parsed.to_hsl_string()),
            ] {
                if ui
                    .button(format!("{label}: {val}"))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    action = ItemAction::CopyColor(label.to_string(), val);
                }
            }
        } else {
            ui.label(&item.content);
        }
        action
    }

    fn render_quick_look_secret(
        &self,
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        is_dark: bool,
    ) -> ItemAction {
        let is_revealed = self.revealed_secrets.contains(&item.id);
        let ql = &crate::i18n::current().quick_look;
        let mut action = ItemAction::None;

        let (btn_icon, btn_label) = if is_revealed {
            (icons::EYE_SLASH, &ql.hide_secret)
        } else {
            (icons::EYE, &ql.reveal_secret)
        };
        if ui
            .small_button(icons::button_label_job(ui, btn_icon, btn_label))
            .clicked()
        {
            action = ItemAction::ToggleRevealSecret(item.id);
        }
        ui.add_space(6.0);

        if is_revealed {
            egui::ScrollArea::vertical()
                .id_salt(("ql_secret_scroll", item.id))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let mut readonly_secret = item.content.as_str();
                    ui.add_sized(
                        ui.available_size(),
                        egui::TextEdit::multiline(&mut readonly_secret)
                            .font(egui::FontId::monospace(12.0))
                            .frame(egui::Frame::NONE),
                    );
                });
        } else {
            ui.label(
                egui::RichText::new("••••••••••••••••••••••••")
                    .monospace()
                    .size(13.0)
                    .color(crate::theme::text_secondary(is_dark)),
            );
        }
        action
    }

    fn render_quick_look_files(ui: &mut egui::Ui, item: &ClipboardItem, is_dark: bool) {
        egui::ScrollArea::vertical()
            .id_salt(("ql_files_scroll", item.id))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for file_ref in item.file_refs() {
                    let icon = if file_ref.is_dir_hint {
                        icons::FOLDER
                    } else {
                        icons::FILE_GENERIC
                    };
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(format!("{icon} {}", file_ref.display_name))
                                .size(11.0)
                                .color(crate::theme::text_primary(is_dark)),
                        )
                        .selectable(true)
                        .wrap(),
                    )
                    .on_hover_text(&file_ref.url);
                }
            });
    }

    fn render_quick_look_metadata_footer(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        is_dark: bool,
    ) -> ItemAction {
        let mut action = ItemAction::None;
        let muted = crate::theme::text_secondary(is_dark);

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(
                egui::RichText::new(&item.created_at)
                    .size(10.0)
                    .color(muted),
            );
            if let Some(app) = item.source_app.as_deref().filter(|s| !s.trim().is_empty()) {
                ui.label(
                    egui::RichText::new(format!("• via {app}"))
                        .size(10.0)
                        .color(muted),
                );
            }
            if item.kind != ItemKind::Image && item.kind != ItemKind::Secret {
                let chars = item.content.chars().count();
                let lines = item.content.lines().count().max(1);
                let bytes = format_byte_size(item.content.len() as u64);
                ui.label(
                    egui::RichText::new(format!("• {lines}L · {chars}ch · {bytes}"))
                        .size(10.0)
                        .color(muted),
                );
            }
        });

        if let Some(notes) = item.notes.as_deref().filter(|s| !s.trim().is_empty()) {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.add(
                    egui::Label::new(egui::RichText::new(notes).size(11.0).color(muted)).truncate(),
                );
                if ui
                    .small_button(icons::button_icon(icons::PENCIL))
                    .on_hover_text(&crate::i18n::current().card.edit_annotation_tooltip)
                    .clicked()
                {
                    action = ItemAction::EditAnnotation(item.id);
                }
            });
        }
        action
    }
}
