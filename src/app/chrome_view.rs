//! Top bar, search/filter controls, status bar, and toast overlay rendering.

use super::{
    format_byte_size, ActiveView, ClipboardApp, ContentFilter, StackMode, ToastSeverity,
    HISTORY_VISIBLE_BATCH_STEP,
};
use crate::icons;
use eframe::egui;
use std::time::{Duration, Instant};

const HEADER_PASTE_CHIP_COMPACT_MIN_WIDTH: f32 = 440.0;
const HEADER_NAV_LABELS_MIN_WIDTH: f32 = 580.0;
const HEADER_PASTE_CHIP_FULL_MIN_WIDTH: f32 = 680.0;
const HEADER_FULL_TITLE_MIN_WIDTH: f32 = 760.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct HeaderVisibility {
    pub(super) show_nav_labels: bool,
    pub(super) show_full_title: bool,
    pub(super) show_paste_chip: bool,
}

pub(super) const fn header_visibility(
    total_width: f32,
    is_history: bool,
    has_paste_next_hotkey: bool,
    compact_title: bool,
) -> HeaderVisibility {
    let show_nav_labels = total_width >= HEADER_NAV_LABELS_MIN_WIDTH;
    HeaderVisibility {
        show_nav_labels,
        show_full_title: !compact_title && total_width >= HEADER_FULL_TITLE_MIN_WIDTH,
        show_paste_chip: is_history
            && has_paste_next_hotkey
            && (total_width >= HEADER_PASTE_CHIP_FULL_MIN_WIDTH
                || (!show_nav_labels && total_width >= HEADER_PASTE_CHIP_COMPACT_MIN_WIDTH)),
    }
}

impl ClipboardApp {
    pub(super) fn render_top_panel(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let ctx = ui.ctx().clone();
        if self.is_minimal_ui() {
            self.render_minimal_top_panel(ui, &ctx, is_dark);
            return;
        }

        egui::Panel::top("top_panel")
            .frame(
                egui::Frame::new()
                    .fill(crate::theme::panel_background(is_dark))
                    .inner_margin(egui::Margin::symmetric(10, 5)),
            )
            .show(ui, |ui| {
                crate::theme::paint_brand_top_accent(ui.painter(), ctx.viewport_rect(), is_dark);
                ui.add_space(crate::theme::top_padding());
                self.render_header_row(ui, &ctx, is_dark);
                ui.add_space(4.0_f32);
                if self.active_view == ActiveView::History {
                    self.render_search_bar(ui, is_dark);
                    ui.add_space(4.0_f32);
                    self.render_filter_tabs(ui, is_dark);
                    ui.add_space(2.0_f32);
                }
            });
    }

    fn render_minimal_top_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, is_dark: bool) {
        egui::Panel::top("top_panel_minimal")
            .frame(
                egui::Frame::new()
                    .fill(crate::theme::panel_background(is_dark))
                    .inner_margin(egui::Margin {
                        left: 8,
                        right: 8,
                        top: 4,
                        bottom: 5,
                    }),
            )
            .show(ui, |ui| {
                crate::theme::paint_brand_top_accent(ui.painter(), ctx.viewport_rect(), is_dark);

                // Slim draggable strip (preserves macOS traffic-light clearance & window dragging).
                let drag_height = (crate::theme::top_padding() + 6.0_f32).max(10.0_f32);
                let (drag_rect, drag_resp) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), drag_height),
                    egui::Sense::drag(),
                );
                if drag_resp.drag_started() {
                    self.window_state.last_drag_or_move_instant = Some(Instant::now());
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                // Subtle centered pill grip hint on the drag strip.
                let grip_w = 28.0_f32;
                let grip_rect =
                    egui::Rect::from_center_size(drag_rect.center(), egui::vec2(grip_w, 3.0_f32));
                ui.painter().rect_filled(
                    grip_rect,
                    1.5_f32,
                    if is_dark {
                        egui::Color32::from_white_alpha(28)
                    } else {
                        egui::Color32::from_black_alpha(26)
                    },
                );

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    // Reserve width for compact filter dropdown + ⋯ app menu on the right.
                    let right_reserve = 122.0_f32;
                    let search_w = (ui.available_width() - right_reserve).max(120.0_f32);
                    ui.allocate_ui_with_layout(
                        egui::vec2(search_w, 0.0),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            self.render_search_bar(ui, is_dark);
                        },
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        self.render_minimal_app_menu(ui, ctx, is_dark);
                        self.render_minimal_filter_dropdown(ui);
                    });
                });
            });
    }

    fn render_minimal_filter_dropdown(&mut self, ui: &mut egui::Ui) {
        let old_filter = self.content_filter;
        let counts = self.filter_counts;
        let filters = &crate::i18n::current().filters;
        let current_label = match self.content_filter {
            ContentFilter::All => filters.all.as_str(),
            ContentFilter::Text => filters.text.as_str(),
            ContentFilter::Links => filters.links.as_str(),
            ContentFilter::Code => filters.code.as_str(),
            ContentFilter::Colors => filters.colors.as_str(),
            ContentFilter::Files => filters.files.as_str(),
            ContentFilter::Pinned => filters.pinned.as_str(),
            ContentFilter::Image => filters.images.as_str(),
        };
        let options = [
            (ContentFilter::All, filters.all.as_str(), counts.all),
            (
                ContentFilter::Pinned,
                filters.pinned.as_str(),
                counts.pinned,
            ),
            (ContentFilter::Text, filters.text.as_str(), counts.text),
            (ContentFilter::Code, filters.code.as_str(), counts.code),
            (ContentFilter::Links, filters.links.as_str(), counts.links),
            (
                ContentFilter::Colors,
                filters.colors.as_str(),
                counts.colors,
            ),
            (ContentFilter::Files, filters.files.as_str(), counts.files),
            (ContentFilter::Image, filters.images.as_str(), counts.images),
        ];

        egui::ComboBox::from_id_salt("minimal_filter_combo")
            .selected_text(current_label)
            .width(76.0)
            .show_ui(ui, |ui| {
                for (target, label, count) in options {
                    ui.selectable_value(
                        &mut self.content_filter,
                        target,
                        format!("{label} ({count})"),
                    );
                }
            });

        if self.content_filter != old_filter {
            self.selected_index = 0;
            self.focus_search_input = true;
            self.scroll_to_selected = true;
            self.dialogs.history_visible_limit = HISTORY_VISIBLE_BATCH_STEP;
        }
    }

    fn render_minimal_app_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, _is_dark: bool) {
        let ch = &crate::i18n::current().chrome;
        ui.menu_button("⋯", |ui| {
            if ui
                .button(icons::button_label_job(
                    ui,
                    icons::SLIDERS,
                    &ch.minimal_switch_full,
                ))
                .clicked()
            {
                self.settings.ui_mode = crate::settings::UiMode::Full;
                self.persist_settings();
                ui.close();
            }
            if ui
                .button(format!(
                    "¶ {}",
                    crate::i18n::fmt1(
                        &ch.minimal_invisibles,
                        self.settings.invisible_chars_mode.display_name()
                    )
                ))
                .on_hover_text(&ch.minimal_invisibles_tooltip)
                .clicked()
            {
                let next = self.settings.invisible_chars_mode.next();
                self.settings.invisible_chars_mode = next;
                self.persist_settings();
                self.show_toast(&format!(
                    "{} {}",
                    icons::CHECK,
                    crate::i18n::fmt1(&ch.invisibles_toast, next.display_name())
                ));
                ui.close();
            }
            ui.separator();
            if ui
                .button(icons::button_label_job(
                    ui,
                    icons::LOCK,
                    &ch.minimal_new_secret,
                ))
                .on_hover_text(crate::platform::new_secret_shortcut_tooltip())
                .clicked()
            {
                self.open_new_secret_dialog();
                ui.close();
            }
            if ui
                .button(icons::button_label_job(
                    ui,
                    icons::KEY,
                    &ch.minimal_password_forge,
                ))
                .clicked()
            {
                self.active_view = ActiveView::Generator;
                ui.close();
            }
            if ui
                .button(icons::button_label_job(
                    ui,
                    icons::GEAR,
                    &ch.minimal_preferences,
                ))
                .clicked()
            {
                self.active_view = ActiveView::Settings;
                ui.close();
            }
            ui.separator();
            if ui
                .button(icons::button_label_job(ui, icons::POWER, &ch.minimal_quit))
                .on_hover_text(crate::platform::quit_shortcut_tooltip())
                .clicked()
            {
                ui.close();
                self.quit(ctx);
            }
        });
    }

    fn render_filter_tabs(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let old_filter = self.content_filter;
        let counts = self.filter_counts;
        let filters = &crate::i18n::current().filters;

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let tabs = [
                (
                    ContentFilter::All,
                    icons::STACK,
                    filters.all.as_str(),
                    counts.all,
                ),
                (
                    ContentFilter::Pinned,
                    icons::PUSH_PIN,
                    filters.pinned.as_str(),
                    counts.pinned,
                ),
                (
                    ContentFilter::Text,
                    icons::FILE_TEXT,
                    filters.text.as_str(),
                    counts.text,
                ),
                (
                    ContentFilter::Links,
                    icons::LINK,
                    filters.links.as_str(),
                    counts.links,
                ),
                (
                    ContentFilter::Code,
                    icons::CODE,
                    filters.code.as_str(),
                    counts.code,
                ),
                (
                    ContentFilter::Colors,
                    icons::PALETTE,
                    filters.colors.as_str(),
                    counts.colors,
                ),
                (
                    ContentFilter::Files,
                    icons::FOLDER,
                    filters.files.as_str(),
                    counts.files,
                ),
                (
                    ContentFilter::Image,
                    icons::IMAGE,
                    filters.images.as_str(),
                    counts.images,
                ),
            ];

            for (target, icon, label, count) in tabs {
                let always_visible = matches!(target, ContentFilter::All | ContentFilter::Pinned);
                if !always_visible && count == 0 && self.content_filter != target {
                    continue;
                }
                if crate::theme::render_segmented_tab(
                    ui,
                    is_dark,
                    self.content_filter == target,
                    icon,
                    label,
                    count,
                )
                .clicked()
                {
                    self.content_filter = target;
                }
            }
        });

        if self.content_filter != old_filter {
            self.rebuild_filtered_indices();
            self.selected_index = 0;
            self.focus_search_input = true;
            self.scroll_to_selected = true;
            self.dialogs.history_visible_limit = HISTORY_VISIBLE_BATCH_STEP;
        }
    }

    pub(super) fn render_header_row(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        is_dark: bool,
    ) {
        let visibility = header_visibility(
            ui.available_width(),
            self.active_view == ActiveView::History,
            self.settings.active_paste_next_hotkey().is_some(),
            crate::theme::use_compact_header_icon(),
        );

        ui.horizontal(|ui| {
            ui.add_space(crate::theme::header_left_padding());

            let title_resp = if visibility.show_full_title {
                let ch = &crate::i18n::current().chrome;
                ui.heading(
                    egui::RichText::new(format!("{} {}", icons::LOCK_KEY, ch.app_title))
                        .color(crate::theme::text_primary(is_dark))
                        .strong(),
                )
            } else {
                ui.label(
                    egui::RichText::new(icons::LOCK_KEY.to_string())
                        .color(crate::theme::text_secondary(is_dark))
                        .size(14.0_f32),
                )
            };
            if title_resp.interact(egui::Sense::drag()).drag_started() {
                self.window_state.last_drag_or_move_instant = Some(Instant::now());
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }

            ui.add_space(4.0_f32);
            self.render_nav_tabs(ui, is_dark, visibility.show_nav_labels);

            if visibility.show_paste_chip {
                self.render_paste_stack_mode_chip(ui, is_dark);
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.render_header_actions(ui, ctx, is_dark);
            });
        });
    }

    fn render_nav_tabs(&mut self, ui: &mut egui::Ui, is_dark: bool, show_labels: bool) {
        let ch = &crate::i18n::current().chrome;
        let wb_tip = crate::i18n::fmt1(
            &ch.workbench_tooltip,
            crate::platform::PRIMARY_MODIFIER_NAME,
        );
        let tabs: [(ActiveView, &str, &str, &str); 4] = [
            (
                ActiveView::History,
                icons::CLOCK_COUNTER_CLOCKWISE,
                &ch.history_button,
                &ch.back_to_history_tooltip,
            ),
            (
                ActiveView::Workbench,
                icons::SLIDERS,
                &ch.nav_workbench,
                &wb_tip,
            ),
            (
                ActiveView::Generator,
                icons::KEY,
                &ch.nav_generator,
                &ch.generator_tooltip,
            ),
            (
                ActiveView::Settings,
                icons::GEAR,
                &ch.nav_settings,
                &ch.settings_tooltip,
            ),
        ];

        egui::Frame::new()
            .corner_radius(crate::theme::pill_rounding())
            .fill(crate::theme::nav_bar_track_fill(is_dark))
            .stroke(crate::theme::nav_bar_track_stroke(is_dark))
            .inner_margin(egui::Margin::same(2))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for (view, icon, label, tooltip) in tabs {
                        let is_active = self.active_view == view;
                        let opt_label = show_labels.then_some(label);
                        if crate::theme::render_nav_tab(
                            ui, is_dark, is_active, icon, opt_label, tooltip,
                        )
                        .clicked()
                            && !is_active
                        {
                            let from_history = self.active_view == ActiveView::History;
                            self.active_view = view;
                            if view == ActiveView::History {
                                self.focus_search_input = true;
                            } else if view == ActiveView::Workbench
                                && (from_history || !self.workbench.can_reset())
                            {
                                if let Some(item) = self.selected_history_item() {
                                    if self.workbench.source.item_id() != Some(item.id)
                                        || !self.workbench.can_reset()
                                    {
                                        self.workbench.load_item(&item, false);
                                    }
                                }
                            }
                        }
                    }
                });
            });
    }

    fn render_paste_stack_mode_chip(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let filtered_indices = self.get_filtered_indices();
        let marker_visible = self.paste_stack.next_marker.is_some_and(|marker_id| {
            filtered_indices
                .iter()
                .any(|&idx| self.items.get(idx).is_some_and(|item| item.id == marker_id))
        });
        let hidden_by_filter = self.paste_stack.next_marker.is_some() && !marker_visible;

        let is_fifo = self.paste_stack.mode == StackMode::Fifo;
        let (text_c, bg_c, stroke_c) = crate::theme::paste_stack_pill_colors(is_dark, is_fifo);
        let base_label = if is_fifo { "FIFO ↑" } else { "LIFO ↓" };
        let label = if hidden_by_filter {
            format!(
                "{}{}",
                base_label,
                crate::i18n::current().chrome.paste_next_hidden_suffix
            )
        } else {
            base_label.to_string()
        };
        let hotkey_badge = self.settings.paste_next_hotkey_badge();
        let tip = if hidden_by_filter {
            crate::i18n::fmt2(
                &crate::i18n::current().chrome.paste_next_tooltip_hidden,
                hotkey_badge,
                base_label,
            )
        } else {
            crate::i18n::fmt2(
                &crate::i18n::current().chrome.paste_next_tooltip,
                hotkey_badge,
                base_label,
            )
        };

        let chip_resp = egui::Frame::new()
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
            .response;
        let click_resp = ui
            .interact(
                chip_resp.rect,
                ui.scope_id().with("paste_stack_mode_chip"),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(tip);
        if click_resp.clicked() && marker_visible {
            self.paste_stack.scroll_to_marker = true;
        }
    }

    fn render_header_actions(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, is_dark: bool) {
        let ch = &crate::i18n::current().chrome;
        if ui
            .small_button(icons::button_icon(icons::X))
            .on_hover_text(&ch.hide_window_tooltip)
            .clicked()
        {
            self.hide_window(ctx, self.settings.restore_focus, false);
        }

        ui.add_space(2.0_f32);

        let quit_clicked = ui
            .scope(|ui| {
                let danger = crate::theme::error_color(is_dark);
                let visuals = &mut ui.style_mut().visuals.widgets;
                visuals.hovered.weak_bg_fill =
                    danger.gamma_multiply(if is_dark { 0.22 } else { 0.14 });
                visuals.hovered.bg_stroke = egui::Stroke::new(1.0, danger.gamma_multiply(0.55));
                visuals.hovered.fg_stroke = egui::Stroke::new(1.5, danger);
                visuals.active.weak_bg_fill =
                    danger.gamma_multiply(if is_dark { 0.32 } else { 0.22 });
                visuals.active.fg_stroke = egui::Stroke::new(1.5, danger);

                ui.small_button(icons::button_icon(icons::POWER))
                    .on_hover_text(crate::platform::quit_shortcut_tooltip())
                    .clicked()
            })
            .inner;
        if quit_clicked {
            self.quit(ctx);
        }

        if self.active_view == ActiveView::History {
            let accent = crate::theme::accent_color(is_dark);
            let secret_btn = egui::Button::new(icons::label_job(
                icons::LOCK,
                false,
                &ch.new_secret_button,
                11.0_f32,
                accent,
            ))
            .corner_radius(crate::theme::pill_rounding())
            .stroke(egui::Stroke::new(1.0, accent.gamma_multiply(0.6)));
            if ui
                .add(secret_btn)
                .on_hover_text(crate::platform::new_secret_shortcut_tooltip())
                .clicked()
            {
                self.open_new_secret_dialog();
            }

            self.render_invisible_chars_header_toggle(ui, is_dark);
            self.render_quick_look_header_toggle(ui, ctx, is_dark);
        }
    }

    fn render_quick_look_header_toggle(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        is_dark: bool,
    ) {
        let viewport_w = ctx.content_rect().width();
        let is_minimal = self.is_minimal_ui();
        let is_open = self.quick_look.is_open(viewport_w, is_minimal);
        let accent = crate::theme::accent_color(is_dark);
        let fg = if is_open {
            accent
        } else {
            crate::theme::text_secondary(is_dark)
        };
        let mut btn = egui::Button::new(icons::button_icon(icons::EYE).color(fg))
            .corner_radius(crate::theme::pill_rounding());
        if is_open {
            btn = btn
                .fill(accent.gamma_multiply(if is_dark { 0.22 } else { 0.14 }))
                .stroke(egui::Stroke::new(1.0, accent.gamma_multiply(0.6)));
        }
        if ui
            .add(btn)
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(&crate::i18n::current().quick_look.toggle_tooltip)
            .clicked()
        {
            self.quick_look.toggle(viewport_w, is_minimal);
        }
    }

    fn render_invisible_chars_header_toggle(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let ch = &crate::i18n::current().chrome;
        let accent = crate::theme::accent_color(is_dark);
        let invis_mode = self.settings.invisible_chars_mode;
        let invis_active = invis_mode.is_enabled();
        let invis_fg = if invis_active {
            accent
        } else {
            crate::theme::text_secondary(is_dark)
        };
        let mut invis_btn = egui::Button::new(
            egui::RichText::new("¶")
                .size(12.0_f32)
                .color(invis_fg)
                .strong(),
        )
        .corner_radius(crate::theme::pill_rounding());
        if invis_active {
            invis_btn = invis_btn
                .fill(accent.gamma_multiply(if is_dark { 0.22 } else { 0.14 }))
                .stroke(egui::Stroke::new(1.0, accent.gamma_multiply(0.6)));
        }
        let invis_tip = crate::i18n::fmt2(
            &ch.invisibles_tooltip,
            invis_mode.display_name(),
            invis_mode.next().display_name(),
        );
        if ui.add(invis_btn).on_hover_text(invis_tip).clicked() {
            let next = invis_mode.next();
            self.settings.invisible_chars_mode = next;
            if self.persist_settings() {
                self.show_toast(&format!(
                    "{} {}",
                    icons::CHECK,
                    crate::i18n::fmt1(&ch.invisibles_toast, next.display_name())
                ));
            }
        }
    }

    fn format_match_count(count: usize) -> String {
        let ch = &crate::i18n::current().chrome;
        crate::i18n::fmt1(
            crate::i18n::plural(count, &ch.match_singular, &ch.match_plural),
            count,
        )
    }

    fn render_search_esc_badge(ui: &mut egui::Ui, is_dark: bool) {
        let ch = &crate::i18n::current().chrome;
        let fill = if is_dark {
            egui::Color32::from_white_alpha(14)
        } else {
            egui::Color32::from_black_alpha(10)
        };
        let stroke = if is_dark {
            egui::Color32::from_white_alpha(22)
        } else {
            egui::Color32::from_black_alpha(18)
        };
        egui::Frame::new()
            .corner_radius(crate::theme::pill_rounding())
            .fill(fill)
            .stroke(egui::Stroke::new(1.0, stroke))
            .inner_margin(egui::Margin::symmetric(5, 2))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new("ESC")
                        .size(10.0_f32)
                        .color(crate::theme::text_secondary(is_dark))
                        .strong(),
                )
                .on_hover_text(&ch.esc_dismiss_tooltip);
            });
    }

    fn render_search_trailing(&mut self, ui: &mut egui::Ui, is_dark: bool, has_query: bool) {
        if self.search_query.is_empty() {
            Self::render_search_esc_badge(ui, is_dark);
            return;
        }
        if has_query {
            let count_text = Self::format_match_count(self.filtered_indices.len());
            ui.label(
                egui::RichText::new(count_text)
                    .size(10.0_f32)
                    .color(crate::theme::text_secondary(is_dark)),
            );
        }
        if ui
            .add(
                egui::Button::new(icons::button_icon(icons::X))
                    .frame(false)
                    .min_size(egui::vec2(20.0, 20.0)),
            )
            .on_hover_text(&crate::i18n::current().chrome.clear_search_tooltip)
            .clicked()
        {
            self.search_query.clear();
        }
    }

    fn render_search_bar(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let ch = &crate::i18n::current().chrome;
        let search_id = ui.make_persistent_id("main_history_search_input");
        let is_focused = self.focus_search_input || ui.memory(|mem| mem.has_focus(search_id));
        egui::Frame::new()
            .fill(crate::theme::search_bg(is_dark))
            .stroke(crate::theme::search_stroke(is_dark, is_focused))
            .corner_radius(crate::theme::search_rounding())
            .inner_margin(egui::Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(icons::MAGNIFYING_GLASS)
                            .color(crate::theme::text_secondary(is_dark))
                            .size(13.0_f32),
                    );
                    let has_query = !self.search_query.trim().is_empty();
                    let trailing_width = if has_query { 96.0_f32 } else { 38.0_f32 };
                    let edit_width = (ui.available_width() - trailing_width).max(60.0);
                    let search_box = ui.add(
                        egui::TextEdit::singleline(&mut self.search_query)
                            .id(search_id)
                            .hint_text(
                                egui::RichText::new(&ch.search_hint)
                                    .color(crate::theme::text_secondary(is_dark)),
                            )
                            .frame(egui::Frame::NONE)
                            .desired_width(edit_width),
                    );

                    self.render_search_trailing(ui, is_dark, has_query);

                    if self.focus_search_input {
                        search_box.request_focus();
                        self.focus_search_input = false;
                    }
                });
            });
    }

    pub(super) fn render_bottom_panel(&self, ui: &mut egui::Ui, is_dark: bool) {
        if self.is_minimal_ui() {
            return;
        }

        egui::Panel::bottom("bottom_panel")
            .frame(
                egui::Frame::new()
                    .fill(crate::theme::panel_background(is_dark))
                    .stroke(egui::Stroke::new(
                        1.0_f32,
                        crate::theme::bottom_panel_stroke(is_dark),
                    ))
                    .inner_margin(egui::Margin::symmetric(10, 6)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    self.render_storage_status(ui, is_dark);
                    Self::render_navigation_hint(ui, self.active_view, is_dark);
                });
            });
    }

    /// Renders the active toast as a floating overlay pill anchored above the bottom edge
    /// so neither Full nor Minimal mode experiences layout shift.
    #[allow(clippy::cast_precision_loss)]
    pub(super) fn render_toast_overlay(&mut self, ctx: &egui::Context, is_dark: bool) {
        let Some(toast) = self.toast.as_ref() else {
            return;
        };

        let elapsed = toast.shown_at.elapsed();
        if elapsed >= toast.duration {
            if toast.can_undo_delete {
                self.pending_undo_delete = None;
            }
            self.toast = None;
            return;
        }

        let fade_window = Duration::from_millis(700);
        let fade_start = toast.duration.saturating_sub(fade_window);
        let alpha_factor = fade_start.checked_sub(elapsed).map_or_else(
            || {
                ctx.request_repaint();
                let past = elapsed.saturating_sub(fade_start).as_millis() as f32;
                (1.0_f32 - past / 700.0).clamp(0.0, 1.0)
            },
            |until_fade| {
                ctx.request_repaint_after(until_fade);
                1.0_f32
            },
        );

        let (base_bg, base_stroke, base_text) = Self::toast_colors(toast.severity, is_dark);
        let bg_color = base_bg.gamma_multiply(alpha_factor);
        let stroke_color = base_stroke.gamma_multiply(alpha_factor);
        let text_color = base_text.gamma_multiply(alpha_factor);
        let show_undo = toast.can_undo_delete && self.pending_undo_delete.is_some();
        let message = toast.message.clone();
        let bottom_offset = if self.is_minimal_ui() { -12.0 } else { -36.0 };

        let mut undo_clicked = false;
        egui::Area::new(egui::Id::unique("floating_toast_overlay"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, bottom_offset))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .corner_radius(crate::theme::pill_rounding())
                    .fill(bg_color)
                    .stroke(egui::Stroke::new(1.0, stroke_color))
                    .shadow(crate::theme::card_shadow(is_dark, true))
                    .inner_margin(egui::Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.label(
                                egui::RichText::new(&message)
                                    .size(11.0)
                                    .color(text_color)
                                    .strong(),
                            );
                            if show_undo {
                                let undo_label = &crate::i18n::current().history.undo_delete;
                                let undo_btn = egui::Button::new(
                                    egui::RichText::new(undo_label)
                                        .size(11.0)
                                        .color(text_color)
                                        .strong(),
                                )
                                .fill(stroke_color.gamma_multiply(0.18))
                                .stroke(egui::Stroke::new(1.0, stroke_color.gamma_multiply(0.6)))
                                .corner_radius(crate::theme::pill_rounding())
                                .small();
                                if ui
                                    .add(undo_btn)
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    undo_clicked = true;
                                }
                            }
                        });
                    });
            });

        if undo_clicked {
            self.undo_last_delete();
        }
    }

    /// Maps a severity to the toast background and accent colors.
    const fn toast_colors(
        severity: ToastSeverity,
        is_dark: bool,
    ) -> (egui::Color32, egui::Color32, egui::Color32) {
        let (background, accent) = match severity {
            ToastSeverity::Success => (
                if is_dark {
                    egui::Color32::from_rgba_premultiplied(18, 48, 28, 180)
                } else {
                    egui::Color32::from_rgba_premultiplied(235, 250, 240, 230)
                },
                crate::theme::success_color(is_dark),
            ),
            ToastSeverity::Warning => (
                if is_dark {
                    egui::Color32::from_rgba_premultiplied(48, 38, 18, 180)
                } else {
                    egui::Color32::from_rgba_premultiplied(254, 248, 235, 230)
                },
                crate::theme::warning_color(is_dark),
            ),
            ToastSeverity::Error => (
                if is_dark {
                    egui::Color32::from_rgba_premultiplied(48, 18, 20, 180)
                } else {
                    egui::Color32::from_rgba_premultiplied(254, 235, 238, 230)
                },
                crate::theme::error_color(is_dark),
            ),
        };
        (background, accent, accent)
    }

    /// Renders the key-storage status shown when no toast is active.
    fn render_storage_status(&self, ui: &mut egui::Ui, is_dark: bool) {
        let ch = &crate::i18n::current().chrome;
        let size_segment = if self.dialogs.db_size_bytes > 0 {
            format!(" • {}", format_byte_size(self.dialogs.db_size_bytes))
        } else {
            String::new()
        };
        let key_status = match self.key_storage_mode {
            crate::crypto::KeyStorageMode::OsKeyring => format!(
                "{} {}",
                icons::SHIELD_CHECK,
                crate::i18n::fmt2(
                    &ch.status_entries_encrypted,
                    self.items.len(),
                    &size_segment
                )
            ),
            crate::crypto::KeyStorageMode::LocalFileFallback => format!(
                "{} {}",
                icons::WARNING,
                crate::i18n::fmt2(
                    &ch.status_entries_local_key,
                    self.items.len(),
                    &size_segment
                )
            ),
            crate::crypto::KeyStorageMode::LocalFileFallbackDegraded => format!(
                "{} {}",
                icons::WARNING,
                crate::i18n::fmt2(
                    &ch.status_entries_degraded_key,
                    self.items.len(),
                    &size_segment
                )
            ),
        };
        let status_color = match self.key_storage_mode {
            crate::crypto::KeyStorageMode::OsKeyring => crate::theme::text_secondary(is_dark),
            crate::crypto::KeyStorageMode::LocalFileFallback => {
                crate::theme::warning_color(is_dark)
            }
            crate::crypto::KeyStorageMode::LocalFileFallbackDegraded => {
                crate::theme::error_color(is_dark)
            }
        };
        ui.label(
            egui::RichText::new(key_status)
                .color(status_color)
                .size(11.0_f32),
        );
    }

    /// Renders the right-aligned navigation/keyboard hint for the active view.
    fn render_navigation_hint(ui: &mut egui::Ui, active_view: ActiveView, is_dark: bool) {
        let ch = &crate::i18n::current().chrome;
        let hint = match active_view {
            ActiveView::History => crate::platform::navigation_hint_label(),
            ActiveView::Workbench => ch.nav_hint_workbench.as_str(),
            ActiveView::Settings => ch.nav_hint_settings.as_str(),
            ActiveView::Generator => ch.nav_hint_generator.as_str(),
        };
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                egui::RichText::new(hint)
                    .color(crate::theme::text_secondary(is_dark))
                    .size(11.0_f32),
            );
        });
    }
}
