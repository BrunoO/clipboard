//! Transform Workbench UI panel renderer (`ActiveView::Workbench`).

use super::workbench::{OcrDestination, WorkbenchSource, WorkbenchState, WorkbenchStatus};
use super::workbench_find::SpecialCharKind;
use super::{ActiveView, ClipboardApp};
use crate::icons;
use crate::image_transform::{ImageTransform, ImageTransformCategory};
use crate::script::ScriptTarget;
use crate::transform::{TextTransform, TransformCategory};
use eframe::egui;
use std::ops::Range;

const COMPACT_FIND_BAR_WIDTH: f32 = 480.0;

const WORKBENCH_CATEGORIES: &[TransformCategory] = &[
    TransformCategory::AiPrompt,
    TransformCategory::Cleanup,
    TransformCategory::Developer,
    TransformCategory::Excel,
    TransformCategory::PowerBi,
    TransformCategory::Lines,
    TransformCategory::Case,
    TransformCategory::Url,
];

enum CatalogAction {
    ImageScript(i64, String),
    ImageTransform(i64, ImageTransform),
    Builtin(TextTransform),
    TextScript(usize),
}

fn catalog_entry_matches(terms_lower: &[String], name: &str, category_label: &str) -> bool {
    if terms_lower.is_empty() {
        return true;
    }
    let name_lower = name.to_lowercase();
    let cat_lower = category_label.to_lowercase();
    terms_lower
        .iter()
        .all(|term| name_lower.contains(term) || cat_lower.contains(term))
}

fn catalog_button_job(
    prefix_icon: Option<&str>,
    name: &str,
    query: &str,
    applies: bool,
    is_dark: bool,
) -> egui::text::LayoutJob {
    let color = if applies {
        crate::theme::text_primary(is_dark)
    } else {
        crate::theme::text_secondary(is_dark)
    };
    let base_format = egui::TextFormat::simple(egui::FontId::proportional(11.5), color);
    let mut job = egui::text::LayoutJob::default();
    if let Some(icon) = prefix_icon {
        job.append(&format!("{icon} "), 0.0, base_format.clone());
    }
    super::search_highlight::append_highlighted_segment(
        &mut job,
        name,
        query,
        base_format,
        is_dark,
    );
    job
}

fn special_char_menu_label(kind: SpecialCharKind) -> String {
    let wb = &crate::i18n::current().workbench;
    let name = match kind {
        SpecialCharKind::Newline => wb.special_newline.as_str(),
        SpecialCharKind::Crlf => wb.special_crlf.as_str(),
        SpecialCharKind::Tab => wb.special_tab.as_str(),
        SpecialCharKind::Nbsp => wb.special_nbsp.as_str(),
        SpecialCharKind::NarrowNbsp => wb.special_narrow_nbsp.as_str(),
        SpecialCharKind::Zwsp => wb.special_zwsp.as_str(),
        SpecialCharKind::Zwnj => wb.special_zwnj.as_str(),
        SpecialCharKind::Zwj => wb.special_zwj.as_str(),
        SpecialCharKind::Bom => wb.special_bom.as_str(),
        SpecialCharKind::SoftHyphen => wb.special_soft_hyphen.as_str(),
        SpecialCharKind::CarriageReturn => wb.special_cr.as_str(),
    };
    format!("{} {name} ({})", kind.symbol(), kind.token())
}

fn build_highlighted_editor_job(
    text: &str,
    ranges: &[Range<usize>],
    active_match: usize,
    font_id: egui::FontId,
    wrap_width: f32,
    is_dark: bool,
) -> egui::text::LayoutJob {
    let base_format =
        egui::TextFormat::simple(font_id.clone(), crate::theme::text_primary(is_dark));
    let (match_text_color, match_fill_color) = crate::theme::search_highlight_colors(is_dark);
    let match_format = egui::TextFormat {
        font_id: font_id.clone(),
        color: match_text_color,
        background: match_fill_color,
        ..Default::default()
    };
    let active_fill = crate::theme::accent_color(is_dark);
    let active_text = crate::theme::on_accent_text(is_dark);
    let active_format = egui::TextFormat {
        font_id,
        color: active_text,
        background: active_fill,
        underline: egui::Stroke::new(1.0, active_text),
        ..Default::default()
    };

    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = wrap_width;

    let mut cursor = 0;
    for (idx, range) in ranges.iter().enumerate() {
        if range.start < cursor
            || range.end > text.len()
            || !text.is_char_boundary(range.start)
            || !text.is_char_boundary(range.end)
        {
            continue;
        }
        if range.start > cursor {
            job.append(&text[cursor..range.start], 0.0, base_format.clone());
        }
        let fmt = if idx == active_match {
            active_format.clone()
        } else {
            match_format.clone()
        };
        job.append(&text[range.start..range.end], 0.0, fmt);
        cursor = range.end;
    }
    if cursor < text.len() {
        job.append(&text[cursor..], 0.0, base_format);
    }

    job
}

/// Returns `true` when the Workbench output toolbar's left title/status and right-aligned
/// controls (`Find`, `Wrap`, `Mono`, and line/char metrics) fit comfortably on a single row
/// without the right-to-left layout colliding with `"• Uncommitted edit"`.
fn output_toolbar_fits_single_row(
    available_width: f32,
    has_uncommitted_edit: bool,
    metrics_len: usize,
) -> bool {
    let left_width = if has_uncommitted_edit { 215.0 } else { 100.0 };
    #[allow(
        clippy::cast_precision_loss,
        reason = "metrics_len * 7.0 is bounded by reasonable text lengths, fits in f32 without precision loss"
    )]
    let metrics_width = (metrics_len as f32) * 7.0;
    // Find button + Wrap checkbox + Mono checkbox + spacing + metrics + safety gap
    let right_width = 185.0 + metrics_width;
    available_width >= left_width + right_width + 16.0
}

fn render_output_toolbar_title(ui: &mut egui::Ui, has_uncommitted_edit: bool, is_dark: bool) {
    let wb = &crate::i18n::current().workbench;
    ui.label(
        egui::RichText::new(&wb.output_buffer)
            .strong()
            .size(12.0)
            .color(crate::theme::text_primary(is_dark)),
    );
    if has_uncommitted_edit {
        ui.label(
            egui::RichText::new(&wb.uncommitted_edit)
                .size(11.0)
                .color(crate::theme::warning_color(is_dark)),
        );
    }
}

impl ClipboardApp {
    pub(super) fn render_workbench_panel(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let ctx = ui.ctx().clone();
        self.handle_workbench_shortcuts(&ctx);

        let panel_bg = crate::theme::panel_background(is_dark);

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(panel_bg)
                    .inner_margin(egui::Margin::symmetric(12, 8)),
            )
            .show(ui, |ui| {
                self.render_workbench_header(ui, &ctx, is_dark);
                ui.add_space(6.0);
                self.render_workbench_source_bar(ui, is_dark);
                ui.add_space(8.0);

                egui::Panel::bottom("workbench_steps_panel")
                    .frame(egui::Frame::new().fill(panel_bg))
                    .resizable(false)
                    .show(ui, |ui| {
                        ui.add_space(6.0);
                        self.render_workbench_steps(ui, is_dark);
                    });

                let avail_w = ui.available_width();
                if avail_w >= 460.0 {
                    let default_catalog_w = (avail_w * 0.34).clamp(175.0, 260.0);
                    egui::Panel::left("workbench_catalog_panel")
                        .frame(egui::Frame::new().fill(panel_bg))
                        .resizable(true)
                        .default_size(default_catalog_w)
                        .size_range(160.0..=300.0)
                        .show(ui, |ui| {
                            self.render_workbench_catalog(ui, is_dark);
                        });

                    egui::CentralPanel::default()
                        .frame(
                            egui::Frame::new()
                                .fill(panel_bg)
                                .inner_margin(egui::Margin {
                                    left: 8,
                                    ..egui::Margin::ZERO
                                }),
                        )
                        .show(ui, |ui| {
                            self.render_workbench_output(ui, &ctx, is_dark);
                        });
                } else {
                    self.render_workbench_catalog(ui, is_dark);
                    ui.add_space(8.0);
                    self.render_workbench_output(ui, &ctx, is_dark);
                }
            });
    }

    fn handle_workbench_shortcuts(&mut self, ctx: &egui::Context) {
        let (focus_catalog, open_replace, finalize_close, close_find) = ctx.input_mut(|i| {
            let catalog = i.consume_key(egui::Modifiers::COMMAND, egui::Key::F);
            let replace = !catalog && i.consume_key(egui::Modifiers::COMMAND, egui::Key::H);
            let finalize =
                !catalog && !replace && i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter);
            let esc = self.workbench.find.open
                && !catalog
                && !replace
                && !finalize
                && i.consume_key(egui::Modifiers::NONE, egui::Key::Escape);
            (catalog, replace, finalize, esc)
        });
        if focus_catalog {
            self.workbench.focus_search = true;
            return;
        }
        if open_replace {
            self.workbench.open_find_replace();
            return;
        }
        if close_find {
            self.workbench.close_find_replace();
            return;
        }
        if finalize_close {
            if self.workbench.can_finalize() {
                self.finalize_workbench_copy(ctx, true);
            }
            return;
        }

        // Don't hijack Undo/Redo while the user is actively typing inside a TextEdit.
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let (undo, redo) = ctx.input_mut(|i| {
            let redo = i.consume_key(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::Z,
            );
            let undo = !redo && i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z);
            (undo, redo)
        });
        if undo {
            self.workbench.undo(ctx);
        } else if redo {
            self.workbench.redo(ctx);
        }
    }

    fn render_workbench_header(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, is_dark: bool) {
        ui.horizontal_wrapped(|ui| {
            Self::render_workbench_title(ui, is_dark);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.render_workbench_header_right_column(ui, ctx, is_dark);
            });
        });
    }

    fn render_workbench_header_right_column(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        is_dark: bool,
    ) {
        let can_finalize = self.workbench.can_finalize();
        self.render_workbench_finalize_controls(ui, ctx, is_dark, can_finalize);
        ui.add_space(4.0);
        self.render_workbench_reset_controls(ui, is_dark);
        self.render_workbench_undo_redo_controls(ui);
    }

    fn render_workbench_title(ui: &mut egui::Ui, is_dark: bool) {
        let wb = &crate::i18n::current().workbench;
        ui.label(icons::label_job(
            icons::SLIDERS,
            false,
            &wb.title,
            15.0,
            crate::theme::text_primary(is_dark),
        ));
    }

    fn render_workbench_finalize_controls(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        is_dark: bool,
        can_finalize: bool,
    ) {
        let wb = &crate::i18n::current().workbench;
        ui.add_enabled_ui(can_finalize, |ui| {
            ui.menu_button("▾", |ui| {
                if ui
                    .button(icons::button_label_job(ui, icons::COPY, &wb.copy_stay_open))
                    .clicked()
                {
                    ui.close();
                    self.finalize_workbench_copy(ctx, false);
                }
                let mod_name = crate::platform::PRIMARY_MODIFIER_NAME;
                if ui
                    .button(icons::button_label_job(
                        ui,
                        icons::CHECK,
                        &crate::i18n::fmt1(&wb.copy_and_close, mod_name),
                    ))
                    .clicked()
                {
                    ui.close();
                    self.finalize_workbench_copy(ctx, true);
                }
                ui.separator();
                if ui
                    .button(icons::button_label_job(
                        ui,
                        icons::DATABASE,
                        &wb.save_as_new,
                    ))
                    .clicked()
                {
                    ui.close();
                    self.save_workbench_as_new_entry();
                }
            });

            let accent = crate::theme::accent_color(is_dark);
            let copy_label =
                icons::label_job(icons::COPY, false, &wb.copy, 11.5, egui::Color32::WHITE);
            let copy_btn = egui::Button::new(copy_label).fill(accent);
            if ui.add(copy_btn).on_hover_text(&wb.copy_tooltip).clicked() {
                self.finalize_workbench_copy(ctx, false);
            }
        });
    }

    fn render_workbench_reset_controls(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let wb = &crate::i18n::current().workbench;
        if self.workbench.confirm_reset {
            if ui
                .small_button(
                    egui::RichText::new(&wb.confirm_reset)
                        .color(crate::theme::error_color(is_dark)),
                )
                .clicked()
            {
                self.workbench.reset_to_source();
            }
            if ui.small_button(&wb.cancel).clicked() {
                self.workbench.confirm_reset = false;
            }
        } else if ui
            .add_enabled(
                self.workbench.can_reset(),
                egui::Button::new(&wb.reset).small(),
            )
            .on_hover_text(&wb.reset_tooltip)
            .clicked()
        {
            self.workbench.confirm_reset = true;
        }
    }

    fn render_workbench_undo_redo_controls(&mut self, ui: &mut egui::Ui) {
        if self.workbench.can_redo() {
            self.render_redo_button(ui);
        }
        if self.workbench.can_undo() {
            self.render_undo_button(ui);
        }
    }

    fn render_redo_button(&mut self, ui: &mut egui::Ui) {
        let wb = &crate::i18n::current().workbench;
        if ui
            .add_enabled(
                self.workbench.can_redo(),
                egui::Button::new(&wb.redo).small(),
            )
            .on_hover_text(&wb.redo_tooltip)
            .clicked()
        {
            self.workbench.redo(ui.ctx());
        }
    }

    fn render_undo_button(&mut self, ui: &mut egui::Ui) {
        let wb = &crate::i18n::current().workbench;
        if ui
            .add_enabled(
                self.workbench.can_undo(),
                egui::Button::new(&wb.undo).small(),
            )
            .on_hover_text(&wb.undo_tooltip)
            .clicked()
        {
            self.workbench.undo(ui.ctx());
        }
    }
    fn render_workbench_source_bar(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let frame = crate::theme::card_frame(is_dark)
            .corner_radius(6)
            .inner_margin(egui::Margin::symmetric(8, 5));

        frame.show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                Self::render_workbench_source_details(ui, &self.workbench, is_dark);

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.render_workbench_source_actions(ui);
                });
            });
        });
    }

    fn render_workbench_source_details(
        ui: &mut egui::Ui,
        workbench: &WorkbenchState,
        is_dark: bool,
    ) {
        let wb = &crate::i18n::current().workbench;
        ui.label(
            egui::RichText::new(&wb.source_label)
                .size(11.0)
                .color(crate::theme::text_secondary(is_dark)),
        );
        ui.label(
            egui::RichText::new(workbench.source.badge_label())
                .monospace()
                .size(11.0)
                .color(crate::theme::text_primary(is_dark)),
        );

        if let WorkbenchSource::HistoryItem {
            label: Some(label), ..
        } = &workbench.source
        {
            ui.label(
                egui::RichText::new(format!("· {label}"))
                    .strong()
                    .size(11.0)
                    .color(crate::theme::text_primary(is_dark)),
            );
        }

        if workbench.is_secret {
            ui.label(
                egui::RichText::new(format!("{} {}", icons::LOCK, wb.secret_concealed))
                    .size(11.0)
                    .color(crate::theme::warning_color(is_dark)),
            );
        } else if let Some(first) = workbench.steps.first() {
            if !first.output.is_empty() {
                let preview =
                    Self::format_display_preview(first.output.as_str(), 44).replace('\n', " ↵ ");
                ui.label(
                    egui::RichText::new(format!("\"{preview}\""))
                        .monospace()
                        .size(11.0)
                        .color(crate::theme::text_secondary(is_dark)),
                );
            }
        }
    }

    fn render_workbench_source_actions(&mut self, ui: &mut egui::Ui) {
        let wb = &crate::i18n::current().workbench;
        if self.workbench.is_secret {
            let (icon, label) = if self.workbench.reveal_secret {
                (icons::EYE_SLASH, wb.hide.as_str())
            } else {
                (icons::EYE, wb.reveal.as_str())
            };
            let reveal_label = icons::button_label_job(ui, icon, label);
            if ui.small_button(reveal_label).clicked() {
                self.workbench.toggle_reveal_secret();
            }
        }

        if let Some(item_id) = self.workbench.source.item_id() {
            self.render_workbench_reload_button(ui, item_id);
        }

        let has_content_to_clear = !matches!(self.workbench.source, WorkbenchSource::AdHoc)
            || !self.workbench.current_text().is_empty()
            || self.workbench.can_reset();
        if has_content_to_clear
            && ui
                .small_button(&wb.new_empty)
                .on_hover_text(&wb.new_empty_tooltip)
                .clicked()
        {
            self.workbench.load_empty(false);
        }
    }

    fn render_workbench_reload_button(&mut self, ui: &mut egui::Ui, item_id: i64) {
        let wb = &crate::i18n::current().workbench;
        let reload_label =
            icons::button_label_job(ui, icons::ARROWS_CLOCKWISE, &wb.reload_original);
        if !ui
            .small_button(reload_label)
            .on_hover_text(&wb.reload_original_tooltip)
            .clicked()
        {
            return;
        }

        if let Some(item) = self.items.iter().find(|item| item.id == item_id).cloned() {
            self.workbench.load_item(&item, false);
            self.show_toast(&format!(
                "{} {}",
                icons::CHECK,
                crate::i18n::current().workbench.reloaded_toast
            ));
        } else {
            self.workbench.status = WorkbenchStatus::Error(
                crate::i18n::current()
                    .workbench
                    .original_unavailable
                    .clone(),
            );
        }
    }

    #[allow(
        clippy::too_many_lines,
        reason = "catalog renders built-in, image, script, and empty-state sections"
    )]
    fn render_workbench_catalog(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        self.workbench.refresh_applicability(&self.script_registry);

        let frame = crate::theme::card_frame(is_dark)
            .corner_radius(8)
            .inner_margin(egui::Margin::same(8));

        frame.show(ui, |ui| {
            let wb = &crate::i18n::current().workbench;
            let mod_name = crate::platform::PRIMARY_MODIFIER_NAME;
            let search_resp = ui.add(
                egui::TextEdit::singleline(&mut self.workbench.search_query)
                    .hint_text(crate::i18n::fmt1(&wb.filter_hint, mod_name))
                    .desired_width(f32::INFINITY),
            );
            if self.workbench.focus_search {
                search_resp.request_focus();
                self.workbench.focus_search = false;
            }
            let submit_top =
                search_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

            ui.add_space(4.0);
            ui.checkbox(&mut self.workbench.show_all_transforms, &wb.show_all);
            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);

            let raw_query = self.workbench.search_query.clone();
            let terms_lower: Vec<String> = super::search_highlight::parse_search_terms(&raw_query)
                .into_iter()
                .map(|t| t.to_lowercase())
                .collect();
            let show_all = self.workbench.show_all_transforms;
            let mut clicked_action: Option<CatalogAction> = None;
            let mut first_match: Option<CatalogAction> = None;

            let scroll_max_h = ui.available_height().max(120.0);
            egui::ScrollArea::vertical()
                .id_salt("workbench_catalog_scroll")
                .max_height(scroll_max_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let shown_image_transforms = self.render_catalog_image_transforms(
                        ui,
                        is_dark,
                        &raw_query,
                        &terms_lower,
                        show_all,
                        &mut clicked_action,
                        &mut first_match,
                    );
                    let shown_image_scripts = self.render_catalog_image_scripts(
                        ui,
                        is_dark,
                        &raw_query,
                        &terms_lower,
                        show_all,
                        &mut clicked_action,
                        &mut first_match,
                    );
                    let shown_builtins = self.render_catalog_builtins(
                        ui,
                        is_dark,
                        &raw_query,
                        &terms_lower,
                        show_all,
                        &mut clicked_action,
                        &mut first_match,
                    );
                    let shown_scripts = self.render_catalog_scripts(
                        ui,
                        is_dark,
                        &raw_query,
                        &terms_lower,
                        show_all,
                        &mut clicked_action,
                        &mut first_match,
                    );

                    if !shown_image_transforms
                        && !shown_image_scripts
                        && !shown_builtins
                        && !shown_scripts
                    {
                        ui.label(
                            egui::RichText::new(&wb.no_matching_transforms)
                                .size(11.0)
                                .color(crate::theme::text_secondary(is_dark)),
                        );
                    }
                });

            let action_to_run =
                clicked_action.or_else(|| submit_top.then_some(first_match).flatten());
            match action_to_run {
                Some(CatalogAction::ImageScript(image_id, filename)) => {
                    let ctx = ui.ctx().clone();
                    self.run_workbench_image_script(image_id, &filename, &ctx);
                }
                Some(CatalogAction::ImageTransform(image_id, transform)) => {
                    let ctx = ui.ctx().clone();
                    self.run_workbench_image_transform(image_id, transform, &ctx);
                }
                Some(CatalogAction::Builtin(transform)) => {
                    let _ = self.workbench.apply_builtin(transform);
                }
                Some(CatalogAction::TextScript(idx)) => {
                    if let Some(script) = self.script_registry.scripts().get(idx) {
                        let _ = self.workbench.apply_script(&self.script_registry, script);
                    }
                }
                None => {}
            }
        });
    }

    fn workbench_transform_tooltip(tooltip: &str, applies: bool) -> String {
        let note = crate::i18n::current().workbench.not_auto_text.as_str();
        if applies {
            tooltip.to_string()
        } else if tooltip.is_empty() {
            note.to_string()
        } else {
            format!("{tooltip}\n{note}")
        }
    }

    fn workbench_image_transform_tooltip(transform: ImageTransform, applies: bool) -> String {
        let wb = &crate::i18n::current().workbench;
        let tooltip = transform.tooltip();
        if transform == ImageTransform::CopyBase64DataUri && applies {
            return tooltip.to_string();
        }
        if !applies {
            return if tooltip.is_empty() {
                wb.not_auto_image.clone()
            } else {
                format!("{tooltip}\n{}", wb.not_auto_image)
            };
        }
        format!("{tooltip}\n{}", wb.image_script_preview_tooltip)
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "catalog section renderer shares query, terms, and action out-params"
    )]
    fn render_catalog_image_transforms(
        &self,
        ui: &mut egui::Ui,
        is_dark: bool,
        raw_query: &str,
        terms_lower: &[String],
        show_all: bool,
        clicked_action: &mut Option<CatalogAction>,
        first_match: &mut Option<CatalogAction>,
    ) -> bool {
        if !self.workbench.is_image_stage() {
            return false;
        }
        let WorkbenchSource::ImageOcr { id: image_id, .. } = self.workbench.source else {
            return false;
        };

        let mut shown_any = false;
        for category in ImageTransformCategory::ALL {
            let matching: Vec<(ImageTransform, bool)> = ImageTransform::ALL
                .iter()
                .copied()
                .filter(|t| t.category() == category)
                .filter_map(|t| {
                    let applies = self.workbench.is_image_transform_applicable(t);
                    if !show_all && !applies {
                        return None;
                    }
                    if !catalog_entry_matches(terms_lower, t.label(), category.label()) {
                        return None;
                    }
                    Some((t, applies))
                })
                .collect();
            if matching.is_empty() {
                continue;
            }
            if !shown_any {
                let wb = &crate::i18n::current().workbench;
                ui.label(
                    egui::RichText::new(&wb.image_transforms_heading)
                        .strong()
                        .size(11.0)
                        .color(crate::theme::text_secondary(is_dark)),
                );
                shown_any = true;
            }
            ui.label(
                egui::RichText::new(category.label())
                    .strong()
                    .size(10.5)
                    .color(crate::theme::text_secondary(is_dark)),
            );
            for (transform, applies) in matching {
                if first_match.is_none() {
                    *first_match = Some(CatalogAction::ImageTransform(image_id, transform));
                }
                let job = catalog_button_job(
                    Some(icons::IMAGE),
                    transform.label(),
                    raw_query,
                    applies,
                    is_dark,
                );
                let hover_tooltip = Self::workbench_image_transform_tooltip(transform, applies);
                let resp = ui
                    .add_sized([ui.available_width(), 22.0], egui::Button::new(job))
                    .on_hover_text(hover_tooltip);
                if resp.clicked() {
                    *clicked_action = Some(CatalogAction::ImageTransform(image_id, transform));
                }
            }
            ui.add_space(4.0);
        }
        shown_any
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "catalog section renderer shares query, terms, and action out-params"
    )]
    fn render_catalog_image_scripts(
        &self,
        ui: &mut egui::Ui,
        is_dark: bool,
        raw_query: &str,
        terms_lower: &[String],
        show_all: bool,
        clicked_action: &mut Option<CatalogAction>,
        first_match: &mut Option<CatalogAction>,
    ) -> bool {
        if !self.workbench.is_image_stage() {
            return false;
        }
        let WorkbenchSource::ImageOcr { id: image_id, .. } = self.workbench.source else {
            return false;
        };

        let matching_scripts: Vec<(String, String, String, bool)> = self
            .script_registry
            .scripts()
            .iter()
            .filter(|s| s.target == ScriptTarget::Image)
            .filter_map(|s| {
                let applies = self.workbench.is_script_applicable(&s.filename);
                if !show_all && !applies {
                    return None;
                }
                if !catalog_entry_matches(terms_lower, &s.name, "image scripts rhai") {
                    return None;
                }
                Some((
                    s.filename.clone(),
                    s.name.clone(),
                    s.tooltip.clone(),
                    applies,
                ))
            })
            .collect();

        if matching_scripts.is_empty() {
            return false;
        }

        let wb = &crate::i18n::current().workbench;
        ui.label(
            egui::RichText::new(&wb.image_scripts_heading)
                .strong()
                .size(11.0)
                .color(crate::theme::text_secondary(is_dark)),
        );
        for (filename, name, tooltip, applies) in matching_scripts {
            if first_match.is_none() {
                *first_match = Some(CatalogAction::ImageScript(image_id, filename.clone()));
            }
            let job = catalog_button_job(Some(icons::IMAGE), &name, raw_query, applies, is_dark);
            let hover_tooltip = if applies {
                if tooltip.is_empty() {
                    wb.image_script_preview_tooltip.clone()
                } else {
                    format!("{tooltip}\n{}", wb.image_script_preview_tooltip)
                }
            } else if tooltip.is_empty() {
                wb.not_auto_image.clone()
            } else {
                format!("{tooltip}\n{}", wb.not_auto_image)
            };
            let resp = ui
                .add_sized([ui.available_width(), 22.0], egui::Button::new(job))
                .on_hover_text(hover_tooltip);
            if resp.clicked() {
                *clicked_action = Some(CatalogAction::ImageScript(image_id, filename));
            }
        }
        ui.add_space(4.0);
        true
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "catalog section renderer shares query, terms, and action out-params"
    )]
    fn render_catalog_builtins(
        &self,
        ui: &mut egui::Ui,
        is_dark: bool,
        raw_query: &str,
        terms_lower: &[String],
        show_all: bool,
        clicked_action: &mut Option<CatalogAction>,
        first_match: &mut Option<CatalogAction>,
    ) -> bool {
        let mut shown_any = false;
        for category in WORKBENCH_CATEGORIES {
            let matching: Vec<(TextTransform, bool)> = TextTransform::ALL
                .iter()
                .copied()
                .filter(|t| t.category() == *category)
                .filter_map(|t| {
                    let applies = self.workbench.is_builtin_applicable(t);
                    if !show_all && !applies {
                        return None;
                    }
                    if !catalog_entry_matches(terms_lower, t.label(), category.label()) {
                        return None;
                    }
                    Some((t, applies))
                })
                .collect();

            if matching.is_empty() {
                continue;
            }
            shown_any = true;
            ui.label(
                egui::RichText::new(category.label())
                    .strong()
                    .size(11.0)
                    .color(crate::theme::text_secondary(is_dark)),
            );
            for (transform, applies) in matching {
                if first_match.is_none() {
                    *first_match = Some(CatalogAction::Builtin(transform));
                }
                let job = catalog_button_job(None, transform.label(), raw_query, applies, is_dark);
                let tooltip = Self::workbench_transform_tooltip(transform.tooltip(), applies);
                let resp = ui
                    .add_sized([ui.available_width(), 22.0], egui::Button::new(job))
                    .on_hover_text(tooltip);
                if resp.clicked() {
                    *clicked_action = Some(CatalogAction::Builtin(transform));
                }
            }
            ui.add_space(4.0);
        }
        shown_any
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "catalog section renderer shares query, terms, and action out-params"
    )]
    fn render_catalog_scripts(
        &self,
        ui: &mut egui::Ui,
        is_dark: bool,
        raw_query: &str,
        terms_lower: &[String],
        show_all: bool,
        clicked_action: &mut Option<CatalogAction>,
        first_match: &mut Option<CatalogAction>,
    ) -> bool {
        let matching_scripts: Vec<(usize, String, String, bool)> = self
            .script_registry
            .scripts()
            .iter()
            .enumerate()
            .filter(|(_, s)| s.target == ScriptTarget::Text)
            .filter_map(|(idx, s)| {
                let applies = self.workbench.is_script_applicable(&s.filename);
                if !show_all && !applies {
                    return None;
                }
                if !catalog_entry_matches(terms_lower, &s.name, "custom scripts rhai") {
                    return None;
                }
                Some((idx, s.name.clone(), s.tooltip.clone(), applies))
            })
            .collect();

        if matching_scripts.is_empty() {
            return false;
        }
        ui.label(
            egui::RichText::new(&crate::i18n::current().workbench.custom_scripts_heading)
                .strong()
                .size(11.0)
                .color(crate::theme::text_secondary(is_dark)),
        );
        for (idx, name, tooltip, applies) in matching_scripts {
            if first_match.is_none() {
                *first_match = Some(CatalogAction::TextScript(idx));
            }
            let job = catalog_button_job(Some(icons::CODE), &name, raw_query, applies, is_dark);
            let hover_tooltip = Self::workbench_transform_tooltip(&tooltip, applies);
            let resp = ui
                .add_sized([ui.available_width(), 22.0], egui::Button::new(job))
                .on_hover_text(hover_tooltip);
            if resp.clicked() {
                *clicked_action = Some(CatalogAction::TextScript(idx));
            }
        }
        true
    }

    fn render_workbench_find_toggle_button(
        &mut self,
        ui: &mut egui::Ui,
        is_dark: bool,
        can_find: bool,
    ) {
        let wb = &crate::i18n::current().workbench;
        let mod_name = crate::platform::PRIMARY_MODIFIER_NAME;
        let active = self.workbench.find.open && can_find;
        let label = icons::button_label_job(ui, icons::MAGNIFYING_GLASS, &wb.find_replace_btn);
        let mut btn = egui::Button::new(label).small();
        if active {
            btn = btn
                .fill(crate::theme::accent_color(is_dark).gamma_multiply(0.18))
                .stroke(egui::Stroke::new(1.0, crate::theme::accent_color(is_dark)));
        }
        let resp = ui
            .add_enabled(can_find, btn)
            .on_hover_text(crate::i18n::fmt1(&wb.find_replace_tooltip, mod_name));
        if resp.clicked() {
            if self.workbench.find.open {
                self.workbench.close_find_replace();
            } else {
                self.workbench.open_find_replace();
            }
        }
    }

    fn render_workbench_output_toolbar(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let has_uncommitted_edit = self.workbench.has_uncommitted_edit();
        let can_find = self.workbench.can_find_replace();
        let (line_count, char_count) = self.workbench.current_text_metrics();
        let wb = &crate::i18n::current().workbench;
        let metrics_text = crate::i18n::fmt2(&wb.metrics, line_count, char_count);

        if output_toolbar_fits_single_row(
            ui.available_width(),
            has_uncommitted_edit,
            metrics_text.len(),
        ) {
            ui.horizontal(|ui| {
                render_output_toolbar_title(ui, has_uncommitted_edit, is_dark);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(&metrics_text)
                            .monospace()
                            .size(10.5)
                            .color(crate::theme::text_secondary(is_dark)),
                    );
                    ui.checkbox(&mut self.workbench.monospace_output, &wb.mono);
                    ui.checkbox(&mut self.workbench.wrap_output, &wb.wrap);
                    self.render_workbench_find_toggle_button(ui, is_dark, can_find);
                });
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                render_output_toolbar_title(ui, has_uncommitted_edit, is_dark);
            });
            ui.horizontal_wrapped(|ui| {
                self.render_workbench_find_toggle_button(ui, is_dark, can_find);
                ui.checkbox(&mut self.workbench.wrap_output, &wb.wrap);
                ui.checkbox(&mut self.workbench.monospace_output, &wb.mono);
                ui.label(
                    egui::RichText::new(&metrics_text)
                        .monospace()
                        .size(10.5)
                        .color(crate::theme::text_secondary(is_dark)),
                );
            });
        }
    }

    fn render_special_char_menu(&mut self, ui: &mut egui::Ui, is_find: bool) {
        let wb = &crate::i18n::current().workbench;
        let menu_id = if is_find {
            "workbench_find_special_menu"
        } else {
            "workbench_replace_special_menu"
        };
        ui.push_id(menu_id, |ui| {
            ui.menu_button(&wb.find_special_btn, |ui| {
                ui.set_min_width(210.0);
                for &kind in SpecialCharKind::PICKER_ITEMS {
                    if ui.button(special_char_menu_label(kind)).clicked() {
                        self.workbench.insert_special_token(is_find, kind);
                        ui.close();
                    }
                }
            })
            .response
            .on_hover_text(&wb.find_special_tooltip);
        });
    }

    fn render_workbench_find_replace_bar(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let match_state: Result<usize, String> = match self.workbench.refresh_find_matches() {
            Ok(ranges) => Ok(ranges.len()),
            Err(err) => Err(err.to_string()),
        };
        let match_count = match_state.as_ref().copied().unwrap_or(0);
        let active_match = self.workbench.find.active_match;
        let detected: Vec<_> = self.workbench.detected_special_chars().to_vec();

        egui::Frame::new()
            .fill(crate::theme::panel_background(is_dark))
            .stroke(crate::theme::card_stroke(is_dark, false))
            .corner_radius(6)
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                let bar_width = ui.available_width();
                let compact = bar_width < COMPACT_FIND_BAR_WIDTH;
                let shared_input_width = (bar_width - 340.0).clamp(140.0, 260.0);

                self.render_find_row(
                    ui,
                    is_dark,
                    &match_state,
                    match_count,
                    active_match,
                    compact,
                    shared_input_width,
                );
                ui.add_space(4.0);
                self.render_replace_row(ui, match_count, compact, shared_input_width);
                if !detected.is_empty() {
                    ui.add_space(4.0);
                    self.render_detected_specials_row(ui, is_dark, &detected);
                }
            });
    }

    fn render_find_input(&mut self, ui: &mut egui::Ui, width: f32) {
        let wb = &crate::i18n::current().workbench;
        let find_resp = ui.add_sized(
            [width.max(80.0), 22.0],
            egui::TextEdit::singleline(&mut *self.workbench.find.find_query)
                .hint_text(&wb.find_placeholder),
        );
        if self.workbench.find.focus_find {
            find_resp.request_focus();
            self.workbench.find.focus_find = false;
        }
        if (find_resp.lost_focus() || find_resp.has_focus())
            && ui.input(|i| i.key_pressed(egui::Key::Enter))
        {
            if ui.input(|i| i.modifiers.shift) {
                self.workbench.find_prev_match();
            } else {
                self.workbench.find_next_match();
            }
            find_resp.request_focus();
        }
    }

    fn render_find_controls(
        &mut self,
        ui: &mut egui::Ui,
        is_dark: bool,
        match_state: &Result<usize, String>,
        match_count: usize,
        active_match: usize,
    ) {
        let wb = &crate::i18n::current().workbench;
        self.render_special_char_menu(ui, true);

        let case_btn = egui::Button::new(egui::RichText::new("Aa").monospace().size(11.0))
            .selected(self.workbench.find.match_case)
            .small();
        if ui
            .add(case_btn)
            .on_hover_text(&wb.find_match_case_tooltip)
            .clicked()
        {
            self.workbench.find.match_case = !self.workbench.find.match_case;
        }

        let esc_btn = egui::Button::new(egui::RichText::new(r"\n").monospace().size(11.0))
            .selected(self.workbench.find.interpret_escapes)
            .small();
        if ui
            .add(esc_btn)
            .on_hover_text(&wb.find_escapes_tooltip)
            .clicked()
        {
            self.workbench.find.interpret_escapes = !self.workbench.find.interpret_escapes;
        }

        match match_state {
            Ok(0) if !self.workbench.find.find_query.is_empty() => {
                ui.label(
                    egui::RichText::new(&wb.find_no_matches)
                        .size(11.0)
                        .color(crate::theme::text_secondary(is_dark)),
                );
            }
            Ok(0) => {}
            Ok(count) => {
                let counter = format!("{} / {}", (active_match + 1).min(*count), count);
                ui.label(
                    egui::RichText::new(counter)
                        .monospace()
                        .size(11.0)
                        .color(crate::theme::accent_color(is_dark)),
                );
            }
            Err(err) => {
                ui.label(
                    egui::RichText::new(format!("{} {err}", icons::WARNING))
                        .size(11.0)
                        .color(crate::theme::error_color(is_dark)),
                );
            }
        }

        ui.add_enabled_ui(match_count > 0, |ui| {
            if ui
                .small_button("▲")
                .on_hover_text(&wb.find_prev_tooltip)
                .clicked()
            {
                self.workbench.find_prev_match();
            }
            if ui
                .small_button("▼")
                .on_hover_text(&wb.find_next_tooltip)
                .clicked()
            {
                self.workbench.find_next_match();
            }
        });
    }

    fn render_find_close_button(&mut self, ui: &mut egui::Ui) {
        let wb = &crate::i18n::current().workbench;
        if ui
            .add(egui::Button::new(icons::button_icon(icons::X)).small())
            .on_hover_text(&wb.find_close_tooltip)
            .clicked()
        {
            self.workbench.close_find_replace();
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "find row coordinates match state, active match, and responsive width"
    )]
    fn render_find_row(
        &mut self,
        ui: &mut egui::Ui,
        is_dark: bool,
        match_state: &Result<usize, String>,
        match_count: usize,
        active_match: usize,
        compact: bool,
        shared_input_width: f32,
    ) {
        // Keep the Close (×) button pinned at the top-right corner at every window width
        // so resizing never drops it beneath the inputs.
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.render_find_close_button(ui);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    if compact {
                        let input_width = ui.available_width();
                        self.render_find_input(ui, input_width);
                    } else {
                        self.render_find_input(ui, shared_input_width);
                        self.render_find_controls(
                            ui,
                            is_dark,
                            match_state,
                            match_count,
                            active_match,
                        );
                    }
                });
            });
        });

        if compact {
            ui.add_space(3.0);
            ui.horizontal_wrapped(|ui| {
                self.render_find_controls(ui, is_dark, match_state, match_count, active_match);
            });
        }
    }

    fn render_replace_input(&mut self, ui: &mut egui::Ui, match_count: usize, width: f32) {
        let wb = &crate::i18n::current().workbench;
        let replace_resp = ui.add_sized(
            [width.max(80.0), 22.0],
            egui::TextEdit::singleline(&mut *self.workbench.find.replace_with)
                .hint_text(&wb.replace_placeholder),
        );
        if replace_resp.changed() {
            self.workbench.find.replace_auto_suggested = false;
        }
        if (replace_resp.lost_focus() || replace_resp.has_focus())
            && match_count > 0
            && ui.input(|i| i.key_pressed(egui::Key::Enter))
        {
            let _ = self.workbench.replace_current_match();
            replace_resp.request_focus();
        }
    }

    fn render_replace_controls(&mut self, ui: &mut egui::Ui, match_count: usize) {
        let wb = &crate::i18n::current().workbench;
        self.render_special_char_menu(ui, false);

        if ui
            .small_button("⇅")
            .on_hover_text(&wb.find_swap_tooltip)
            .clicked()
        {
            self.workbench.swap_find_and_replace();
        }

        ui.add_enabled_ui(match_count > 0, |ui| {
            if ui.small_button(&wb.replace_one_btn).clicked() {
                let _ = self.workbench.replace_current_match();
            }
            if ui.small_button(&wb.replace_all_btn).clicked() {
                let _ = self.workbench.replace_all_matches();
            }
        });
    }

    fn render_replace_row(
        &mut self,
        ui: &mut egui::Ui,
        match_count: usize,
        compact: bool,
        shared_input_width: f32,
    ) {
        if compact {
            let input_width = ui.available_width();
            self.render_replace_input(ui, match_count, input_width);
            ui.add_space(3.0);
            ui.horizontal_wrapped(|ui| {
                self.render_replace_controls(ui, match_count);
            });
        } else {
            ui.horizontal(|ui| {
                self.render_replace_input(ui, match_count, shared_input_width);
                self.render_replace_controls(ui, match_count);
            });
        }
    }

    fn render_detected_specials_row(
        &mut self,
        ui: &mut egui::Ui,
        is_dark: bool,
        detected: &[super::workbench_find::DetectedSpecialChar],
    ) {
        let wb = &crate::i18n::current().workbench;
        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new(&wb.find_detected_label)
                    .size(10.5)
                    .color(crate::theme::text_secondary(is_dark)),
            );
            for item in detected {
                let chip_text = format!(
                    "{} {} ×{}",
                    item.kind.symbol(),
                    item.kind.short_label(),
                    item.count
                );
                let selected = self.workbench.find.interpret_escapes
                    && self.workbench.find.find_query.as_str() == item.kind.token();
                let btn = egui::Button::new(egui::RichText::new(chip_text).monospace().size(10.5))
                    .selected(selected)
                    .small();
                let tooltip = crate::i18n::fmt1(
                    &wb.find_detected_chip_tooltip,
                    special_char_menu_label(item.kind),
                );
                if ui.add(btn).on_hover_text(tooltip).clicked() {
                    self.workbench.apply_detected_special_char(item.kind);
                }
            }
        });
    }

    fn render_workbench_output(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, is_dark: bool) {
        let frame = crate::theme::card_frame(is_dark)
            .corner_radius(8)
            .inner_margin(egui::Margin::same(8));

        frame.show(ui, |ui| {
            if self.workbench.is_image_stage() {
                self.render_workbench_ocr_stage(ui, ctx, is_dark);
            } else {
                self.render_workbench_output_toolbar(ui, is_dark);
                ui.add_space(6.0);

                if self.workbench.is_secret && !self.workbench.reveal_secret {
                    Self::render_workbench_secret_mask(ui, is_dark);
                } else {
                    self.render_workbench_output_editor(ui, is_dark);
                }
            }

            ui.add_space(6.0);
            self.render_workbench_status_bar(ui, is_dark);
        });
    }

    fn editor_font_id(ui: &egui::Ui, monospace_output: bool) -> egui::FontId {
        if monospace_output {
            ui.style()
                .text_styles
                .get(&egui::TextStyle::Monospace)
                .cloned()
                .unwrap_or_else(|| egui::FontId::monospace(12.0))
        } else {
            ui.style()
                .text_styles
                .get(&egui::TextStyle::Body)
                .cloned()
                .unwrap_or_else(|| egui::FontId::proportional(12.0))
        }
    }

    fn render_workbench_output_editor(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        if self.workbench.find.open {
            self.render_workbench_find_replace_bar(ui, is_dark);
            ui.add_space(6.0);
        }

        let wrap_output = self.workbench.wrap_output;
        let monospace_output = self.workbench.monospace_output;
        let highlight_ranges: Vec<Range<usize>> = if self.workbench.find.open {
            self.workbench
                .refresh_find_matches()
                .map(<[Range<usize>]>::to_vec)
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let active_match = self.workbench.find.active_match;

        let scroll_max_h = (ui.available_height() - 28.0).max(120.0);
        let resp = egui::ScrollArea::both()
            .id_salt("workbench_output_scroll")
            .max_height(scroll_max_h)
            .show(ui, |ui| {
                let base = egui::TextEdit::multiline(self.workbench.editor_buffer_mut())
                    .desired_rows(12)
                    .desired_width(f32::INFINITY)
                    .clip_text(!wrap_output);
                let edit = if monospace_output {
                    base.code_editor()
                } else {
                    base
                };
                if highlight_ranges.is_empty() {
                    return ui.add(edit);
                }
                let mut layouter =
                    |ui: &egui::Ui, string: &dyn egui::TextBuffer, wrap_width: f32| {
                        let font_id = Self::editor_font_id(ui, monospace_output);
                        let effective_wrap = if wrap_output {
                            wrap_width
                        } else {
                            f32::INFINITY
                        };
                        let job = build_highlighted_editor_job(
                            string.as_str(),
                            &highlight_ranges,
                            active_match,
                            font_id,
                            effective_wrap,
                            is_dark,
                        );
                        ui.fonts_mut(|f| f.layout_job(job))
                    };
                ui.add(edit.layouter(&mut layouter))
            })
            .inner;
        if resp.changed() {
            self.workbench.sync_draft_from_editor();
        }
        if resp.lost_focus() {
            self.workbench.commit_draft();
        }
    }

    fn render_workbench_secret_mask(ui: &mut egui::Ui, is_dark: bool) {
        let wb = &crate::i18n::current().workbench;
        egui::Frame::new()
            .fill(crate::theme::panel_background(is_dark))
            .stroke(egui::Stroke::new(
                1.0,
                crate::theme::warning_color(is_dark).gamma_multiply(0.45),
            ))
            .corner_radius(6)
            .inner_margin(egui::Margin::same(16))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new(format!("{} {}", icons::LOCK, wb.secret_masked_title))
                            .strong()
                            .color(crate::theme::warning_color(is_dark)),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(&wb.secret_masked_desc)
                            .size(11.0)
                            .color(crate::theme::text_secondary(is_dark)),
                    );
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new("••••••••••••••••••••••••••••••••")
                            .monospace()
                            .color(crate::theme::text_secondary(is_dark)),
                    );
                });
            });
    }

    pub(super) fn render_workbench_ocr_stage(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        is_dark: bool,
    ) {
        let WorkbenchSource::ImageOcr { id, .. } = self.workbench.source else {
            return;
        };
        let is_running = matches!(self.workbench.status, WorkbenchStatus::OcrRunning);
        let wb = &crate::i18n::current().workbench;

        ui.horizontal_wrapped(|ui| {
            if !crate::platform::supports_image_ocr() {
                ui.label(
                    egui::RichText::new(format!("{} {}", icons::WARNING, wb.ocr_unavailable))
                        .size(11.0)
                        .color(crate::theme::warning_color(is_dark)),
                );
            } else if is_running {
                ui.label(
                    egui::RichText::new(format!(
                        "{} {}",
                        icons::ARROWS_CLOCKWISE,
                        wb.ocr_extracting
                    ))
                    .size(11.0)
                    .color(crate::theme::accent_color(is_dark)),
                );
            } else if ui
                .button(icons::button_label_job(
                    ui,
                    icons::FILE_TEXT,
                    &wb.ocr_extract_button,
                ))
                .clicked()
            {
                self.workbench.status = WorkbenchStatus::OcrRunning;
                self.start_image_ocr_to(
                    id,
                    OcrDestination::Workbench {
                        session_id: self.workbench.session_id,
                    },
                    ctx,
                );
            }
        });

        let mut clear_staged = false;
        if let Some(staged) = self.workbench.staged_image.as_mut() {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let badge = crate::i18n::fmt3(
                    &wb.image_preview_transformed,
                    &staged.script_name,
                    staged.width,
                    staged.height,
                );
                ui.label(
                    egui::RichText::new(badge)
                        .size(11.0)
                        .strong()
                        .color(crate::theme::accent_color(is_dark)),
                );
                if ui
                    .selectable_label(!staged.show_original, &wb.image_preview_show_transformed)
                    .clicked()
                {
                    staged.show_original = false;
                }
                if ui
                    .selectable_label(staged.show_original, &wb.image_preview_show_original)
                    .clicked()
                {
                    staged.show_original = true;
                }
                if ui.small_button(&wb.image_preview_clear).clicked() {
                    clear_staged = true;
                }
            });
        }
        if clear_staged {
            self.workbench.clear_staged_image();
        }

        ui.add_space(6.0);
        self.render_workbench_image_canvas(ui, ctx, id, is_dark);
    }

    fn render_workbench_image_canvas(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        id: i64,
        is_dark: bool,
    ) {
        // Reserve space for the Frame's vertical margin (16 px), spacing (6 px),
        // and up to 2 wrapped lines in `render_workbench_status_bar` (~36 px).
        let preview_h = (ui.available_height() - 58.0).max(80.0);
        let staged_tex = self
            .workbench
            .staged_image
            .as_ref()
            .filter(|s| !s.show_original)
            .and_then(|s| s.texture.clone());

        let frame_fill = crate::theme::preview_stage_fill(is_dark);
        egui::Frame::new()
            .fill(frame_fill)
            .stroke(crate::theme::card_stroke(is_dark, false))
            .corner_radius(6)
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.set_min_height(preview_h);
                ui.set_max_height(preview_h);
                let avail = ui.available_size();
                let source_tex = if staged_tex.is_none() {
                    self.texture_cache.get_or_load(id, &self.db, ctx).cloned()
                } else {
                    None
                };
                if let Some(tex) = staged_tex.or(source_tex) {
                    let natural = tex.resolution_vec2();
                    let max_w = avail.x.max(64.0);
                    let max_h = avail.y.max(64.0);
                    let scale = (max_w / natural.x.max(1.0))
                        .min(max_h / natural.y.max(1.0))
                        .min(1.0);
                    let display_size = natural * scale;
                    ui.centered_and_justified(|ui| {
                        ui.add(egui::Image::new((tex.id(), display_size)).corner_radius(4.0));
                    });
                } else {
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            egui::RichText::new(
                                &crate::i18n::current().workbench.image_preview_unavailable,
                            )
                            .size(11.5)
                            .color(crate::theme::text_secondary(is_dark)),
                        );
                    });
                }
            });
    }

    fn render_workbench_status_bar(&self, ui: &mut egui::Ui, is_dark: bool) {
        let wb = &crate::i18n::current().workbench;
        let (text, color) = match &self.workbench.status {
            WorkbenchStatus::Idle => (
                wb.status_ready.clone(),
                crate::theme::text_secondary(is_dark),
            ),
            WorkbenchStatus::OcrRunning => (
                format!("{} {}", icons::ARROWS_CLOCKWISE, wb.status_ocr_running),
                crate::theme::accent_color(is_dark),
            ),
            WorkbenchStatus::Info(msg) => (msg.clone(), crate::theme::text_secondary(is_dark)),
            WorkbenchStatus::Error(err) => (
                format!("{} {err}", icons::WARNING),
                crate::theme::error_color(is_dark),
            ),
        };
        ui.label(egui::RichText::new(text).size(11.0).color(color));
    }

    fn render_workbench_steps(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let frame = crate::theme::card_frame(is_dark)
            .corner_radius(8)
            .inner_margin(egui::Margin::same(8));

        let mut jump_target: Option<usize> = None;
        let wb = &crate::i18n::current().workbench;
        let cursor = self.workbench.cursor;

        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(&wb.steps_title)
                        .strong()
                        .size(12.0)
                        .color(crate::theme::text_primary(is_dark)),
                );
                let step_count = self.workbench.steps.len();
                let steps_text = if step_count == 1 {
                    crate::i18n::fmt1(&wb.steps_summary_one, cursor)
                } else {
                    crate::i18n::fmt2(&wb.steps_summary_other, step_count, cursor)
                };
                ui.label(
                    egui::RichText::new(steps_text)
                        .monospace()
                        .size(10.5)
                        .color(crate::theme::text_secondary(is_dark)),
                );
            });
            ui.add_space(4.0);

            egui::ScrollArea::vertical()
                .id_salt("workbench_steps_scroll")
                .max_height(110.0)
                .show(ui, |ui| {
                    for (idx, step) in self.workbench.steps.iter().enumerate() {
                        render_workbench_step_row(ui, idx, step, cursor, is_dark, &mut jump_target);
                    }
                });
        });

        if let Some(idx) = jump_target {
            self.workbench.jump_to(ui.ctx(), idx);
        }
    }

    fn finalize_workbench_copy(&mut self, ctx: &egui::Context, close_after: bool) {
        if self.workbench.is_image_stage() {
            let Some(staged) = self.workbench.staged_image.clone() else {
                return;
            };
            let copied = self.copy_rgba_to_clipboard(
                staged.width,
                staged.height,
                &staged.rgba,
                &staged.toast_success,
                close_after,
                ctx,
            );
            if copied && close_after {
                self.active_view = ActiveView::History;
            }
            return;
        }
        self.workbench.commit_draft();
        let text = zeroize::Zeroizing::new(self.workbench.current_text().to_string());
        if text.is_empty() {
            return;
        }
        let is_secret = self.workbench.is_secret;
        let wb = &crate::i18n::current().workbench;
        let toast = if is_secret {
            if self.settings.auto_clear_secret_secs > 0 {
                format!(
                    "{} {}",
                    icons::LOCK,
                    crate::i18n::fmt1(
                        &wb.toast_copied_secret_autoclear,
                        self.settings.auto_clear_secret_secs
                    )
                )
            } else {
                format!("{} {}", icons::LOCK, wb.toast_copied_secret)
            }
        } else {
            format!("{} {}", icons::CHECK, wb.toast_copied_output)
        };

        let copied =
            self.copy_transformed_to_clipboard(text.as_str(), &toast, is_secret, close_after, ctx);
        if copied && close_after {
            self.active_view = ActiveView::History;
        }
    }

    pub(super) fn save_workbench_as_new_entry(&mut self) {
        if self.workbench.is_image_stage() {
            let Some(staged) = self.workbench.staged_image.clone() else {
                return;
            };
            let png_bytes =
                match crate::media::rgba_to_png(staged.width, staged.height, &staged.rgba) {
                    Ok(bytes) => bytes,
                    Err(err) => {
                        self.show_warning_toast(&format!("{} {err}", icons::WARNING));
                        return;
                    }
                };
            let (Ok(w_u32), Ok(h_u32)) =
                (u32::try_from(staged.width), u32::try_from(staged.height))
            else {
                return;
            };
            match self
                .db
                .insert_image_source_outcome(w_u32, h_u32, &png_bytes, None)
            {
                Ok(outcome) => {
                    self.refresh_items();
                    let wb = &crate::i18n::current().workbench;
                    match outcome {
                        crate::db::InsertOutcome::AlreadyMostRecent => {
                            let msg =
                                format!("{} {}", icons::WARNING, wb.already_most_recent_entry);
                            self.show_warning_toast(&msg);
                        }
                        crate::db::InsertOutcome::Promoted(_) => {
                            let msg =
                                format!("{} {}", icons::CHECK, wb.already_in_history_moved_top);
                            self.show_toast(&msg);
                        }
                        crate::db::InsertOutcome::Inserted(_) => {
                            let msg = format!("{} {}", icons::CHECK, wb.saved_image_entry);
                            self.show_toast(&msg);
                        }
                    }
                }
                Err(err) => {
                    self.report_db_write_failure("save workbench image", &err);
                }
            }
            return;
        }
        self.workbench.commit_draft();
        let text = zeroize::Zeroizing::new(self.workbench.current_text().to_string());
        if text.is_empty() {
            return;
        }
        let res = if self.workbench.is_secret {
            self.db.insert_secret_outcome(text.as_str())
        } else {
            self.db.insert_with_excel_outcome(text.as_str(), false)
        };
        match res {
            Ok(outcome) => {
                self.refresh_items();
                let wb = &crate::i18n::current().workbench;
                match outcome {
                    crate::db::InsertOutcome::AlreadyMostRecent => {
                        let msg = format!("{} {}", icons::WARNING, wb.already_most_recent_entry);
                        self.show_warning_toast(&msg);
                    }
                    crate::db::InsertOutcome::Promoted(_) => {
                        let msg = format!("{} {}", icons::CHECK, wb.already_in_history_moved_top);
                        self.show_toast(&msg);
                    }
                    crate::db::InsertOutcome::Inserted(_) => {
                        let msg = if self.workbench.is_secret {
                            format!("{} {}", icons::LOCK, wb.saved_secret)
                        } else {
                            format!("{} {}", icons::CHECK, wb.saved_entry)
                        };
                        self.show_toast(&msg);
                    }
                }
            }
            Err(err) => {
                self.report_db_write_failure("save workbench entry", &err);
            }
        }
    }
}

fn render_workbench_step_row(
    ui: &mut egui::Ui,
    idx: usize,
    step: &super::workbench::WorkbenchStep,
    cursor: usize,
    is_dark: bool,
    jump_target: &mut Option<usize>,
) {
    let is_current = idx == cursor;
    let is_redo_tail = idx > cursor;
    ui.horizontal(|ui| {
        let bullet = if is_current { "●" } else { "○" };
        let text_color = if is_current {
            crate::theme::accent_color(is_dark)
        } else if is_redo_tail {
            crate::theme::text_secondary(is_dark).gamma_multiply(0.6)
        } else {
            crate::theme::text_primary(is_dark)
        };
        ui.label(
            egui::RichText::new(format!("{bullet} {idx}"))
                .monospace()
                .size(11.0)
                .color(text_color),
        );
        ui.label(
            egui::RichText::new(format!("{} {}", step.origin.icon(), step.label))
                .strong()
                .size(11.5)
                .color(text_color),
        );
        if let Some(summary) = &step.summary {
            ui.label(
                egui::RichText::new(format!("— {summary}"))
                    .size(11.0)
                    .color(crate::theme::text_secondary(is_dark)),
            );
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let wb = &crate::i18n::current().workbench;
            if is_current {
                ui.label(
                    egui::RichText::new(&wb.step_current)
                        .size(10.5)
                        .color(crate::theme::accent_color(is_dark)),
                );
            } else if ui.small_button(&wb.step_go).clicked() {
                *jump_target = Some(idx);
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_workbench_image_transform_tooltip_variants() {
        let wb = &crate::i18n::current().workbench;
        let copy_uri = ImageTransform::CopyBase64DataUri;
        let grayscale = ImageTransform::Grayscale;

        assert_eq!(
            ClipboardApp::workbench_image_transform_tooltip(copy_uri, true),
            copy_uri.tooltip()
        );
        assert_eq!(
            ClipboardApp::workbench_image_transform_tooltip(copy_uri, false),
            format!("{}\n{}", copy_uri.tooltip(), wb.not_auto_image)
        );
        assert_eq!(
            ClipboardApp::workbench_image_transform_tooltip(grayscale, true),
            format!(
                "{}\n{}",
                grayscale.tooltip(),
                wb.image_script_preview_tooltip
            )
        );
        assert_eq!(
            ClipboardApp::workbench_image_transform_tooltip(grayscale, false),
            format!("{}\n{}", grayscale.tooltip(), wb.not_auto_image)
        );
    }

    #[test]
    fn test_output_toolbar_fits_single_row_respects_uncommitted_badge() {
        let metrics_len = "12 lines · 340 chars".len();
        // Narrow pane with uncommitted edit must wrap to two rows so Wrap/Mono never overlap it.
        assert!(!output_toolbar_fits_single_row(380.0, true, metrics_len));
        // Wide pane fits comfortably on one row.
        assert!(output_toolbar_fits_single_row(600.0, true, metrics_len));
        // Without the uncommitted badge, less width is required.
        assert!(output_toolbar_fits_single_row(450.0, false, metrics_len));
    }

    #[test]
    fn test_output_toolbar_uncommitted_edit_never_overlaps_wrap_or_mono() {
        for width in [260.0_f32, 340.0, 420.0, 520.0, 640.0] {
            let ctx = egui::Context::default();
            let mut raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 200.0),
                )),
                ..Default::default()
            };
            let mut badge_rect = egui::Rect::NOTHING;
            let mut wrap_rect = egui::Rect::NOTHING;
            let mut mono_rect = egui::Rect::NOTHING;
            let mut wrap_output = true;
            let mut monospace_output = false;
            let metrics_text = "12 lines · 340 chars";

            let mut output = ctx.run_ui(raw.take(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    if output_toolbar_fits_single_row(
                        ui.available_width(),
                        true,
                        metrics_text.len(),
                    ) {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Output Buffer").strong().size(12.0));
                            badge_rect = ui
                                .label(egui::RichText::new("• Uncommitted edit").size(11.0))
                                .rect;
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(metrics_text).monospace().size(10.5),
                                    );
                                    mono_rect = ui.checkbox(&mut monospace_output, "Mono").rect;
                                    wrap_rect = ui.checkbox(&mut wrap_output, "Wrap").rect;
                                },
                            );
                        });
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(egui::RichText::new("Output Buffer").strong().size(12.0));
                            badge_rect = ui
                                .label(egui::RichText::new("• Uncommitted edit").size(11.0))
                                .rect;
                        });
                        ui.horizontal_wrapped(|ui| {
                            wrap_rect = ui.checkbox(&mut wrap_output, "Wrap").rect;
                            mono_rect = ui.checkbox(&mut monospace_output, "Mono").rect;
                            ui.label(egui::RichText::new(metrics_text).monospace().size(10.5));
                        });
                    }
                });
            });
            output.textures_delta.clear();

            assert!(
                !badge_rect.intersects(wrap_rect),
                "Uncommitted edit ({badge_rect:?}) overlapped Wrap ({wrap_rect:?}) at width {width}"
            );
            assert!(
                !badge_rect.intersects(mono_rect),
                "Uncommitted edit ({badge_rect:?}) overlapped Mono ({mono_rect:?}) at width {width}"
            );
        }
    }

    #[test]
    fn test_find_replace_close_button_stays_pinned_top_right_at_narrow_widths() {
        fn collect(clipped: &[egui::epaint::ClippedShape], out: &mut Vec<(String, egui::Rect)>) {
            for cs in clipped {
                match &cs.shape {
                    egui::Shape::Text(t) => {
                        out.push((t.galley.text().to_owned(), t.visual_bounding_rect()));
                    }
                    egui::Shape::Vec(v) => {
                        for s in v {
                            if let egui::Shape::Text(t) = s {
                                out.push((t.galley.text().to_owned(), t.visual_bounding_rect()));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        let (mut app, _notify_tx, _dir) = crate::app::tests::test_app_with_channels();
        let item = crate::db::ClipboardItem {
            id: 1,
            ..crate::test_support::text_item("alpha beta alpha")
        };
        app.workbench.load_item(&item, false);
        app.workbench.open_find_replace();
        *app.workbench.find.find_query = "alpha".to_string();

        for width in [340.0_f32, 420.0, 620.0] {
            let ctx = egui::Context::default();
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 300.0),
                )),
                ..Default::default()
            };
            let mut output = ctx.run_ui(raw, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    app.render_workbench_find_replace_bar(ui, false);
                });
            });
            output.textures_delta.clear();

            let mut shapes = Vec::new();
            collect(&output.shapes, &mut shapes);

            let close_rect = shapes
                .iter()
                .find(|(text, _)| text.contains(crate::icons::X))
                .map(|(_, r)| *r)
                .expect("Expected Close (×) button in Find/Replace bar");
            let swap_rect = shapes
                .iter()
                .find(|(text, _)| text.contains('⇅'))
                .map(|(_, r)| *r)
                .expect("Expected Swap (⇅) button in Replace row");

            assert!(
                close_rect.max.y <= swap_rect.min.y,
                "Close button ({close_rect:?}) must stay on top row above Replace controls ({swap_rect:?}) at width {width}"
            );
            assert!(
                close_rect.min.x > width * 0.65 && close_rect.max.x <= width + 0.5,
                "Close button ({close_rect:?}) must stay pinned on the right edge at width {width}"
            );
        }
    }

    #[test]
    fn test_find_replace_breakpoint_edges_fit_at_min_default_and_max_zoom() {
        fn collect(clipped: &[egui::epaint::ClippedShape], out: &mut Vec<(String, egui::Rect)>) {
            for cs in clipped {
                match &cs.shape {
                    egui::Shape::Text(t) => {
                        out.push((t.galley.text().to_owned(), t.visual_bounding_rect()));
                    }
                    egui::Shape::Vec(v) => {
                        for shape in v {
                            if let egui::Shape::Text(t) = shape {
                                out.push((t.galley.text().to_owned(), t.visual_bounding_rect()));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        let (mut app, _notify_tx, _dir) = crate::app::tests::test_app_with_channels();
        let item = crate::db::ClipboardItem {
            id: 1,
            ..crate::test_support::text_item("alpha beta alpha")
        };
        app.workbench.load_item(&item, false);
        app.workbench.open_find_replace();
        *app.workbench.find.find_query = "alpha".to_string();

        for zoom_percent in [
            crate::settings::MIN_UI_ZOOM_PERCENT,
            crate::settings::DEFAULT_UI_ZOOM_PERCENT,
            crate::settings::MAX_UI_ZOOM_PERCENT,
        ] {
            let zoom_factor = f32::from(zoom_percent) / 100.0;
            let ctx = egui::Context::default();
            ctx.set_zoom_factor(zoom_factor);

            for (inner_width, delta) in [
                (COMPACT_FIND_BAR_WIDTH - 1.0, -1.0),
                (COMPACT_FIND_BAR_WIDTH, 0.0),
                (COMPACT_FIND_BAR_WIDTH + 1.0, 1.0),
            ] {
                // The find bar's frame has 8pt horizontal margins on each side.
                let viewport_width = (inner_width + 16.0) * zoom_factor;
                let raw = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(viewport_width, 320.0 * zoom_factor),
                    )),
                    ..Default::default()
                };
                let mut output = ctx.run_ui(raw, |ui| {
                    app.render_workbench_find_replace_bar(ui, false);
                });
                let mut shapes = Vec::new();
                collect(&output.shapes, &mut shapes);
                let content_rect = ctx.content_rect();
                output.textures_delta.clear();

                let close_rect = shapes
                    .iter()
                    .find(|(text, _)| text.contains(crate::icons::X))
                    .map(|(_, rect)| *rect)
                    .expect("Find/Replace close control should remain visible");
                let swap_rect = shapes
                    .iter()
                    .find(|(text, _)| text.contains('⇅'))
                    .map(|(_, rect)| *rect)
                    .expect("Find/Replace swap control should remain visible");

                assert!(
                    close_rect.max.y <= swap_rect.min.y,
                    "Close must stay above Replace controls at inner width {inner_width}, zoom {zoom_percent}%: close={close_rect:?}, swap={swap_rect:?}"
                );
                assert!(
                    close_rect.max.x <= content_rect.max.x + 0.5
                        && close_rect.min.x >= content_rect.min.x - 0.5
                        && swap_rect.max.x <= content_rect.max.x + 0.5
                        && swap_rect.min.x >= content_rect.min.x - 0.5,
                    "Find/Replace controls overflowed at inner width {inner_width} ({delta:+}), viewport {viewport_width}, content rect {content_rect:?}, zoom {zoom_percent}%: close={close_rect:?}, swap={swap_rect:?}"
                );
            }
        }
    }
}
