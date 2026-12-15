use super::card_view::{CardRenderCtx, ItemRenderState};
use super::{ClipboardApp, ContentFilter};
use crate::icons;
use eframe::egui;
use std::time::{Duration, Instant};

pub(super) enum ItemAction {
    None,
    CopyText(String),
    CopySecret(String),
    CopyTransformed {
        content: String,
        toast: String,
        is_secret: bool,
    },
    CopyColor(String, String),
    CopyImage(i64),
    CopyFiles(String),
    ExtractTextFromImage(i64),
    ScanQr(i64),
    ReindexImage(i64),
    ForgetImageText(i64),
    RunImageScript {
        item_id: i64,
        script_filename: String,
    },
    OpenBrowser(String),
    ToggleSecret(i64, bool),
    ToggleRevealSecret(i64),
    TogglePin(i64),
    EditAnnotation(i64),
    SetPasteNextMarker(i64),
    StartFormQueue(i64),
    OpenInWorkbench(i64),
    Delete(i64),
    StartDrag {
        item_id: i64,
        pointer_pos: egui::Pos2,
    },
    ShowWarning(String),
}

impl ClipboardApp {
    pub(super) fn render_central_panel(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let ctx = ui.ctx().clone();
        let filter = self.content_filter;
        let filtered_indices = self.get_filtered_indices();

        egui::CentralPanel::default().show(ui, |ui| {
            self.render_form_mode_banner(ui, is_dark);

            if filtered_indices.is_empty() {
                if self.is_minimal_ui() {
                    self.render_minimal_empty_state(ui, is_dark);
                } else {
                    self.render_empty_state_card(ui, filter, is_dark);
                }
                return;
            }

            self.render_items_scroll_area(ui, &filtered_indices, &ctx, is_dark);
        });
    }

    fn render_form_mode_banner(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let Some((_, current, total, next_cell)) = self.paste_stack.form_queue_status() else {
            return;
        };
        let hist = &crate::i18n::current().history;
        let preview = if next_cell.is_empty() {
            hist.form_empty_cell.clone()
        } else {
            Self::format_display_preview(next_cell, 40).replace('\n', " ↵ ")
        };
        let hotkey = self.settings.paste_next_hotkey_badge().to_string();
        let (text_c, bg_c, stroke_c) = crate::theme::paste_stack_pill_colors(is_dark, true);

        let mut do_skip = false;
        let mut do_reset = false;
        let mut do_cancel = false;

        egui::Frame::new()
            .corner_radius(6)
            .fill(bg_c)
            .stroke(egui::Stroke::new(1.0, stroke_c))
            .inner_margin(egui::Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(crate::i18n::fmt2(
                            &crate::i18n::current().card.form_progress,
                            current,
                            total,
                        ))
                        .size(10.5)
                        .strong()
                        .color(text_c),
                    );
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(crate::i18n::fmt2(
                                &hist.form_next,
                                &hotkey,
                                &preview,
                            ))
                            .size(11.0)
                            .color(crate::theme::text_primary(is_dark)),
                        )
                        .truncate(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button(icons::button_icon(icons::X))
                            .on_hover_text(&hist.form_exit_tooltip)
                            .clicked()
                        {
                            do_cancel = true;
                        }
                        if ui
                            .small_button(&hist.form_reset)
                            .on_hover_text(&hist.form_reset_tooltip)
                            .clicked()
                        {
                            do_reset = true;
                        }
                        if ui
                            .small_button(&hist.form_skip)
                            .on_hover_text(&hist.form_skip_tooltip)
                            .clicked()
                        {
                            do_skip = true;
                        }
                    });
                });
            });
        ui.add_space(4.0);

        if do_cancel {
            self.paste_stack.cancel_form_queue();
        } else if do_reset {
            self.paste_stack.reset_form_queue();
        } else if do_skip {
            self.paste_stack.skip_form_cell();
        }
    }

    fn render_minimal_empty_state(&self, ui: &mut egui::Ui, is_dark: bool) {
        let hist = &crate::i18n::current().history;
        ui.vertical_centered(|ui| {
            ui.add_space(36.0);
            let title = if self.search_query.trim().is_empty() {
                &hist.minimal_empty_title
            } else {
                &hist.minimal_no_matches_title
            };
            ui.label(
                egui::RichText::new(title)
                    .size(13.0)
                    .strong()
                    .color(crate::theme::text_primary(is_dark)),
            );
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(&hist.minimal_empty_hint)
                    .size(11.0)
                    .color(crate::theme::text_secondary(is_dark)),
            );
        });
    }

    fn empty_state_copy(filter: ContentFilter) -> (&'static str, &'static str, &'static str) {
        let h = &crate::i18n::current().history;
        match filter {
            ContentFilter::All => (
                icons::SHIELD_CHECK,
                h.empty_all_title.as_str(),
                h.empty_all_hint.as_str(),
            ),
            ContentFilter::Text => (
                icons::FILE_TEXT,
                h.empty_text_title.as_str(),
                h.empty_text_hint.as_str(),
            ),
            ContentFilter::Links => (
                icons::LINK,
                h.empty_links_title.as_str(),
                h.empty_links_hint.as_str(),
            ),
            ContentFilter::Code => (
                icons::CODE,
                h.empty_code_title.as_str(),
                h.empty_code_hint.as_str(),
            ),
            ContentFilter::Colors => (
                icons::PALETTE,
                h.empty_colors_title.as_str(),
                h.empty_colors_hint.as_str(),
            ),
            ContentFilter::Files => (
                icons::FOLDER,
                h.empty_files_title.as_str(),
                h.empty_files_hint.as_str(),
            ),
            ContentFilter::Pinned => (
                icons::PUSH_PIN,
                h.empty_pinned_title.as_str(),
                h.empty_pinned_hint.as_str(),
            ),
            ContentFilter::Image => (
                icons::IMAGE,
                h.empty_images_title.as_str(),
                h.empty_images_hint.as_str(),
            ),
        }
    }

    fn render_empty_state_card(&mut self, ui: &mut egui::Ui, filter: ContentFilter, is_dark: bool) {
        ui.vertical_centered(|ui| {
            ui.add_space(20.0);
            let (empty_icon, empty_title, empty_hint) = Self::empty_state_copy(filter);

            let card_fill = crate::theme::card_fill(is_dark, false);
            let card_stroke = crate::theme::card_stroke(is_dark, false);
            let card_shadow = crate::theme::card_shadow(is_dark, false);

            let mut open_shell_import = false;
            egui::Frame::group(ui.style())
                .corner_radius(12)
                .fill(card_fill)
                .stroke(card_stroke)
                .shadow(card_shadow)
                .inner_margin(egui::Margin::symmetric(24, 20))
                .show(ui, |ui| {
                    ui.set_max_width(320.0);
                    ui.vertical_centered(|ui| {
                        let accent = crate::theme::accent_color(is_dark);
                        let halo_fill = if is_dark {
                            egui::Color32::from_rgba_premultiplied(35, 45, 65, 120)
                        } else {
                            egui::Color32::from_rgba_premultiplied(225, 238, 255, 200)
                        };

                        egui::Frame::new()
                            .corner_radius(22)
                            .fill(halo_fill)
                            .stroke(egui::Stroke::new(1.0, accent))
                            .inner_margin(egui::Margin::same(10))
                            .show(ui, |ui| {
                                ui.label(icons::outlined(empty_icon).size(24.0).color(accent));
                            });

                        ui.add_space(12.0);

                        ui.label(
                            egui::RichText::new(empty_title)
                                .size(14.0)
                                .strong()
                                .color(crate::theme::text_primary(is_dark)),
                        );

                        ui.add_space(4.0);

                        ui.label(
                            egui::RichText::new(empty_hint)
                                .size(11.5)
                                .line_height(Some(16.0))
                                .color(crate::theme::text_secondary(is_dark)),
                        );

                        if filter == ContentFilter::Pinned
                            && Self::render_pinned_empty_shell_cta(ui, accent)
                        {
                            open_shell_import = true;
                        }

                        ui.add_space(16.0);

                        ui.horizontal_wrapped(|ui| {
                            let mod_name = crate::platform::PRIMARY_MODIFIER_NAME;
                            let h = &crate::i18n::current().history;
                            Self::render_tip_chip(
                                ui,
                                &format!("{mod_name}+C"),
                                &h.tip_capture,
                                is_dark,
                            );
                            Self::render_tip_chip(
                                ui,
                                &format!("{mod_name}+1..9"),
                                &h.tip_paste,
                                is_dark,
                            );
                            Self::render_tip_chip(ui, "ESC", &h.tip_dismiss, is_dark);
                        });
                    });
                });
            if open_shell_import {
                self.open_shell_history_import();
            }
        });
    }

    fn render_pinned_empty_shell_cta(ui: &mut egui::Ui, accent: egui::Color32) -> bool {
        if !crate::platform::shell_history_import_supported() {
            return false;
        }
        ui.add_space(12.0);
        ui.add(
            egui::Button::new(icons::label_job(
                icons::TERMINAL,
                false,
                &crate::i18n::current().history.pin_from_shell_cta,
                12.0,
                accent,
            ))
            .corner_radius(crate::theme::pill_rounding())
            .stroke(egui::Stroke::new(1.0, accent.gamma_multiply(0.65))),
        )
        .on_hover_text(crate::i18n::fmt1(
            &crate::i18n::current().history.search_shell_history_tooltip,
            crate::platform::shell_history_description(),
        ))
        .clicked()
    }

    fn render_tip_chip(ui: &mut egui::Ui, key: &str, label: &str, is_dark: bool) {
        let bg = if is_dark {
            egui::Color32::from_white_alpha(10)
        } else {
            egui::Color32::from_black_alpha(8)
        };
        let stroke = egui::Stroke::new(
            1.0,
            if is_dark {
                egui::Color32::from_white_alpha(20)
            } else {
                egui::Color32::from_black_alpha(18)
            },
        );
        egui::Frame::new()
            .corner_radius(crate::theme::pill_rounding())
            .fill(bg)
            .stroke(stroke)
            .inner_margin(egui::Margin::symmetric(6, 3))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(key)
                            .monospace()
                            .size(10.0)
                            .strong()
                            .color(crate::theme::accent_color(is_dark)),
                    );
                    ui.label(
                        egui::RichText::new(label)
                            .size(10.0)
                            .color(crate::theme::text_secondary(is_dark)),
                    );
                });
            });
    }

    fn resolve_visible_history_limit(
        &mut self,
        filtered_indices: &[usize],
        next_marker_id: Option<i64>,
        should_scroll_marker: bool,
    ) -> usize {
        let mut visible_limit = self
            .dialogs
            .history_visible_limit
            .max(super::HISTORY_VISIBLE_BATCH_STEP);
        if self.selected_index >= visible_limit {
            visible_limit = self.selected_index + 1;
            self.dialogs.history_visible_limit = visible_limit;
        }
        if should_scroll_marker {
            if let Some(marker_slot) = next_marker_id.and_then(|marker_id| {
                filtered_indices
                    .iter()
                    .position(|&idx| self.items.get(idx).is_some_and(|it| it.id == marker_id))
            }) {
                if marker_slot >= visible_limit {
                    visible_limit = marker_slot + 1;
                    self.dialogs.history_visible_limit = visible_limit;
                }
            }
        }
        visible_limit
    }

    const fn is_copy_action(action: &ItemAction) -> bool {
        matches!(
            action,
            ItemAction::CopyText(_)
                | ItemAction::CopySecret(_)
                | ItemAction::CopyTransformed { .. }
                | ItemAction::CopyColor(_, _)
                | ItemAction::CopyImage(_)
                | ItemAction::CopyFiles(_)
        )
    }

    fn render_show_more_button(
        &mut self,
        ui: &mut egui::Ui,
        visible_count: usize,
        total_count: usize,
        visible_limit: usize,
    ) {
        if visible_count >= total_count {
            return;
        }
        let remaining = total_count - visible_count;
        ui.add_space(4.0);
        ui.vertical_centered(|ui| {
            if ui
                .button(crate::i18n::fmt1(
                    &crate::i18n::current().history.show_more,
                    remaining,
                ))
                .clicked()
            {
                self.dialogs.history_visible_limit =
                    visible_limit + super::HISTORY_VISIBLE_BATCH_STEP;
            }
        });
        ui.add_space(8.0);
    }

    /// Builds the per-frame render state for one history card, including the source-app
    /// run-segment inputs (`show_source_app`, previous card's source id, own source id).
    #[allow(
        clippy::too_many_arguments,
        clippy::fn_params_excessive_bools,
        reason = "single per-card render-state assembly point"
    )]
    fn build_item_render_state<'a>(
        &self,
        item: &crate::db::ClipboardItem,
        slot: usize,
        is_selected: bool,
        is_next_marker: bool,
        should_scroll_selected: bool,
        should_scroll_marker: bool,
        form_progress: Option<(usize, usize)>,
        newest_item_id: Option<i64>,
        paste_next_enabled: bool,
        is_minimal: bool,
        is_dark: bool,
        allow_drag: bool,
        stack_mode: super::StackMode,
        now: jiff::civil::DateTime,
        own_source_id: Option<&'a str>,
        duplicate_copy: Option<crate::db::DuplicateCopyNotice>,
    ) -> ItemRenderState<'a> {
        let pulse_remaining = self.copied_item_pulse.as_ref().and_then(|(id, at)| {
            (*id == item.id)
                .then(|| Duration::from_millis(600).checked_sub(at.elapsed()))
                .flatten()
        });
        ItemRenderState {
            is_selected,
            shortcut_num: (slot < 9).then_some(slot + 1),
            should_scroll: (is_selected && should_scroll_selected)
                || (is_next_marker && should_scroll_marker),
            is_revealed: self.revealed_secrets.contains(&item.id),
            is_dark,
            pulse_remaining,
            paste_next_enabled,
            is_next_marker,
            form_progress,
            is_newest_item: newest_item_id == Some(item.id),
            is_minimal,
            allow_drag,
            stack_mode,
            now,
            show_source_app: self.settings.show_source_app,
            own_source_id,
            duplicate_match: duplicate_copy
                .and_then(|d| (d.item_id == item.id).then_some(d.repeat_count)),
        }
    }

    fn render_items_scroll_area(
        &mut self,
        ui: &mut egui::Ui,
        filtered_indices: &[usize],
        ctx: &egui::Context,
        is_dark: bool,
    ) {
        let should_scroll_selected = std::mem::take(&mut self.scroll_to_selected);
        let should_scroll_marker = std::mem::take(&mut self.paste_stack.scroll_to_marker);
        let paste_next_enabled = self.settings.active_paste_next_hotkey().is_some();
        let paste_next_badge = self.settings.paste_next_hotkey_badge().to_string();
        let next_marker_id = self.paste_stack.next_marker;
        let form_queue_active = self
            .paste_stack
            .form_queue_status()
            .map(|(id, current, total, _)| (id, current, total));
        let stack_mode = self.paste_stack.mode;
        let newest_item_id = self.newest_stackable_item_id;
        let now = jiff::ZonedDateTime::now().datetime();
        // Cap fresh PNG decodes per frame so summoning a history with many images stays snappy.
        let mut image_decode_budget: usize = 2;

        let is_minimal = self.is_minimal_ui();
        let own_source_id = crate::platform::own_source_app_id();
        let duplicate_copy = self.db.last_duplicate_copy();
        let allow_drag = self.can_start_native_drag();
        let visible_limit = self.resolve_visible_history_limit(
            filtered_indices,
            next_marker_id,
            should_scroll_marker,
        );
        let visible_count = filtered_indices.len().min(visible_limit);
        let item_spacing = if is_minimal { 2.0 } else { 4.0 };

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut action = ItemAction::None;
                let mut clicked_slot: Option<usize> = None;
                let mut current_section: Option<DateSection> = None;

                for (slot, &idx) in filtered_indices[..visible_count].iter().enumerate() {
                    let Some(item) = self.items.get(idx) else {
                        continue;
                    };
                    Self::maybe_render_date_section_divider(
                        ui,
                        is_minimal,
                        &item.created_at,
                        now,
                        &mut current_section,
                        is_dark,
                    );
                    let form_progress = form_queue_active.and_then(|(id, current, total)| {
                        (id == item.id).then_some((current, total))
                    });
                    let state = self.build_item_render_state(
                        item,
                        slot,
                        slot == self.selected_index,
                        next_marker_id == Some(item.id),
                        should_scroll_selected,
                        should_scroll_marker,
                        form_progress,
                        newest_item_id,
                        paste_next_enabled,
                        is_minimal,
                        is_dark,
                        allow_drag,
                        stack_mode,
                        now,
                        own_source_id.as_deref(),
                        duplicate_copy,
                    );
                    let mut render_ctx = CardRenderCtx {
                        db: &self.db,
                        texture_cache: &mut self.texture_cache,
                        code_meta_cache: &mut self.code_meta_cache,
                        qr_scan_results: &self.qr_scan_results,
                        image_decode_budget: &mut image_decode_budget,
                        ctx,
                        paste_next_badge: &paste_next_badge,
                        scripts: Some(&self.script_registry),
                        search_query: &self.search_query,
                        invisible_chars_mode: self.settings.invisible_chars_mode,
                    };
                    let (item_action, clicked) =
                        Self::render_clipboard_item(ui, item, &mut render_ctx, state);
                    if clicked {
                        clicked_slot = Some(slot);
                    }
                    if Self::is_copy_action(&item_action) {
                        self.copied_item_pulse = Some((item.id, Instant::now()));
                        ctx.request_repaint();
                    }
                    if !matches!(item_action, ItemAction::None) {
                        action = item_action;
                    }
                    ui.add_space(item_spacing);
                }

                self.render_show_more_button(
                    ui,
                    visible_count,
                    filtered_indices.len(),
                    visible_limit,
                );
                if let Some(slot) = clicked_slot {
                    self.selected_index = slot;
                }
                self.dispatch_item_action(action, ctx);
            });
    }

    fn can_start_native_drag(&self) -> bool {
        crate::platform::native_drag_supported()
            && !self.window_state.drag_dispatched_for_press
            && !crate::platform::is_native_drag_active()
    }

    fn maybe_render_date_section_divider(
        ui: &mut egui::Ui,
        is_minimal: bool,
        created_at: &str,
        now: jiff::civil::DateTime,
        current_section: &mut Option<DateSection>,
        is_dark: bool,
    ) {
        if is_minimal {
            return;
        }
        if let Some(section) = date_section_for(created_at, now) {
            if *current_section != Some(section) {
                Self::render_date_section_divider(ui, section, current_section.is_some(), is_dark);
                *current_section = Some(section);
            }
        }
    }

    fn render_date_section_divider(
        ui: &mut egui::Ui,
        section: DateSection,
        has_prev_section: bool,
        is_dark: bool,
    ) {
        if has_prev_section {
            ui.add_space(6.0);
        } else {
            ui.add_space(1.0);
        }
        let hist = &crate::i18n::current().history;
        let label = match section {
            DateSection::Today => &hist.section_today,
            DateSection::Yesterday => &hist.section_yesterday,
            DateSection::ThisWeek => &hist.section_this_week,
            DateSection::ThisMonth => &hist.section_this_month,
            DateSection::Older => &hist.section_older,
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(
                egui::RichText::new(label)
                    .size(10.5_f32)
                    .strong()
                    .color(crate::theme::text_secondary(is_dark)),
            );
            let avail = ui.available_width();
            if avail > 12.0 {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(avail, 12.0), egui::Sense::hover());
                let y = rect.center().y;
                let line_color = crate::theme::bottom_panel_stroke(is_dark).gamma_multiply(0.8);
                ui.painter().line_segment(
                    [egui::pos2(rect.min.x, y), egui::pos2(rect.max.x, y)],
                    egui::Stroke::new(1.0, line_color),
                );
            }
        });
        ui.add_space(3.0);
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn dispatch_item_action(&mut self, action: ItemAction, ctx: &egui::Context) {
        match action {
            ItemAction::CopyText(content) => self.copy_text_to_clipboard(&content, ctx),
            ItemAction::CopySecret(secret) => self.copy_secret_to_clipboard(&secret, ctx),
            ItemAction::CopyTransformed {
                content,
                toast,
                is_secret,
            } => {
                let dismiss = self.settings.hide_on_copy;
                self.copy_transformed_to_clipboard(&content, &toast, is_secret, dismiss, ctx);
            }
            ItemAction::CopyColor(val, name) => {
                self.copy_text_to_clipboard(&val, ctx);
                self.show_toast(&format!(
                    "{} {}",
                    icons::CHECK,
                    crate::i18n::fmt2(&crate::i18n::current().history.copied_color, &name, &val)
                ));
            }
            ItemAction::CopyImage(id) => self.copy_image_by_id(id, ctx),
            ItemAction::CopyFiles(serialized) => self.copy_files_to_clipboard(&serialized, ctx),
            ItemAction::StartDrag {
                item_id,
                pointer_pos,
            } => self.start_item_drag(item_id, pointer_pos, ctx),
            ItemAction::ExtractTextFromImage(id) => self.start_image_ocr(id, ctx),
            ItemAction::ScanQr(id) => self.start_qr_scan(id, ctx),
            ItemAction::ReindexImage(id) => self.reindex_image(id, ctx),
            ItemAction::ForgetImageText(id) => self.forget_image_text(id),
            ItemAction::RunImageScript {
                item_id,
                script_filename,
            } => self.run_image_script(item_id, &script_filename, ctx),
            ItemAction::OpenBrowser(url) => self.open_url_in_browser(&url),
            ItemAction::ToggleSecret(id, make_secret) => {
                self.set_item_secret_state(id, make_secret);
            }
            ItemAction::ToggleRevealSecret(id) => {
                if !self.revealed_secrets.remove(&id) {
                    self.revealed_secrets.insert(id);
                }
            }
            ItemAction::TogglePin(id) => match self.db.toggle_item_pin(id) {
                Ok(is_pinned) => {
                    self.refresh_items();
                    let msg = if is_pinned {
                        format!(
                            "{} {}",
                            icons::PUSH_PIN,
                            crate::i18n::current().history.item_pinned
                        )
                    } else {
                        format!(
                            "{} {}",
                            icons::PUSH_PIN,
                            crate::i18n::current().history.item_unpinned
                        )
                    };
                    self.show_toast(&msg);
                }
                Err(error) => {
                    self.report_db_write_failure("update pin state", &error);
                }
            },
            ItemAction::EditAnnotation(id) => {
                if let Some(item) = self.items.iter().find(|i| i.id == id) {
                    self.dialogs.editing_annotation_id = Some(id);
                    self.dialogs.annotation_label_input = item.label.clone().unwrap_or_default();
                    self.dialogs.annotation_notes_input = item.notes.clone().unwrap_or_default();
                }
            }
            ItemAction::SetPasteNextMarker(id) => {
                self.place_paste_next_marker(id);
            }
            ItemAction::StartFormQueue(id) => {
                self.start_form_queue_for_item(id, ctx);
            }
            ItemAction::OpenInWorkbench(id) => {
                if let Some(item) = self.items.iter().find(|i| i.id == id).cloned() {
                    self.open_workbench_for_item(&item, false);
                }
            }
            ItemAction::Delete(id) => {
                let ids_before = self.full_history_ids();
                if let Err(error) = self.db.delete(id) {
                    self.report_db_write_failure("delete entry", &error);
                    return;
                }
                // Derive the post-delete snapshot from the in-memory list instead of a second
                // full `SQLCipher` query; `refresh_items()` below reloads the authoritative rows.
                let ids_after: Vec<i64> = ids_before
                    .iter()
                    .copied()
                    .filter(|&existing| existing != id)
                    .collect();
                self.paste_stack
                    .on_entry_deleted(id, &ids_before, &ids_after);
                self.revealed_secrets.remove(&id);
                self.texture_cache.remove(id);
                self.refresh_items();
                self.show_toast(&format!(
                    "{} {}",
                    icons::TRASH,
                    crate::i18n::current().history.entry_deleted
                ));
            }
            ItemAction::ShowWarning(msg) => self.show_warning_toast(&msg),
            ItemAction::None => {}
        }
    }

    fn set_item_secret_state(&mut self, id: i64, make_secret: bool) {
        let operation = if make_secret {
            "mark entry as secret"
        } else {
            "unmark entry as secret"
        };
        if let Err(error) = self.db.set_item_secret(id, make_secret) {
            self.report_db_write_failure(operation, &error);
            return;
        }
        self.revealed_secrets.remove(&id);
        self.refresh_items();
        let msg = if make_secret {
            format!(
                "{} {}",
                icons::LOCK,
                crate::i18n::current().history.marked_secret
            )
        } else {
            format!(
                "{} {}",
                icons::LOCK_OPEN,
                crate::i18n::current().history.unmarked_secret
            )
        };
        self.show_toast(&msg);
    }

    pub(super) fn open_url_in_browser(&mut self, raw_url: &str) {
        let Some(safe_url) = sanitize_browser_url(raw_url) else {
            self.show_warning_toast(&format!(
                "{} {}",
                icons::WARNING,
                crate::i18n::current().history.blocked_url
            ));
            return;
        };
        if let Err(e) = webbrowser::open(&safe_url) {
            crate::logging::log_message("WARN", &format!("Failed to open link in browser: {e}"));
            self.show_warning_toast(&format!(
                "{} {}",
                icons::WARNING,
                crate::i18n::current().history.failed_open_browser
            ));
        } else {
            self.show_toast(&format!(
                "{} {}",
                icons::ARROW_SQUARE_OUT,
                crate::i18n::current().history.opened_browser
            ));
        }
    }
}

/// Validates and normalizes a URL before passing it to the OS browser launcher.
/// Only `http` and `https` URLs with a non-empty host are permitted.
pub(super) fn sanitize_browser_url(raw: &str) -> Option<String> {
    let parsed = url::Url::parse(raw.trim()).ok()?;
    if matches!(parsed.scheme(), "http" | "https") && parsed.has_host() {
        Some(parsed.into())
    } else {
        None
    }
}

/// Formats a stored local timestamp (`%Y-%m-%d %H:%M:%S`) as a human-readable relative string
/// (e.g. `"just now"`, `"2 minutes ago"`, `"3 hours ago"`), falling back to the raw string if
/// parsing fails.
#[cfg(test)]
fn format_relative_time(created_at: &str) -> String {
    format_relative_time_from(created_at, jiff::ZonedDateTime::now().datetime())
}

pub(super) fn format_relative_time_from(created_at: &str, now: jiff::civil::DateTime) -> String {
    let Ok(parsed) = jiff::civil::DateTime::strptime("%Y-%m-%d %H:%M:%S", created_at.trim()) else {
        return created_at.to_string();
    };
    let hist = &crate::i18n::current().history;

    let elapsed_secs = now.duration_since(parsed).as_secs();
    if elapsed_secs < 60 {
        return hist.time_just_now.clone();
    }

    let minutes = elapsed_secs / 60;
    if minutes < 60 {
        return if minutes == 1 {
            hist.time_minute_one.clone()
        } else {
            crate::i18n::fmt1(&hist.time_minutes_ago, minutes)
        };
    }

    let hours = minutes / 60;
    if hours < 24 {
        return if hours == 1 {
            hist.time_hour_one.clone()
        } else {
            crate::i18n::fmt1(&hist.time_hours_ago, hours)
        };
    }

    let days = hours / 24;
    if days < 30 {
        return if days == 1 {
            hist.time_day_one.clone()
        } else {
            crate::i18n::fmt1(&hist.time_days_ago, days)
        };
    }

    let months = days / 30;
    if months < 12 {
        return if months == 1 {
            hist.time_month_one.clone()
        } else {
            crate::i18n::fmt1(&hist.time_months_ago, months)
        };
    }

    let years = days / 365;
    if years <= 1 {
        hist.time_year_one.clone()
    } else {
        crate::i18n::fmt1(&hist.time_years_ago, years)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DateSection {
    Today,
    Yesterday,
    ThisWeek,
    ThisMonth,
    Older,
}

/// Classifies a `YYYY-MM-DD HH:MM:SS` timestamp into a temporal section relative to `now`.
pub(super) fn date_section_for(
    created_at: &str,
    now: jiff::civil::DateTime,
) -> Option<DateSection> {
    let item_dt = jiff::civil::DateTime::strptime("%Y-%m-%d %H:%M:%S", created_at).ok()?;
    let today = now.date();
    let item_date = item_dt.date();
    if item_date >= today {
        return Some(DateSection::Today);
    }
    let days_ago = item_date.until(today).ok()?.get_days();
    if days_ago <= 0 {
        Some(DateSection::Today)
    } else if days_ago == 1 {
        Some(DateSection::Yesterday)
    } else if days_ago <= 7 {
        Some(DateSection::ThisWeek)
    } else if item_date.year() == today.year() && item_date.month() == today.month() {
        Some(DateSection::ThisMonth)
    } else {
        Some(DateSection::Older)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        date_section_for, format_relative_time, format_relative_time_from, sanitize_browser_url,
        DateSection,
    };

    #[test]
    fn test_sanitize_browser_url_allows_http_and_https() {
        assert_eq!(
            sanitize_browser_url("  https://github.com/BrunoO/clipboard  ").as_deref(),
            Some("https://github.com/BrunoO/clipboard")
        );
        assert_eq!(
            sanitize_browser_url("http://localhost:8080/path?a=1").as_deref(),
            Some("http://localhost:8080/path?a=1")
        );
    }

    #[test]
    fn test_sanitize_browser_url_blocks_non_http_schemes() {
        assert!(sanitize_browser_url("file:///etc/passwd").is_none());
        assert!(sanitize_browser_url("javascript:alert(1)").is_none());
        assert!(sanitize_browser_url("ms-msdt:/id PCWDiagnostic").is_none());
        assert!(sanitize_browser_url("ftp://files.example.com/archive.zip").is_none());
        assert!(sanitize_browser_url("--new-window https://example.com").is_none());
        assert!(sanitize_browser_url("https://").is_none());
    }

    #[test]
    fn test_extract_text_from_image_action_dispatch() {
        let (mut app, _notify_tx, _dir) = crate::app::tests::test_app_with_channels();
        let ctx = eframe::egui::Context::default();
        // Dispatching ExtractTextFromImage for an image that does not exist surfaces warning
        app.dispatch_item_action(super::ItemAction::ExtractTextFromImage(999), &ctx);
        assert!(app.toast.is_some());
    }

    #[test]
    fn test_scan_qr_action_for_missing_image_surfaces_warning() {
        let (mut app, _notify_tx, _dir) = crate::app::tests::test_app_with_channels();
        let ctx = eframe::egui::Context::default();
        app.dispatch_item_action(super::ItemAction::ScanQr(999), &ctx);
        assert!(app.toast.is_some());
    }

    fn collect_text_shapes(
        shapes: &[eframe::egui::epaint::ClippedShape],
    ) -> Vec<(String, eframe::egui::Rect)> {
        fn walk(shape: &eframe::egui::Shape, out: &mut Vec<(String, eframe::egui::Rect)>) {
            match shape {
                eframe::egui::Shape::Text(text_shape) => {
                    out.push((
                        text_shape.galley.job.text.clone(),
                        text_shape.visual_bounding_rect(),
                    ));
                }
                eframe::egui::Shape::Vec(children) => {
                    for child in children {
                        walk(child, out);
                    }
                }
                _ => {}
            }
        }

        let mut out = Vec::new();
        for clipped in shapes {
            walk(&clipped.shape, &mut out);
        }
        out
    }

    #[test]
    fn test_item_header_and_footer_never_overlap_action_bar() {
        use eframe::egui;

        let item = crate::db::ClipboardItem {
            id: 1,
            kind: crate::db::ItemKind::Url,
            content: "https://github.com/BrunoO/clipboard".to_string(),
            width: None,
            height: None,
            created_at: "2026-11-27 00:35:34".to_string(),
            embedded_colors: Vec::new(),
            file_refs: Vec::new(),
            label: None,
            notes: None,
            is_pinned: false,
            is_excel: false,
            ..Default::default()
        };

        let render_at_width = |width: f32, is_selected: bool| {
            let ctx = egui::Context::default();
            let raw_input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 200.0),
                )),
                ..Default::default()
            };
            let mut output = ctx.run_ui(raw_input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    super::ClipboardApp::render_item_header(
                        ui,
                        &item,
                        Some(1),
                        is_selected,
                        false,
                        true,
                        jiff::ZonedDateTime::now().datetime(),
                    );
                });
            });
            output.textures_delta.clear();
            collect_text_shapes(&output.shapes)
        };

        let expected_ts = format_relative_time(&item.created_at);

        // Narrow row with selected action bar: Copy slims to icon-only and
        // timestamp renders cleanly in the quiet footer below the action buttons.
        let narrow_selected = render_at_width(340.0, true);
        assert!(
            !narrow_selected
                .iter()
                .any(|(text, _)| text.contains("Copy")),
            "Expected Copy button to slim to icon-only on narrow header, got: {narrow_selected:?}"
        );
        let narrow_ts_rect = narrow_selected
            .iter()
            .find(|(text, _)| text.contains(&expected_ts))
            .map(|(_, rect)| *rect)
            .expect("Expected timestamp in quiet footer on narrow selected card");
        let narrow_open_rect = narrow_selected
            .iter()
            .find(|(text, _)| text.contains("Open"))
            .map(|(_, rect)| *rect)
            .expect("Expected Open button on narrow selected URL header");
        assert!(
            !narrow_ts_rect.intersects(narrow_open_rect)
                && narrow_ts_rect.min.y >= narrow_open_rect.max.y,
            "Footer timestamp {narrow_ts_rect:?} must render cleanly below action button {narrow_open_rect:?}"
        );

        // Resting unselected card: calm header hides action bar buttons while keeping timestamp visible
        let narrow_unselected = render_at_width(340.0, false);
        assert!(
            narrow_unselected
                .iter()
                .any(|(text, _)| text.contains(&expected_ts)),
            "Expected timestamp to remain visible on unselected card footer"
        );
        assert!(
            !narrow_unselected
                .iter()
                .any(|(text, _)| text.contains("Open")),
            "Resting unselected card should keep action bar hidden until hovered/selected"
        );

        // Wide selected card: Copy shows text and footer timestamp never overlaps header buttons
        let wide_selected = render_at_width(720.0, true);
        assert!(
            wide_selected.iter().any(|(text, _)| text.contains("Copy")),
            "Expected Copy button label on wide header"
        );
        let ts_rect = wide_selected
            .iter()
            .find(|(text, _)| text.contains(&expected_ts))
            .map(|(_, rect)| *rect)
            .expect("Expected timestamp in quiet footer on wide selected card");
        let open_btn_rect = wide_selected
            .iter()
            .find(|(text, _)| text.contains("Open"))
            .map(|(_, rect)| *rect)
            .expect("Expected Open button on selected URL header");
        assert!(
            !ts_rect.intersects(open_btn_rect) && ts_rect.min.y >= open_btn_rect.max.y,
            "Footer timestamp {ts_rect:?} must not overlap header action button {open_btn_rect:?}"
        );
    }

    #[test]
    fn test_date_section_buckets() {
        let now = jiff::civil::DateTime::strptime("%Y-%m-%d %H:%M:%S", "2026-11-27 12:00:00")
            .expect("valid reference timestamp");

        assert_eq!(
            date_section_for("2026-11-27 00:01:00", now),
            Some(DateSection::Today)
        );
        assert_eq!(
            date_section_for("2026-11-26 23:59:59", now),
            Some(DateSection::Yesterday)
        );
        assert_eq!(
            date_section_for("2026-11-22 10:00:00", now),
            Some(DateSection::ThisWeek)
        );
        assert_eq!(
            date_section_for("2026-11-05 10:00:00", now),
            Some(DateSection::ThisMonth)
        );
        assert_eq!(
            date_section_for("2026-10-31 10:00:00", now),
            Some(DateSection::Older)
        );
        assert_eq!(date_section_for("not-a-timestamp", now), None);
    }

    #[test]
    fn test_format_relative_time_buckets() {
        let now = jiff::civil::DateTime::strptime("%Y-%m-%d %H:%M:%S", "2026-11-27 12:00:00")
            .expect("valid reference timestamp");

        assert_eq!(
            format_relative_time_from("2026-11-27 12:00:00", now),
            "just now"
        );
        assert_eq!(
            format_relative_time_from("2026-11-27 11:59:15", now),
            "just now"
        );
        assert_eq!(
            format_relative_time_from("2026-11-27 12:00:30", now),
            "just now"
        );
        assert_eq!(
            format_relative_time_from("2026-11-27 11:59:00", now),
            "1 minute ago"
        );
        assert_eq!(
            format_relative_time_from("2026-11-27 11:58:00", now),
            "2 minutes ago"
        );
        assert_eq!(
            format_relative_time_from("2026-11-27 11:00:00", now),
            "1 hour ago"
        );
        assert_eq!(
            format_relative_time_from("2026-11-27 07:00:00", now),
            "5 hours ago"
        );
        assert_eq!(
            format_relative_time_from("2026-11-26 12:00:00", now),
            "1 day ago"
        );
        assert_eq!(
            format_relative_time_from("2026-11-15 12:00:00", now),
            "12 days ago"
        );
        assert_eq!(
            format_relative_time_from("2026-10-25 12:00:00", now),
            "1 month ago"
        );
        assert_eq!(
            format_relative_time_from("2026-05-27 12:00:00", now),
            "6 months ago"
        );
        assert_eq!(
            format_relative_time_from("2025-11-27 12:00:00", now),
            "1 year ago"
        );
        assert_eq!(
            format_relative_time_from("2024-11-27 12:00:00", now),
            "2 years ago"
        );
        assert_eq!(
            format_relative_time_from("not-a-timestamp", now),
            "not-a-timestamp"
        );
    }
}
