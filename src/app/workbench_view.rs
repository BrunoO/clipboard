//! Transform Workbench UI panel renderer (`ActiveView::Workbench`).

use super::workbench::{OcrDestination, WorkbenchSource, WorkbenchState, WorkbenchStatus};
use super::{ActiveView, ClipboardApp};
use crate::icons;
use crate::script::ScriptTarget;
use crate::transform::{TextTransform, TransformCategory};
use eframe::egui;

const WORKBENCH_CATEGORIES: &[TransformCategory] = &[
    TransformCategory::AiPrompt,
    TransformCategory::Cleanup,
    TransformCategory::Developer,
    TransformCategory::Excel,
    TransformCategory::Lines,
    TransformCategory::Case,
    TransformCategory::Url,
];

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
            self.workbench.undo();
        } else if redo {
            self.workbench.redo();
        }
    }

    fn render_workbench_header(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, is_dark: bool) {
        ui.horizontal_wrapped(|ui| {
            Self::render_workbench_back_and_title(ui, is_dark, &mut self.active_view);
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
        let can_finalize =
            !self.workbench.is_ocr_pending() && !self.workbench.current_text().is_empty();
        self.render_workbench_finalize_controls(ui, ctx, is_dark, can_finalize);
        ui.add_space(4.0);
        self.render_workbench_reset_controls(ui, is_dark);
        self.render_workbench_undo_redo_controls(ui);
    }

    fn render_workbench_back_and_title(
        ui: &mut egui::Ui,
        is_dark: bool,
        active_view: &mut ActiveView,
    ) {
        if ui
            .small_button(format!("{} Back", icons::ARROW_LEFT))
            .on_hover_text("Return to History (Esc)")
            .clicked()
        {
            *active_view = ActiveView::History;
        }

        ui.add_space(4.0);
        ui.label(
            egui::RichText::new("Transform Workbench")
                .strong()
                .size(14.0)
                .color(crate::theme::text_primary(is_dark)),
        );
    }

    fn render_workbench_finalize_controls(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        is_dark: bool,
        can_finalize: bool,
    ) {
        ui.add_enabled_ui(can_finalize, |ui| {
            ui.menu_button("▾", |ui| {
                if ui
                    .button(format!("{} Copy (stay open)", icons::COPY))
                    .clicked()
                {
                    ui.close();
                    self.finalize_workbench_copy(ctx, false);
                }
                if ui
                    .button(format!("{} Copy & Close", icons::CHECK))
                    .clicked()
                {
                    ui.close();
                    self.finalize_workbench_copy(ctx, true);
                }
                ui.separator();
                if ui
                    .button(format!("{} Save as new entry", icons::DATABASE))
                    .clicked()
                {
                    ui.close();
                    self.save_workbench_as_new_entry();
                }
            });

            let accent = crate::theme::accent_color(is_dark);
            let copy_btn = egui::Button::new(
                egui::RichText::new(format!("{} Copy", icons::COPY))
                    .size(11.5)
                    .color(egui::Color32::WHITE),
            )
            .fill(accent);
            if ui
                .add(copy_btn)
                .on_hover_text("Copy current buffer and keep Workbench open")
                .clicked()
            {
                self.finalize_workbench_copy(ctx, false);
            }
        });
    }

    fn render_workbench_reset_controls(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        if self.workbench.confirm_reset {
            if ui
                .small_button(
                    egui::RichText::new("Confirm Reset").color(crate::theme::error_color(is_dark)),
                )
                .clicked()
            {
                self.workbench.reset_to_source();
            }
            if ui.small_button("Cancel").clicked() {
                self.workbench.confirm_reset = false;
            }
        } else if ui
            .add_enabled(
                self.workbench.can_reset(),
                egui::Button::new("Reset").small(),
            )
            .on_hover_text("Discard all steps and return to step 0")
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
        if ui
            .add_enabled(self.workbench.can_redo(), egui::Button::new("Redo").small())
            .on_hover_text("Redo step (Cmd/Ctrl+Shift+Z)")
            .clicked()
        {
            self.workbench.redo();
        }
    }

    fn render_undo_button(&mut self, ui: &mut egui::Ui) {
        if ui
            .add_enabled(self.workbench.can_undo(), egui::Button::new("Undo").small())
            .on_hover_text("Undo step (Cmd/Ctrl+Z)")
            .clicked()
        {
            self.workbench.undo();
        }
    }
    fn render_workbench_source_bar(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let frame = egui::Frame::new()
            .fill(crate::theme::card_fill(is_dark, false))
            .stroke(crate::theme::card_stroke(is_dark, false))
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
        ui.label(
            egui::RichText::new("Source:")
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
                egui::RichText::new(format!("{} Secret · Concealed copy", icons::LOCK))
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
        if self.workbench.is_secret {
            let (icon, label) = if self.workbench.reveal_secret {
                (icons::EYE_SLASH, "Hide")
            } else {
                (icons::EYE, "Reveal")
            };
            if ui.small_button(format!("{icon} {label}")).clicked() {
                self.workbench.toggle_reveal_secret();
            }
        }

        if let Some(item_id) = self.workbench.source.item_id() {
            self.render_workbench_reload_button(ui, item_id);
        }

        if ui
            .small_button("New empty")
            .on_hover_text("Start with an empty ad-hoc buffer")
            .clicked()
        {
            self.workbench.load_empty(false);
        }
    }

    fn render_workbench_reload_button(&mut self, ui: &mut egui::Ui, item_id: i64) {
        if !ui
            .small_button(format!("{} Reload original", icons::ARROWS_CLOCKWISE))
            .on_hover_text("Reload the original snapshot from history")
            .clicked()
        {
            return;
        }

        if let Some(item) = self.items.iter().find(|item| item.id == item_id).cloned() {
            self.workbench.load_item(&item, false);
            self.show_toast(&format!("{} Reloaded original snapshot.", icons::CHECK));
        } else {
            self.workbench.status = WorkbenchStatus::Error(
                "Original history entry is no longer available.".to_string(),
            );
        }
    }

    fn render_workbench_catalog(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        self.workbench.refresh_applicability(&self.script_registry);

        let frame = egui::Frame::new()
            .fill(crate::theme::card_fill(is_dark, false))
            .stroke(crate::theme::card_stroke(is_dark, false))
            .corner_radius(8)
            .inner_margin(egui::Margin::same(8));

        frame.show(ui, |ui| {
            let search_resp = ui.add(
                egui::TextEdit::singleline(&mut self.workbench.search_query)
                    .hint_text("Filter transforms & scripts...")
                    .desired_width(f32::INFINITY),
            );
            if self.workbench.focus_search {
                search_resp.request_focus();
                self.workbench.focus_search = false;
            }

            ui.add_space(4.0);
            ui.checkbox(&mut self.workbench.show_all_transforms, "Show all transforms");
            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);

            let query = self.workbench.search_query.trim().to_lowercase();
            let show_all = self.workbench.show_all_transforms;
            let mut clicked_builtin: Option<TextTransform> = None;
            let mut clicked_script_idx: Option<usize> = None;
            let mut clicked_image_script_filename: Option<(i64, String)> = None;

            let scroll_max_h = ui.available_height().max(120.0);
            egui::ScrollArea::vertical()
                .id_salt("workbench_catalog_scroll")
                .max_height(scroll_max_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let shown_image_scripts = self.render_catalog_image_scripts(
                        ui,
                        is_dark,
                        &query,
                        show_all,
                        &mut clicked_image_script_filename,
                    );
                    let shown_builtins = self.render_catalog_builtins(
                        ui,
                        is_dark,
                        &query,
                        show_all,
                        &mut clicked_builtin,
                    );
                    let shown_scripts = self.render_catalog_scripts(
                        ui,
                        is_dark,
                        &query,
                        show_all,
                        &mut clicked_script_idx,
                    );

                    if !shown_image_scripts && !shown_builtins && !shown_scripts {
                        ui.label(
                            egui::RichText::new(
                                "No matching transforms. Enable \"Show all transforms\" to show and try all actions.",
                            )
                            .size(11.0)
                            .color(crate::theme::text_secondary(is_dark)),
                        );
                    }
                });

            if let Some((image_id, filename)) = clicked_image_script_filename {
                let ctx = ui.ctx().clone();
                self.run_image_script(image_id, &filename, &ctx);
            } else if let Some(transform) = clicked_builtin {
                let _ = self.workbench.apply_builtin(transform);
            } else if let Some(idx) = clicked_script_idx {
                if let Some(script) = self.script_registry.scripts().get(idx) {
                    let _ = self.workbench.apply_script(&self.script_registry, script);
                }
            }
        });
    }

    fn workbench_transform_tooltip(tooltip: &str, applies: bool) -> String {
        const NOTE: &str = "Not auto-detected for this text — click to try anyway.";
        if applies {
            tooltip.to_string()
        } else if tooltip.is_empty() {
            NOTE.to_string()
        } else {
            format!("{tooltip}\n{NOTE}")
        }
    }

    fn render_catalog_image_scripts(
        &self,
        ui: &mut egui::Ui,
        is_dark: bool,
        query: &str,
        show_all: bool,
        clicked_image_script: &mut Option<(i64, String)>,
    ) -> bool {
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
                if !query.is_empty()
                    && !s.name.to_lowercase().contains(query)
                    && !"image scripts rhai".contains(query)
                {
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

        ui.label(
            egui::RichText::new("Image Scripts (Rhai)")
                .strong()
                .size(11.0)
                .color(crate::theme::text_secondary(is_dark)),
        );
        for (filename, name, tooltip, applies) in matching_scripts {
            let mut label = egui::RichText::new(format!("{} {name}", icons::IMAGE)).size(11.5);
            if !applies {
                label = label.color(crate::theme::text_secondary(is_dark));
            }
            let hover_tooltip = if applies {
                if tooltip.is_empty() {
                    "Runs image script and copies the transformed image to the clipboard."
                        .to_string()
                } else {
                    format!("{tooltip}\nCopies the transformed image to the clipboard.")
                }
            } else if tooltip.is_empty() {
                "Not auto-detected for this image — click to try anyway.".to_string()
            } else {
                format!("{tooltip}\nNot auto-detected for this image — click to try anyway.")
            };
            let resp = ui
                .add_sized([ui.available_width(), 22.0], egui::Button::new(label))
                .on_hover_text(hover_tooltip);
            if resp.clicked() {
                *clicked_image_script = Some((image_id, filename));
            }
        }
        ui.add_space(4.0);
        true
    }

    fn render_catalog_builtins(
        &self,
        ui: &mut egui::Ui,
        is_dark: bool,
        query: &str,
        show_all: bool,
        clicked_builtin: &mut Option<TextTransform>,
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
                    if !query.is_empty()
                        && !t.label().to_lowercase().contains(query)
                        && !category.label().to_lowercase().contains(query)
                    {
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
                let mut label = egui::RichText::new(transform.label()).size(11.5);
                if !applies {
                    label = label.color(crate::theme::text_secondary(is_dark));
                }
                let tooltip = Self::workbench_transform_tooltip(transform.tooltip(), applies);
                let resp = ui
                    .add_sized([ui.available_width(), 22.0], egui::Button::new(label))
                    .on_hover_text(tooltip);
                if resp.clicked() {
                    *clicked_builtin = Some(transform);
                }
            }
            ui.add_space(4.0);
        }
        shown_any
    }

    fn render_catalog_scripts(
        &self,
        ui: &mut egui::Ui,
        is_dark: bool,
        query: &str,
        show_all: bool,
        clicked_script_idx: &mut Option<usize>,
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
                if !query.is_empty()
                    && !s.name.to_lowercase().contains(query)
                    && !"custom scripts rhai".contains(query)
                {
                    return None;
                }
                Some((idx, s.name.clone(), s.tooltip.clone(), applies))
            })
            .collect();

        if matching_scripts.is_empty() {
            return false;
        }
        ui.label(
            egui::RichText::new("Custom Scripts (Rhai)")
                .strong()
                .size(11.0)
                .color(crate::theme::text_secondary(is_dark)),
        );
        for (idx, name, tooltip, applies) in matching_scripts {
            let mut label = egui::RichText::new(format!("{} {name}", icons::CODE)).size(11.5);
            if !applies {
                label = label.color(crate::theme::text_secondary(is_dark));
            }
            let hover_tooltip = Self::workbench_transform_tooltip(&tooltip, applies);
            let resp = ui
                .add_sized([ui.available_width(), 22.0], egui::Button::new(label))
                .on_hover_text(hover_tooltip);
            if resp.clicked() {
                *clicked_script_idx = Some(idx);
            }
        }
        true
    }

    fn render_workbench_output(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, is_dark: bool) {
        let frame = egui::Frame::new()
            .fill(crate::theme::card_fill(is_dark, false))
            .stroke(crate::theme::card_stroke(is_dark, false))
            .corner_radius(8)
            .inner_margin(egui::Margin::same(8));

        frame.show(ui, |ui| {
            // Toolbar
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("Output Buffer")
                        .strong()
                        .size(12.0)
                        .color(crate::theme::text_primary(is_dark)),
                );
                if self.workbench.has_uncommitted_edit() {
                    ui.label(
                        egui::RichText::new("• Uncommitted edit")
                            .size(11.0)
                            .color(crate::theme::warning_color(is_dark)),
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (line_count, char_count) = self.workbench.current_text_metrics();
                    ui.label(
                        egui::RichText::new(format!("{line_count} lines · {char_count} chars"))
                            .monospace()
                            .size(10.5)
                            .color(crate::theme::text_secondary(is_dark)),
                    );
                    ui.checkbox(&mut self.workbench.monospace_output, "Mono");
                    ui.checkbox(&mut self.workbench.wrap_output, "Wrap");
                });
            });

            ui.add_space(6.0);

            if self.workbench.is_ocr_pending() {
                self.render_workbench_ocr_stage(ui, ctx, is_dark);
            } else if self.workbench.is_secret && !self.workbench.reveal_secret {
                Self::render_workbench_secret_mask(ui, is_dark);
            } else {
                let wrap_output = self.workbench.wrap_output;
                let monospace_output = self.workbench.monospace_output;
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
                        ui.add(edit)
                    })
                    .inner;
                if resp.changed() {
                    self.workbench.sync_draft_from_editor();
                }
                if resp.lost_focus() {
                    self.workbench.commit_draft();
                }
            }

            ui.add_space(6.0);
            self.render_workbench_status_bar(ui, is_dark);
        });
    }

    fn render_workbench_secret_mask(ui: &mut egui::Ui, is_dark: bool) {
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
                        egui::RichText::new(format!("{} Secret Buffer Masked", icons::LOCK))
                            .strong()
                            .color(crate::theme::warning_color(is_dark)),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(
                            "Transforms can still be applied while masked. Reveal only if you need to inspect or edit the secret text.",
                        )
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

    fn render_workbench_ocr_stage(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        is_dark: bool,
    ) {
        let WorkbenchSource::ImageOcr { id, width, height } = self.workbench.source else {
            return;
        };
        let is_running = matches!(self.workbench.status, WorkbenchStatus::OcrRunning);

        egui::Frame::new()
            .fill(crate::theme::panel_background(is_dark))
            .stroke(crate::theme::card_stroke(is_dark, false))
            .corner_radius(6)
            .inner_margin(egui::Margin::same(16))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    let dims = match (width, height) {
                        (Some(w), Some(h)) => format!("{w} × {h} PNG"),
                        _ => "PNG image".to_string(),
                    };
                    ui.label(
                        egui::RichText::new(format!("{} Image #{id} ({dims})", icons::IMAGE))
                            .strong()
                            .color(crate::theme::text_primary(is_dark)),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(
                            "Run an Image Script from the catalog on the left, or extract text with on-device OCR to start a text transformation chain.",
                        )
                        .size(11.0)
                        .color(crate::theme::text_secondary(is_dark)),
                    );
                    ui.add_space(8.0);
                    if !crate::platform::supports_image_ocr() {
                        ui.label(
                            egui::RichText::new(format!(
                                "{} On-device OCR is not available on this platform.",
                                icons::WARNING
                            ))
                            .size(11.0)
                            .color(crate::theme::warning_color(is_dark)),
                        );
                    } else if is_running {
                        ui.label(
                            egui::RichText::new(format!(
                                "{} Extracting text from image...",
                                icons::ARROWS_CLOCKWISE
                            ))
                            .color(crate::theme::accent_color(is_dark)),
                        );
                    } else if ui
                        .button(format!("{} Extract Text (OCR)", icons::FILE_TEXT))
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
            });
    }

    fn render_workbench_status_bar(&self, ui: &mut egui::Ui, is_dark: bool) {
        let (text, color) = match &self.workbench.status {
            WorkbenchStatus::Idle => (
                "Ready · non-destructive (original history entry unchanged)".to_string(),
                crate::theme::text_secondary(is_dark),
            ),
            WorkbenchStatus::OcrRunning => (
                format!("{} Running on-device OCR...", icons::ARROWS_CLOCKWISE),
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
        let frame = egui::Frame::new()
            .fill(crate::theme::card_fill(is_dark, false))
            .stroke(crate::theme::card_stroke(is_dark, false))
            .corner_radius(8)
            .inner_margin(egui::Margin::same(8));

        let mut jump_target: Option<usize> = None;

        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Steps")
                        .strong()
                        .size(12.0)
                        .color(crate::theme::text_primary(is_dark)),
                );
                ui.label(
                    egui::RichText::new(format!(
                        "{} step{} · cursor at {}",
                        self.workbench.steps.len(),
                        if self.workbench.steps.len() == 1 {
                            ""
                        } else {
                            "s"
                        },
                        self.workbench.cursor
                    ))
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
                        let is_current = idx == self.workbench.cursor;
                        let is_redo_tail = idx > self.workbench.cursor;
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
                                egui::RichText::new(format!(
                                    "{} {}",
                                    step.origin.icon(),
                                    step.label
                                ))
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
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if is_current {
                                        ui.label(
                                            egui::RichText::new("current")
                                                .size(10.5)
                                                .color(crate::theme::accent_color(is_dark)),
                                        );
                                    } else if ui.small_button("Go").clicked() {
                                        jump_target = Some(idx);
                                    }
                                },
                            );
                        });
                    }
                });
        });

        if let Some(idx) = jump_target {
            self.workbench.jump_to(idx);
        }
    }

    fn finalize_workbench_copy(&mut self, ctx: &egui::Context, close_after: bool) {
        self.workbench.commit_draft();
        let text = zeroize::Zeroizing::new(self.workbench.current_text().to_string());
        if text.is_empty() {
            return;
        }
        let is_secret = self.workbench.is_secret;
        let toast = if is_secret {
            if self.settings.auto_clear_secret_secs > 0 {
                format!(
                    "{} Copied secret from Workbench (auto-clears in {}s)",
                    icons::LOCK,
                    self.settings.auto_clear_secret_secs
                )
            } else {
                format!("{} Copied secret from Workbench!", icons::LOCK)
            }
        } else {
            format!("{} Copied Workbench output to clipboard!", icons::CHECK)
        };

        let copied =
            self.copy_transformed_to_clipboard(text.as_str(), &toast, is_secret, close_after, ctx);
        if copied && close_after {
            self.active_view = ActiveView::History;
        }
    }

    fn save_workbench_as_new_entry(&mut self) {
        self.workbench.commit_draft();
        let text = zeroize::Zeroizing::new(self.workbench.current_text().to_string());
        if text.is_empty() {
            return;
        }
        let res = if self.workbench.is_secret {
            self.db.insert_secret(text.as_str())
        } else {
            self.db.insert_with_excel(text.as_str(), false)
        };
        match res {
            Ok(_) => {
                self.refresh_items();
                let msg = if self.workbench.is_secret {
                    format!("{} Saved Workbench output as Secret entry.", icons::LOCK)
                } else {
                    format!(
                        "{} Saved Workbench output as new history entry.",
                        icons::CHECK
                    )
                };
                self.show_toast(&msg);
            }
            Err(err) => {
                self.report_db_write_failure("save workbench entry", &err);
            }
        }
    }
}
