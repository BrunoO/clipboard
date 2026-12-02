use super::{ClipboardApp, ContentFilter, ImageTextureCache};
use crate::db::{ClipboardItem, Database, ItemKind};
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
    Delete(i64),
    StartDrag {
        item_id: i64,
        pointer_pos: egui::Pos2,
    },
    ShowWarning(String),
}

#[derive(Clone, Copy)]
#[allow(clippy::struct_excessive_bools)]
struct ItemRenderState {
    is_selected: bool,
    shortcut_num: Option<usize>,
    should_scroll: bool,
    is_revealed: bool,
    is_dark: bool,
    is_pulse: bool,
    paste_next_enabled: bool,
    is_next_marker: bool,
    form_progress: Option<(usize, usize)>,
    is_newest_item: bool,
    is_minimal: bool,
    allow_drag: bool,
    stack_mode: super::StackMode,
    now: jiff::civil::DateTime,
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
        let preview = if next_cell.is_empty() {
            "(empty cell — advances)".to_string()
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
                        egui::RichText::new(format!("FORM {current}/{total}"))
                            .size(10.5)
                            .strong()
                            .color(text_c),
                    );
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(format!("· Next ({hotkey}): {preview}"))
                                .size(11.0)
                                .color(crate::theme::text_primary(is_dark)),
                        )
                        .truncate(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button(icons::button_icon(icons::X))
                            .on_hover_text("Exit Form Mode")
                            .clicked()
                        {
                            do_cancel = true;
                        }
                        if ui
                            .small_button("Reset")
                            .on_hover_text("Restart from cell 1")
                            .clicked()
                        {
                            do_reset = true;
                        }
                        if ui
                            .small_button("Skip")
                            .on_hover_text("Skip current cell")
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
        ui.vertical_centered(|ui| {
            ui.add_space(36.0);
            let title = if self.search_query.trim().is_empty() {
                "Nothing here yet"
            } else {
                "No matching entries"
            };
            ui.label(
                egui::RichText::new(title)
                    .size(13.0)
                    .strong()
                    .color(crate::theme::text_primary(is_dark)),
            );
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new("Copy text, code, or images to save them to your vault.")
                    .size(11.0)
                    .color(crate::theme::text_secondary(is_dark)),
            );
        });
    }

    const fn empty_state_copy(filter: ContentFilter) -> (&'static str, &'static str, &'static str) {
        match filter {
            ContentFilter::All => (
                icons::SHIELD_CHECK,
                "Your Encrypted Vault is Ready",
                "Copy text, code, colors, or screenshots in any application to securely save them here.",
            ),
            ContentFilter::Text => (
                icons::FILE_TEXT,
                "No Plain Text Clippings",
                "Text clips you copy will appear here with instant formatting tools.",
            ),
            ContentFilter::Links => (
                icons::LINK,
                "No Links Saved Yet",
                "URLs you copy will be bookmarked here with 1-click browser launch.",
            ),
            ContentFilter::Code => (
                icons::CODE,
                "No Code Snippets Found",
                "Programming snippets will be automatically highlighted with syntax colors.",
            ),
            ContentFilter::Colors => (
                icons::PALETTE,
                "No Colors Captured",
                "HEX, RGB, HSL, and CSS color codes will render as interactive enameled swatches.",
            ),
            ContentFilter::Files => (
                icons::FOLDER,
                "No Files Captured",
                "Copy files or folders in Finder or File Explorer to save references here.",
            ),
            ContentFilter::Pinned => (
                icons::PUSH_PIN,
                "No Pinned Items Yet",
                "Pin important clips, snippets, links, images, or save secrets to keep them protected from pruning and Clear All.",
            ),
            ContentFilter::Image => (
                icons::IMAGE,
                "No Images Captured",
                "Screenshots and images copied to your clipboard will be previewed here.",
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
                            Self::render_tip_chip(ui, &format!("{mod_name}+C"), "Capture", is_dark);
                            Self::render_tip_chip(
                                ui,
                                &format!("{mod_name}+1..9"),
                                "Paste",
                                is_dark,
                            );
                            Self::render_tip_chip(ui, "ESC", "Dismiss", is_dark);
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
                "Pin from Shell History…",
                12.0,
                accent,
            ))
            .corner_radius(crate::theme::pill_rounding())
            .stroke(egui::Stroke::new(1.0, accent.gamma_multiply(0.65))),
        )
        .on_hover_text(format!(
            "Search your {} history and pin reusable commands to your vault.",
            crate::platform::SHELL_HISTORY_DESCRIPTION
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
                .button(format!(
                    "Show more ({remaining} remaining — or search to filter)"
                ))
                .clicked()
            {
                self.dialogs.history_visible_limit =
                    visible_limit + super::HISTORY_VISIBLE_BATCH_STEP;
            }
        });
        ui.add_space(8.0);
    }

    fn render_items_scroll_area(
        &mut self,
        ui: &mut egui::Ui,
        filtered_indices: &[usize],
        ctx: &egui::Context,
        is_dark: bool,
    ) {
        let should_scroll_selected = self.scroll_to_selected;
        self.scroll_to_selected = false;
        let should_scroll_marker = self.paste_stack.scroll_to_marker;
        self.paste_stack.scroll_to_marker = false;
        let paste_next_enabled = self.settings.active_paste_next_hotkey().is_some();
        let paste_next_badge = self.settings.paste_next_hotkey_badge().to_string();
        let next_marker_id = self.paste_stack.next_marker;
        let form_queue_active = self
            .paste_stack
            .form_queue_status()
            .map(|(id, current, total, _)| (id, current, total));
        let stack_mode = self.paste_stack.mode;
        let newest_item_id = self.full_history_ids().first().copied();
        let now = jiff::ZonedDateTime::now().datetime();
        // Cap fresh PNG decodes per frame so summoning a history with many images stays snappy.
        let mut image_decode_budget: usize = 2;

        let is_minimal = self.is_minimal_ui();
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

                for (slot, &idx) in filtered_indices[..visible_count].iter().enumerate() {
                    let Some(item) = self.items.get(idx) else {
                        continue;
                    };
                    let is_selected = slot == self.selected_index;
                    let is_next_marker = next_marker_id == Some(item.id);
                    let form_progress = form_queue_active.and_then(|(id, current, total)| {
                        (id == item.id).then_some((current, total))
                    });
                    let allow_drag = crate::platform::native_drag_supported()
                        && !self.window_state.drag_dispatched_for_press
                        && !crate::platform::is_native_drag_active();
                    let state = ItemRenderState {
                        is_selected,
                        shortcut_num: (slot < 9).then_some(slot + 1),
                        should_scroll: (is_selected && should_scroll_selected)
                            || (is_next_marker && should_scroll_marker),
                        is_revealed: self.revealed_secrets.contains(&item.id),
                        is_dark,
                        is_pulse: self.copied_item_pulse.as_ref().is_some_and(|(id, at)| {
                            *id == item.id && at.elapsed() < Duration::from_millis(600)
                        }),
                        paste_next_enabled,
                        is_next_marker,
                        form_progress,
                        is_newest_item: newest_item_id == Some(item.id),
                        is_minimal,
                        allow_drag,
                        stack_mode,
                        now,
                    };

                    let (item_action, clicked) = Self::render_clipboard_item(
                        ui,
                        item,
                        &self.db,
                        &mut self.texture_cache,
                        &mut image_decode_budget,
                        ctx,
                        &paste_next_badge,
                        Some(&self.script_registry),
                        state,
                    );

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

    pub(super) fn dispatch_item_action(&mut self, action: ItemAction, ctx: &egui::Context) {
        match action {
            ItemAction::CopyText(content) => self.copy_text_to_clipboard(&content, ctx),
            ItemAction::CopySecret(secret) => self.copy_secret_to_clipboard(&secret, ctx),
            ItemAction::CopyTransformed {
                content,
                toast,
                is_secret,
            } => {
                self.copy_transformed_to_clipboard(&content, &toast, is_secret, ctx);
            }
            ItemAction::CopyColor(val, name) => {
                self.copy_text_to_clipboard(&val, ctx);
                self.show_toast(&format!("{} Copied {name}: {val}", icons::CHECK));
            }
            ItemAction::CopyImage(id) => self.copy_image_by_id(id, ctx),
            ItemAction::CopyFiles(serialized) => self.copy_files_to_clipboard(&serialized, ctx),
            ItemAction::StartDrag {
                item_id,
                pointer_pos,
            } => self.start_item_drag(item_id, pointer_pos, ctx),
            ItemAction::ExtractTextFromImage(id) => self.start_image_ocr(id, ctx),
            ItemAction::RunImageScript {
                item_id,
                script_filename,
            } => self.run_image_script(item_id, &script_filename, ctx),
            ItemAction::OpenBrowser(url) => self.open_url_in_browser(&url),
            ItemAction::ToggleSecret(id, make_secret) => {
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
                    format!("{} Marked entry as Secret (masked).", icons::LOCK)
                } else {
                    format!("{} Unmarked entry as Secret.", icons::LOCK_OPEN)
                };
                self.show_toast(&msg);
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
                        format!("{} Item pinned.", icons::PUSH_PIN)
                    } else {
                        format!("{} Item unpinned.", icons::PUSH_PIN)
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
            ItemAction::Delete(id) => {
                let ids_before = self.full_history_ids();
                if let Err(error) = self.db.delete(id) {
                    self.report_db_write_failure("delete entry", &error);
                    return;
                }
                let ids_after = self.full_history_ids();
                self.paste_stack
                    .on_entry_deleted(id, &ids_before, &ids_after);
                self.revealed_secrets.remove(&id);
                self.texture_cache.remove(id);
                self.refresh_items();
                self.show_toast(&format!("{} Entry deleted.", icons::TRASH));
            }
            ItemAction::ShowWarning(msg) => self.show_warning_toast(&msg),
            ItemAction::None => {}
        }
    }

    fn open_url_in_browser(&mut self, raw_url: &str) {
        let Some(safe_url) = sanitize_browser_url(raw_url) else {
            self.show_warning_toast(&format!(
                "{} Blocked invalid or unsupported URL scheme.",
                icons::WARNING
            ));
            return;
        };
        if let Err(e) = webbrowser::open(&safe_url) {
            eprintln!("Failed to open link in browser: {e}");
            self.show_warning_toast(&format!("{} Failed to open browser.", icons::WARNING));
        } else {
            self.show_toast(&format!(
                "{} Opened in default browser!",
                icons::ARROW_SQUARE_OUT
            ));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_item_card_inner(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        db: &Database,
        texture_cache: &mut ImageTextureCache,
        image_decode_budget: &mut usize,
        ctx: &egui::Context,
        paste_next_badge: &str,
        scripts: Option<&crate::script::ScriptRegistry>,
        state: ItemRenderState,
    ) -> ItemAction {
        let mut action =
            Self::render_item_header_with_stack(ui, item, paste_next_badge, scripts, state);

        ui.add_space(if state.is_minimal { 1.0 } else { 2.0 });

        let content_action = match item.kind {
            ItemKind::Text => {
                Self::render_text_content(ui, &item.content, state.is_dark);
                ItemAction::None
            }
            ItemKind::Url => Self::render_url_content(ui, &item.content, state.is_dark),
            ItemKind::Code => Self::render_code_content(ui, item, state.is_dark),
            ItemKind::Color => Self::render_color_content(ui, item, state.is_dark),
            ItemKind::Secret => {
                Self::render_secret_content(ui, &item.content, state.is_revealed, state.is_dark);
                ItemAction::None
            }
            ItemKind::Image => {
                Self::render_image_content(
                    ui,
                    item,
                    db,
                    texture_cache,
                    image_decode_budget,
                    ctx,
                    state.is_dark,
                );
                ItemAction::None
            }
            ItemKind::Files => {
                Self::render_files_content(ui, item, state.is_dark, state.is_minimal);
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
            ui.label(
                egui::RichText::new(notes)
                    .size(11.0)
                    .color(crate::theme::text_secondary(state.is_dark)),
            );
        }

        action
    }

    fn render_paste_next_menu_items(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        state: ItemRenderState,
    ) -> ItemAction {
        if !state.paste_next_enabled || item.kind == ItemKind::Files {
            return ItemAction::None;
        }
        let mut action = ItemAction::None;
        let dir_arrow = if state.is_newest_item { "↓" } else { "↑" };
        let shortcut_hint = format!("{}+Shift+M", crate::platform::PRIMARY_MODIFIER_NAME);
        if ui
            .button(format!(
                "{dir_arrow} Paste next from here ({shortcut_hint})"
            ))
            .clicked()
        {
            action = ItemAction::SetPasteNextMarker(item.id);
            ui.close();
        }
        if let Some(cells) = crate::transform::extract_form_mode_cells(item) {
            let count = cells.len();
            if ui
                .button(format!(
                    "{} Form Mode: Queue {count} cells for Paste Next",
                    icons::STACK
                ))
                .on_hover_text(
                    "Paste each spreadsheet cell one-by-one using Paste Next (empty cells advance without pasting)",
                )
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
        state: ItemRenderState,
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
        state: ItemRenderState,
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

        if state.is_pulse {
            ui.painter().rect_stroke(
                card_rect,
                rounding,
                egui::Stroke::new(2.0, crate::theme::success_color(state.is_dark)),
                egui::StrokeKind::Inside,
            );
            ui.ctx().request_repaint();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_clipboard_item(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        db: &Database,
        texture_cache: &mut ImageTextureCache,
        image_decode_budget: &mut usize,
        ctx: &egui::Context,
        paste_next_badge: &str,
        scripts: Option<&crate::script::ScriptRegistry>,
        state: ItemRenderState,
    ) -> (ItemAction, bool) {
        const DRAG_THRESHOLD_PX: f32 = 6.0;

        let stroke = crate::theme::card_stroke(state.is_dark, state.is_selected);
        let fill = crate::theme::card_fill(state.is_dark, state.is_selected);
        let rounding = crate::theme::card_rounding();
        let shadow = crate::theme::card_shadow(state.is_dark, state.is_selected);
        let card_margin = if state.is_minimal {
            egui::Margin::symmetric(8, 5)
        } else {
            egui::Margin::same(8)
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
                        Self::render_item_card_inner(
                            ui,
                            item,
                            db,
                            texture_cache,
                            image_decode_budget,
                            ctx,
                            paste_next_badge,
                            scripts,
                            state,
                        )
                    })
                    .inner
            },
        );

        let mut action = scope_resp.inner;
        let card_resp = scope_resp.response;

        if state.should_scroll {
            card_resp.scroll_to_me(Some(egui::Align::Center));
        }

        let context_action = Self::attach_card_context_menu(&card_resp, item, scripts, state);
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
            let drag_pos = ctx.input(|i| {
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

    fn render_badge_meta(
        ui: &mut egui::Ui,
        meta: Option<&str>,
        created_at: &str,
        is_dark: bool,
        now: jiff::civil::DateTime,
    ) {
        if let Some(meta_text) = meta.filter(|s| !s.is_empty()) {
            if ui.available_width() > 0.0 {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(meta_text)
                            .size(10.0_f32)
                            .color(crate::theme::text_secondary(is_dark)),
                    )
                    .truncate(),
                );
            }
        }

        let relative = format_relative_time_from(created_at, now);
        let ts_text = egui::RichText::new(format!("• {relative}"))
            .size(10.0_f32)
            .color(crate::theme::text_secondary(is_dark));
        let galley = egui::WidgetText::from(ts_text).into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Body,
        );
        if galley.size().x <= ui.available_width() {
            ui.add(egui::Label::new(galley).selectable(false))
                .on_hover_text(created_at);
        }
    }

    fn render_text_badge(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        is_dark: bool,
        now: jiff::civil::DateTime,
    ) {
        let embedded = item.embedded_colors();
        let color_hint = match embedded.len() {
            0 => None,
            1 => Some(format!("• {} 1 color", icons::PALETTE)),
            n => Some(format!("• {} {n} colors", icons::PALETTE)),
        };
        let (text_c, bg_c, stroke_c) = crate::theme::category_pill_colors(is_dark, ItemKind::Text);
        crate::theme::render_pill_tag(ui, icons::FILE_TEXT, "Text", text_c, bg_c, stroke_c);
        Self::render_badge_meta(ui, color_hint.as_deref(), &item.created_at, is_dark, now);
    }

    fn render_url_badge(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        is_dark: bool,
        now: jiff::civil::DateTime,
    ) {
        let host = item.url_host().unwrap_or_else(|| "link".to_string());
        let (text_c, bg_c, stroke_c) = crate::theme::category_pill_colors(is_dark, ItemKind::Url);
        crate::theme::render_pill_tag(ui, icons::LINK, "Link", text_c, bg_c, stroke_c);
        let meta = format!("• {host}");
        Self::render_badge_meta(ui, Some(&meta), &item.created_at, is_dark, now);
    }

    fn render_code_badge(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        is_dark: bool,
        now: jiff::civil::DateTime,
    ) {
        let (icon, lang_name) = item
            .code_language()
            .map_or((icons::CODE, "Code"), |l| (l.icon(), l.name()));
        let line_count = item.content.lines().count();
        let embedded = item.embedded_colors();
        let color_hint = match embedded.len() {
            0 => String::new(),
            1 => format!(" • {} 1 color", icons::PALETTE),
            n => format!(" • {} {n} colors", icons::PALETTE),
        };
        let (text_c, bg_c, stroke_c) = crate::theme::category_pill_colors(is_dark, ItemKind::Code);
        crate::theme::render_pill_tag(ui, icon, lang_name, text_c, bg_c, stroke_c);
        let meta = format!("• {line_count} lines{color_hint}");
        Self::render_badge_meta(ui, Some(&meta), &item.created_at, is_dark, now);
    }

    fn render_color_badge(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        is_dark: bool,
        now: jiff::civil::DateTime,
    ) {
        let hex = item
            .parsed_color()
            .map_or_else(|| item.content.clone(), crate::color::ParsedColor::to_hex);
        let (text_c, bg_c, stroke_c) = crate::theme::category_pill_colors(is_dark, ItemKind::Color);
        crate::theme::render_pill_tag(ui, icons::PALETTE, "Color", text_c, bg_c, stroke_c);
        let meta = format!("• {hex}");
        Self::render_badge_meta(ui, Some(&meta), &item.created_at, is_dark, now);
    }

    fn render_secret_badge(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        is_dark: bool,
        now: jiff::civil::DateTime,
    ) {
        let (text_c, bg_c, stroke_c) =
            crate::theme::category_pill_colors(is_dark, ItemKind::Secret);
        crate::theme::render_pill_tag(ui, icons::LOCK, "Secret", text_c, bg_c, stroke_c);
        Self::render_badge_meta(ui, None, &item.created_at, is_dark, now);
    }

    fn render_image_badge(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        is_dark: bool,
        now: jiff::civil::DateTime,
    ) {
        let dims = match (item.width, item.height) {
            (Some(w), Some(h)) => format!("Image ({w}x{h})"),
            _ => "Image".to_string(),
        };
        let (text_c, bg_c, stroke_c) = crate::theme::category_pill_colors(is_dark, ItemKind::Image);
        crate::theme::render_pill_tag(ui, icons::IMAGE, &dims, text_c, bg_c, stroke_c);
        Self::render_badge_meta(ui, None, &item.created_at, is_dark, now);
    }

    fn render_files_badge(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        is_dark: bool,
        now: jiff::civil::DateTime,
    ) {
        let count = item.file_refs().len();
        let meta = if count == 1 {
            "• 1 item".to_string()
        } else {
            format!("• {count} items")
        };
        let (text_c, bg_c, stroke_c) = crate::theme::category_pill_colors(is_dark, ItemKind::Files);
        crate::theme::render_pill_tag(ui, icons::FOLDER, "Files", text_c, bg_c, stroke_c);
        Self::render_badge_meta(ui, Some(&meta), &item.created_at, is_dark, now);
    }

    fn render_item_badge(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        is_dark: bool,
        now: jiff::civil::DateTime,
    ) {
        match item.kind {
            ItemKind::Text => Self::render_text_badge(ui, item, is_dark, now),
            ItemKind::Url => Self::render_url_badge(ui, item, is_dark, now),
            ItemKind::Code => Self::render_code_badge(ui, item, is_dark, now),
            ItemKind::Color => Self::render_color_badge(ui, item, is_dark, now),
            ItemKind::Files => Self::render_files_badge(ui, item, is_dark, now),
            ItemKind::Secret => Self::render_secret_badge(ui, item, is_dark, now),
            ItemKind::Image => Self::render_image_badge(ui, item, is_dark, now),
        }
    }

    #[cfg(test)]
    fn render_item_header(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        shortcut_num: Option<usize>,
        is_selected: bool,
        is_revealed: bool,
        is_dark: bool,
        now: jiff::civil::DateTime,
    ) -> ItemAction {
        Self::render_item_header_with_stack(
            ui,
            item,
            "",
            None,
            ItemRenderState {
                is_selected,
                shortcut_num,
                should_scroll: false,
                is_revealed,
                is_dark,
                is_pulse: false,
                paste_next_enabled: false,
                is_next_marker: false,
                form_progress: None,
                is_newest_item: false,
                is_minimal: false,
                allow_drag: false,
                stack_mode: super::StackMode::Lifo,
                now,
            },
        )
    }

    fn render_form_progress_pill(
        ui: &mut egui::Ui,
        current: usize,
        total: usize,
        hotkey_badge: &str,
        is_dark: bool,
    ) {
        let (text_c, bg_c, stroke_c) = crate::theme::paste_stack_pill_colors(is_dark, true);
        let tip = format!(
            "Form Mode active ({current}/{total}) — press {hotkey_badge} to paste cells sequentially"
        );
        egui::Frame::new()
            .corner_radius(crate::theme::pill_rounding())
            .fill(bg_c)
            .stroke(egui::Stroke::new(1.0, stroke_c))
            .inner_margin(egui::Margin::symmetric(6, 2))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new(format!("FORM {current}/{total}"))
                        .size(9.5_f32)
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
        let (label, tip) = if is_fifo {
            (
                "↑ NEXT",
                format!(
                    "Next to paste with {hotkey_badge} — pasting upward (oldest → newest, then back to LIFO)"
                ),
            )
        } else {
            (
                "↓ NEXT",
                format!("Next to paste with {hotkey_badge} — pasting downward (newest → oldest)"),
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
                        .size(9.5_f32)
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
        state: ItemRenderState,
    ) {
        if item.is_pinned {
            ui.label(
                egui::RichText::new(icons::PUSH_PIN)
                    .size(12.0)
                    .color(crate::theme::warning_color(state.is_dark)),
            )
            .on_hover_text("Pinned (protected from pruning & Clear All)");
        }

        if state.is_minimal && !state.is_selected && item.kind == ItemKind::Secret {
            ui.label(
                egui::RichText::new(icons::LOCK)
                    .size(11.5)
                    .color(crate::theme::warning_color(state.is_dark)),
            )
            .on_hover_text("Masked secret");
        }

        if let Some(label) = item.label.as_deref() {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(label)
                        .size(if state.is_minimal { 12.0 } else { 13.5 })
                        .strong()
                        .color(crate::theme::text_primary(state.is_dark)),
                )
                .truncate(),
            );
            ui.add_space(4.0);
        }

        if !state.is_minimal || state.is_selected {
            Self::render_item_badge(ui, item, state.is_dark, state.now);
        }
    }

    fn render_item_header_with_stack(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        paste_next_badge: &str,
        scripts: Option<&crate::script::ScriptRegistry>,
        state: ItemRenderState,
    ) -> ItemAction {
        let mut action = ItemAction::None;

        ui.horizontal(|ui| {
            // Lay out right-aligned actions first so the left-aligned badge/metadata
            // receives the exact remaining width and can hide the timestamp when
            // dynamic action buttons would otherwise overlap it.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(num) = state.shortcut_num {
                    Self::render_shortcut_badge(ui, num, state.is_selected, state.is_dark);
                }

                if let Some((current, total)) = state.form_progress {
                    Self::render_form_progress_pill(
                        ui,
                        current,
                        total,
                        paste_next_badge,
                        state.is_dark,
                    );
                } else if state.paste_next_enabled && state.is_next_marker {
                    Self::render_next_marker_pill(
                        ui,
                        state.stack_mode,
                        paste_next_badge,
                        state.is_dark,
                    );
                }

                action = Self::render_item_header_actions(ui, item, scripts, state);

                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    Self::render_item_header_left_meta(ui, item, state);
                });
            });
        });

        action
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
                        .size(9.5_f32)
                        .color(text_c)
                        .strong(),
                );
            });
    }

    fn render_item_header_actions(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        scripts: Option<&crate::script::ScriptRegistry>,
        state: ItemRenderState,
    ) -> ItemAction {
        let mut action = ItemAction::None;

        let mut overflow_action = ItemAction::None;
        ui.menu_button("⋯", |ui| {
            let paste_act = Self::render_paste_next_menu_items(ui, item, state);
            if !matches!(paste_act, ItemAction::None) {
                overflow_action = paste_act;
            }
            let menu_action =
                Self::render_card_transform_menu(ui, item, state.is_revealed, scripts);
            if !matches!(menu_action, ItemAction::None) {
                overflow_action = menu_action;
            }
        });
        if !matches!(overflow_action, ItemAction::None) {
            action = overflow_action;
        }

        let eye_action = Self::render_secret_reveal_button(ui, item, state.is_revealed);
        if !matches!(eye_action, ItemAction::None) {
            action = eye_action;
        }

        if state.is_minimal {
            return action;
        }

        let marker_action = Self::render_paste_next_hover_button(ui, item, state);
        if !matches!(marker_action, ItemAction::None) {
            action = marker_action;
        }

        if !state.is_selected {
            return action;
        }

        if ui
            .small_button(icons::button_icon(icons::TRASH))
            .on_hover_text("Delete entry (Delete or Cmd+Backspace)")
            .clicked()
        {
            action = ItemAction::Delete(item.id);
        }

        let lock_action = Self::render_secret_toggle_button(ui, item);
        if !matches!(lock_action, ItemAction::None) {
            action = lock_action;
        }

        if ui
            .small_button(icons::button_icon(icons::PENCIL))
            .on_hover_text("Edit annotation (F2)")
            .clicked()
        {
            action = ItemAction::EditAnnotation(item.id);
        }

        let pin_tip = if item.is_pinned {
            "Unpin item"
        } else {
            "Pin item (keep from pruning & Clear All)"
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

        if ui
            .small_button(format!("{} Copy", icons::COPY))
            .on_hover_text("Copy back to clipboard (Enter)")
            .clicked()
        {
            action = Self::item_copy_action(item);
        }

        let extra_action = Self::render_kind_extra_buttons(ui, item);
        if !matches!(extra_action, ItemAction::None) {
            action = extra_action;
        }

        action
    }

    fn render_paste_next_hover_button(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        state: ItemRenderState,
    ) -> ItemAction {
        let show_quick_actions = state.is_selected || ui.rect_contains_pointer(ui.max_rect());
        if item.kind == ItemKind::Files
            || !(state.paste_next_enabled && !state.is_next_marker && show_quick_actions)
        {
            return ItemAction::None;
        }
        let is_fifo_target = !state.is_newest_item;
        let (text_c, bg_c, stroke_c) =
            crate::theme::paste_stack_pill_colors(state.is_dark, is_fifo_target);
        let (arrow, tip) = if state.is_newest_item {
            (
                "↓",
                format!(
                    "Paste next from here — LIFO ({}+Shift+M)",
                    crate::platform::PRIMARY_MODIFIER_NAME
                ),
            )
        } else {
            (
                "↑",
                format!(
                    "Paste next from here — FIFO ({}+Shift+M)",
                    crate::platform::PRIMARY_MODIFIER_NAME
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

    fn render_secret_reveal_button(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        is_revealed: bool,
    ) -> ItemAction {
        if item.kind == ItemKind::Secret {
            let (eye_icon, eye_tip) = if is_revealed {
                (icons::EYE_SLASH, "Mask secret")
            } else {
                (icons::EYE, "Reveal secret")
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

    fn render_secret_toggle_button(ui: &mut egui::Ui, item: &ClipboardItem) -> ItemAction {
        if !matches!(item.kind, ItemKind::Image | ItemKind::Files) {
            let is_secret = item.kind == ItemKind::Secret;
            let (lock_icon, lock_tip) = if is_secret {
                (
                    icons::LOCK_OPEN,
                    format!(
                        "Unmark as Secret ({}+L)",
                        crate::platform::PRIMARY_MODIFIER_NAME
                    ),
                )
            } else {
                (
                    icons::LOCK,
                    format!(
                        "Mask as Secret (hide content & auto-clear on copy, {}+L)",
                        crate::platform::PRIMARY_MODIFIER_NAME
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

    fn item_copy_action(item: &ClipboardItem) -> ItemAction {
        match item.kind {
            ItemKind::Text | ItemKind::Url | ItemKind::Code | ItemKind::Color => {
                ItemAction::CopyText(item.content.clone())
            }
            ItemKind::Secret => ItemAction::CopySecret(item.content.clone()),
            ItemKind::Image => ItemAction::CopyImage(item.id),
            ItemKind::Files => ItemAction::CopyFiles(item.content.clone()),
        }
    }

    fn render_kind_extra_buttons(ui: &mut egui::Ui, item: &ClipboardItem) -> ItemAction {
        let mut action = if item.kind == ItemKind::Url
            && ui
                .small_button(format!("{} Open", icons::ARROW_SQUARE_OUT))
                .on_hover_text("Open link in default browser")
                .clicked()
        {
            ItemAction::OpenBrowser(item.content.trim().to_string())
        } else {
            ItemAction::None
        };

        if item.code_language() == Some(crate::code::CodeLanguage::Json) {
            if let Some(pretty) = crate::code::format_json(&item.content) {
                if ui
                    .small_button(format!("{} Prettify", icons::BRACKETS_CURLY))
                    .on_hover_text("Copy formatted JSON with indentation")
                    .clicked()
                {
                    action = ItemAction::CopyTransformed {
                        content: pretty,
                        toast: format!("{} Copied formatted JSON to clipboard!", icons::CHECK),
                        is_secret: item.kind == ItemKind::Secret,
                    };
                }
            }
        }

        if crate::transform::has_strippable_formatting(item)
            && ui
                .small_button(format!("{} Raw", icons::FILE_TEXT))
                .on_hover_text(
                    "Copy stripped plain text (no HTML, Markdown, or ANSI formatting, Shift+Enter)",
                )
                .clicked()
        {
            let raw = crate::transform::strip_source_formatting(&item.content);
            action = ItemAction::CopyTransformed {
                content: raw,
                toast: format!("{} Copied raw plain text to clipboard!", icons::CHECK),
                is_secret: item.kind == ItemKind::Secret,
            };
        }

        if item.kind == ItemKind::Image
            && crate::platform::supports_image_ocr()
            && ui
                .small_button(format!("{} Extract Text", icons::FILE_TEXT))
                .on_hover_text("Extract text from image using on-device OCR")
                .clicked()
        {
            action = ItemAction::ExtractTextFromImage(item.id);
        }

        action
    }

    fn render_card_transform_menu(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        is_revealed: bool,
        scripts: Option<&crate::script::ScriptRegistry>,
    ) -> ItemAction {
        let mut action = ItemAction::None;

        let image_action = Self::render_transform_menu_image_section(ui, item, scripts);
        if !matches!(image_action, ItemAction::None) {
            action = image_action;
        }

        let transform_action =
            Self::render_transform_menu_text_sections(ui, item, is_revealed, scripts);
        if !matches!(transform_action, ItemAction::None) {
            action = transform_action;
        }

        let security_action = Self::render_transform_menu_security_section(ui, item, is_revealed);
        if !matches!(security_action, ItemAction::None) {
            action = security_action;
        }

        let footer_action = Self::render_transform_menu_footer_actions(ui, item);
        if !matches!(footer_action, ItemAction::None) {
            action = footer_action;
        }

        action
    }

    fn render_transform_menu_image_section(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        scripts: Option<&crate::script::ScriptRegistry>,
    ) -> ItemAction {
        if item.kind != ItemKind::Image {
            return ItemAction::None;
        }

        let mut action = ItemAction::None;
        let mut rendered_any = false;

        if crate::platform::supports_image_ocr() {
            rendered_any = true;
            if ui
                .button(format!("{} Extract Text", icons::FILE_TEXT))
                .on_hover_text("Extract text from image using on-device OCR")
                .clicked()
            {
                ui.close();
                action = ItemAction::ExtractTextFromImage(item.id);
            }
        }

        let image_scripts: Vec<&crate::script::CustomScript> = scripts
            .map(|reg| {
                reg.scripts()
                    .iter()
                    .filter(|s| {
                        s.target == crate::script::ScriptTarget::Image && reg.applies_to(s, item)
                    })
                    .collect()
            })
            .unwrap_or_default();

        if !image_scripts.is_empty() {
            rendered_any = true;
            ui.menu_button("Image Scripts", |ui| {
                for script in image_scripts {
                    let resp = ui.button(format!("{} {}", icons::CODE, script.name));
                    let clicked = resp.clicked();
                    resp.on_hover_ui(|ui| {
                        ui.set_max_width(320.0);
                        ui.label(&script.tooltip);
                        ui.label(
                            egui::RichText::new(format!("Rhai image script · {}", script.filename))
                                .small()
                                .weak(),
                        );
                    });
                    if clicked {
                        ui.close();
                        action = ItemAction::RunImageScript {
                            item_id: item.id,
                            script_filename: script.filename.clone(),
                        };
                    }
                }
            });
        }

        if rendered_any {
            ui.separator();
        }
        action
    }

    fn render_transform_menu_text_sections(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        is_revealed: bool,
        scripts: Option<&crate::script::ScriptRegistry>,
    ) -> ItemAction {
        if matches!(item.kind, ItemKind::Image | ItemKind::Files) {
            return ItemAction::None;
        }

        let mut action = ItemAction::None;
        let applicable: Vec<crate::transform::TextTransform> = crate::transform::TextTransform::ALL
            .iter()
            .copied()
            .filter(|t| t.applies_to(item))
            .collect();

        let categories = [
            crate::transform::TransformCategory::AiPrompt,
            crate::transform::TransformCategory::Excel,
            crate::transform::TransformCategory::Cleanup,
            crate::transform::TransformCategory::Case,
            crate::transform::TransformCategory::Lines,
            crate::transform::TransformCategory::Developer,
            crate::transform::TransformCategory::Url,
            crate::transform::TransformCategory::Custom,
        ];

        for cat in categories {
            let cat_action = Self::render_transform_menu_category(
                ui,
                item,
                &applicable,
                scripts,
                cat,
                is_revealed,
            );
            if !matches!(cat_action, ItemAction::None) {
                action = cat_action;
            }
        }

        ui.separator();
        action
    }

    fn render_transform_menu_category(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        applicable: &[crate::transform::TextTransform],
        scripts: Option<&crate::script::ScriptRegistry>,
        cat: crate::transform::TransformCategory,
        is_revealed: bool,
    ) -> ItemAction {
        let cat_transforms: Vec<crate::transform::TextTransform> = applicable
            .iter()
            .copied()
            .filter(|t| t.category() == cat)
            .collect();

        let cat_scripts: Vec<&crate::script::CustomScript> = scripts
            .map(|reg| {
                reg.scripts()
                    .iter()
                    .filter(|s| s.category == cat && reg.applies_to(s, item))
                    .collect()
            })
            .unwrap_or_default();

        if cat_transforms.is_empty() && cat_scripts.is_empty() {
            return ItemAction::None;
        }

        let mut action = ItemAction::None;
        let menu_resp = ui.menu_button(cat.label(), |ui| {
            for t in &cat_transforms {
                let transform_action = Self::render_transform_menu_item(ui, item, *t, is_revealed);
                if !matches!(transform_action, ItemAction::None) {
                    action = transform_action;
                }
            }
            if !cat_transforms.is_empty() && !cat_scripts.is_empty() {
                ui.separator();
            }
            if let Some(reg) = scripts {
                for script in cat_scripts {
                    let script_action =
                        Self::render_custom_script_menu_item(ui, item, reg, script, is_revealed);
                    if !matches!(script_action, ItemAction::None) {
                        action = script_action;
                    }
                }
            }
        });
        menu_resp.response.on_hover_text(cat.tooltip());
        action
    }

    fn render_custom_script_menu_item(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        registry: &crate::script::ScriptRegistry,
        script: &crate::script::CustomScript,
        is_revealed: bool,
    ) -> ItemAction {
        const MAX_HOVER_PREVIEW_BYTES: usize = 32_768;

        let resp = ui.button(format!("{} {}", icons::CODE, script.name));
        let clicked = resp.clicked();

        resp.on_hover_ui(|ui| {
            ui.set_max_width(360.0);
            ui.label(&script.tooltip);
            ui.label(
                egui::RichText::new(format!("Rhai script · {}", script.filename))
                    .small()
                    .weak(),
            );

            if item.kind == ItemKind::Secret && !is_revealed {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new("Preview hidden while secret is masked.")
                        .small()
                        .weak()
                        .italics(),
                );
                return;
            }

            if item.content.len() > MAX_HOVER_PREVIEW_BYTES {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new("Preview omitted for large clipboard entries.")
                        .small()
                        .weak()
                        .italics(),
                );
                return;
            }

            match registry.execute(script, &item.content) {
                Ok(output) => {
                    ui.add_space(4.0);
                    ui.separator();
                    let preview = crate::transform::format_preview_snippet(&output, 6, 72);
                    ui.label(egui::RichText::new(preview).monospace().small());
                }
                Err(err) => {
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(format!("Script error: {err}"))
                            .small()
                            .italics(),
                    );
                }
            }
        });

        if !clicked {
            return ItemAction::None;
        }

        ui.close();
        match registry.execute(script, &item.content) {
            Ok(content) => ItemAction::CopyTransformed {
                toast: script.toast_success(),
                content,
                is_secret: item.kind == ItemKind::Secret,
            },
            Err(err) => ItemAction::ShowWarning(format!("Script '{}' failed: {err}", script.name)),
        }
    }

    fn render_transform_menu_item(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        t: crate::transform::TextTransform,
        is_revealed: bool,
    ) -> ItemAction {
        const MAX_HOVER_PREVIEW_BYTES: usize = 32_768;

        let resp = ui.button(t.label());
        let clicked = resp.clicked();

        resp.on_hover_ui(|ui| {
            ui.set_max_width(360.0);
            ui.label(t.tooltip());

            if item.kind == ItemKind::Secret && !is_revealed {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new("Preview hidden while secret is masked.")
                        .small()
                        .weak()
                        .italics(),
                );
                return;
            }

            if item.content.len() > MAX_HOVER_PREVIEW_BYTES {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new("Preview omitted for large clipboard entries.")
                        .small()
                        .weak()
                        .italics(),
                );
                return;
            }

            if let Ok(output) = t.apply_with_summary(&item.content) {
                if let Some(summary) = output.summary {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(summary).small().strong());
                }
                ui.add_space(4.0);
                ui.separator();
                let preview = crate::transform::format_preview_snippet(&output.text, 6, 72);
                ui.label(egui::RichText::new(preview).monospace().small());
            }
        });

        if !clicked {
            return ItemAction::None;
        }

        ui.close();
        match t.apply_with_summary(&item.content) {
            Ok(output) => ItemAction::CopyTransformed {
                toast: t.toast_for_output(output.summary.as_deref()),
                content: output.text,
                is_secret: item.kind == ItemKind::Secret,
            },
            Err(e) => ItemAction::ShowWarning(format!("Transformation failed: {e}")),
        }
    }

    fn render_transform_menu_security_section(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        is_revealed: bool,
    ) -> ItemAction {
        let mut action = ItemAction::None;

        if !matches!(item.kind, ItemKind::Image | ItemKind::Files) {
            let is_secret = item.kind == ItemKind::Secret;
            let secret_label = if is_secret {
                format!(
                    "{} Unmark as Secret ({}+L)",
                    icons::LOCK_OPEN,
                    crate::platform::PRIMARY_MODIFIER_NAME
                )
            } else {
                format!(
                    "{} Mask as Secret ({}+L)",
                    icons::LOCK,
                    crate::platform::PRIMARY_MODIFIER_NAME
                )
            };
            if ui.button(secret_label).clicked() {
                ui.close();
                action = ItemAction::ToggleSecret(item.id, !is_secret);
            }

            if is_secret {
                let reveal_label = if is_revealed {
                    format!("{} Mask Secret Content", icons::EYE_SLASH)
                } else {
                    format!("{} Reveal Secret Content", icons::EYE)
                };
                if ui.button(reveal_label).clicked() {
                    ui.close();
                    action = ItemAction::ToggleRevealSecret(item.id);
                }
            }
        }

        let pin_label = if item.is_pinned {
            format!("{} Unpin Item", icons::PUSH_PIN)
        } else {
            format!("{} Pin Item", icons::PUSH_PIN)
        };
        if ui.button(pin_label).clicked() {
            ui.close();
            action = ItemAction::TogglePin(item.id);
        }

        if ui
            .button(format!("{} Edit Annotation (F2)", icons::PENCIL))
            .clicked()
        {
            ui.close();
            action = ItemAction::EditAnnotation(item.id);
        }

        ui.separator();
        action
    }

    fn render_transform_menu_footer_actions(ui: &mut egui::Ui, item: &ClipboardItem) -> ItemAction {
        let copy_action = if ui.button(format!("{} Copy (Enter)", icons::COPY)).clicked() {
            ui.close();
            Self::item_copy_action(item)
        } else {
            ItemAction::None
        };

        if ui
            .button(format!("{} Delete Entry (Delete)", icons::TRASH))
            .clicked()
        {
            ui.close();
            ItemAction::Delete(item.id)
        } else {
            copy_action
        }
    }

    fn render_secret_content(ui: &mut egui::Ui, content: &str, is_revealed: bool, is_dark: bool) {
        let warn_c = crate::theme::warning_color(is_dark);

        let bg_fill = themed_rgba(is_dark, [36, 28, 16, 140], [254, 249, 238, 220]);
        let stroke = egui::Stroke::new(
            1.0,
            themed_rgba(is_dark, [120, 90, 40, 140], [230, 200, 140, 200]),
        );

        egui::Frame::new()
            .fill(bg_fill)
            .stroke(stroke)
            .corner_radius(6)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                if is_revealed {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!("{} Sensitive", icons::WARNING))
                                .size(10.5)
                                .color(warn_c)
                                .strong(),
                        );
                        ui.label(
                            egui::RichText::new("• Double-click to copy")
                                .size(10.0)
                                .color(crate::theme::text_secondary(is_dark)),
                        );
                    });
                    ui.add_space(4.0);

                    let display = Self::format_display_preview(content, 180);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(display)
                                .monospace()
                                .size(12.0)
                                .color(crate::theme::text_primary(is_dark)),
                        )
                        .wrap(),
                    );
                } else {
                    let char_count = content.chars().count().clamp(8, 24);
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
                        egui::RichText::new("Encrypted vault entry • Double-click to copy")
                            .size(10.0)
                            .color(crate::theme::text_secondary(is_dark)),
                    );
                }
            });
    }

    #[allow(clippy::too_many_lines)]
    fn render_code_content(ui: &mut egui::Ui, item: &ClipboardItem, is_dark: bool) -> ItemAction {
        let lang = item
            .code_language()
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
                // Mini-IDE window bar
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

                    if lang == crate::code::CodeLanguage::Json {
                        if let Some(pretty) = crate::code::format_json(&item.content) {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .small_button(format!("{} Prettify", icons::BRACKETS_CURLY))
                                        .on_hover_text("Copy formatted JSON with indentation")
                                        .clicked()
                                    {
                                        action = ItemAction::CopyTransformed {
                                            content: pretty,
                                            toast: format!(
                                                "{} Copied formatted JSON to clipboard!",
                                                icons::CHECK
                                            ),
                                            is_secret: item.kind == ItemKind::Secret,
                                        };
                                    }
                                },
                            );
                        }
                    }
                });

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

                let preview: String = item
                    .content
                    .lines()
                    .take(8)
                    .collect::<Vec<&str>>()
                    .join("\n");
                let has_more = item.content.lines().count() > 8;
                let display_text = if has_more {
                    format!("{preview}\n// ... (more lines)")
                } else {
                    preview
                };

                // Skip syntax highlighting for offscreen code cards so summoning a large history
                // stays fast; plain monospace preserves identical line height for scrolling.
                let approx_rect = egui::Rect::from_min_size(
                    ui.cursor().min,
                    egui::vec2(ui.available_width().max(1.0), 140.0),
                );
                if ui.is_rect_visible(approx_rect) {
                    let job =
                        crate::code::highlight_code(ui.ctx(), ui.style(), &display_text, lang);
                    ui.add(egui::Label::new(job));
                } else {
                    ui.add(egui::Label::new(
                        egui::RichText::new(&display_text).monospace().size(11.5),
                    ));
                }
            });

        action
    }

    fn render_color_content(ui: &mut egui::Ui, item: &ClipboardItem, is_dark: bool) -> ItemAction {
        let Some(parsed) = item.parsed_color() else {
            Self::render_text_content(ui, &item.content, is_dark);
            return ItemAction::None;
        };

        let mut action = ItemAction::None;

        ui.horizontal(|ui| {
            Self::render_color_swatch(ui, parsed);

            ui.vertical(|ui| {
                Self::render_color_hex_row(ui, parsed, is_dark);

                let btn_action = Self::render_color_format_buttons(ui, parsed, &item.content);
                if !matches!(btn_action, ItemAction::None) {
                    action = btn_action;
                }
            });
        });

        action
    }

    fn render_color_hex_row(ui: &mut egui::Ui, parsed: crate::color::ParsedColor, is_dark: bool) {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(parsed.to_hex())
                    .monospace()
                    .strong()
                    .color(crate::theme::text_primary(is_dark)),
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
        for (btn_label, value, kind_label) in [
            ("# HEX", color.to_hex(), "HEX"),
            ("RGB", color.to_rgb_string(), "RGB"),
            ("HSL", color.to_hsl_string(), "HSL"),
        ] {
            if ui
                .small_button(btn_label)
                .on_hover_text(format!("Copy {value}"))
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
                        .on_hover_text("Copy as Android/Flutter ARGB (AARRGGBB)")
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
        if parsed.a == 255 {
            ui.label(format!("Color: {}", parsed.to_hex()));
            ui.label(format!("RGB: {}", parsed.to_rgb_string()));
            ui.label(format!("HSL: {}", parsed.to_hsl_string()));
        } else {
            let opacity_pct = u32::from(parsed.a) * 100 / 255;
            ui.label(format!(
                "Left: 100% Opaque (#{:02X}{:02X}{:02X})",
                parsed.r, parsed.g, parsed.b
            ));
            ui.label(format!("Right: {opacity_pct}% Opacity over light canvas"));
            ui.label(format!("RGBA: {}", parsed.to_rgb_string()));
            ui.label(format!("HSLA: {}", parsed.to_hsl_string()));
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
                egui::RichText::new(format!("{} Colors:", icons::PALETTE))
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
                egui::CollapsingHeader::new(format!("{} more colors", colors.len() - VISIBLE))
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
                            .on_hover_text("Copy as Android/Flutter ARGB")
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
        let mut out = String::with_capacity(content.len().min(max_chars * 4));
        let mut count = 0;
        let mut truncated = false;
        for ch in content.chars() {
            // Strip invisible Unicode variation selectors and zero-width chars that
            // egui's font rasterizer renders as missing-glyph tofu boxes (□).
            if matches!(
                ch,
                '\u{FE0E}' | '\u{FE0F}' | '\u{200B}' | '\u{200D}' | '\u{FEFF}'
            ) {
                continue;
            }
            if count >= max_chars {
                truncated = true;
                break;
            }
            out.push(ch);
            count += 1;
        }
        if truncated {
            out.push_str("...");
        }
        out
    }

    fn render_url_content(ui: &mut egui::Ui, content: &str, is_dark: bool) -> ItemAction {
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

        let bg_fill = themed_rgba(is_dark, [20, 35, 60, 60], [235, 243, 255, 180]);
        let stroke = egui::Stroke::new(
            1.0,
            themed_rgba(is_dark, [40, 70, 120, 70], [180, 210, 250, 180]),
        );

        egui::Frame::new()
            .fill(bg_fill)
            .stroke(stroke)
            .corner_radius(6)
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(icons::outlined(icons::LINK).size(13.0).color(link_color));

                    ui.add(egui::Label::new(
                        egui::RichText::new(&host)
                            .size(12.5)
                            .strong()
                            .color(link_color),
                    ));

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button(format!("{} Open", icons::ARROW_SQUARE_OUT))
                            .on_hover_text("Open link in default browser")
                            .clicked()
                        {
                            action = ItemAction::OpenBrowser(trimmed.to_string());
                        }
                    });
                });

                if !path_display.is_empty() {
                    ui.add_space(2.0);
                    let display_path = Self::format_display_preview(&path_display, 120);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(display_path)
                                .size(11.0)
                                .line_height(Some(15.0))
                                .color(crate::theme::text_secondary(is_dark)),
                        )
                        .wrap(),
                    );
                }
            });

        action
    }

    fn render_text_content(ui: &mut egui::Ui, content: &str, is_dark: bool) {
        let preview = Self::format_display_preview(content, 180);

        ui.add(
            egui::Label::new(
                egui::RichText::new(preview)
                    .size(12.5)
                    .line_height(Some(17.0))
                    .color(crate::theme::text_primary(is_dark)),
            )
            .wrap(),
        );
    }

    fn image_preview_size(width: Option<u32>, height: Option<u32>) -> egui::Vec2 {
        const MAX_W: f32 = 340.0;
        const MAX_H: f32 = 160.0;
        match (width, height) {
            (Some(w), Some(h)) if w > 0 && h > 0 => {
                #[allow(clippy::cast_precision_loss)]
                let (w, h) = (w as f32, h as f32);
                let scale = (MAX_W / w).min(MAX_H / h).min(1.0);
                egui::vec2(w * scale, h * scale)
            }
            _ => egui::vec2(MAX_W, 120.0),
        }
    }

    fn render_image_content(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        db: &Database,
        texture_cache: &mut ImageTextureCache,
        image_decode_budget: &mut usize,
        ctx: &egui::Context,
        is_dark: bool,
    ) {
        let preview_size = Self::image_preview_size(item.width, item.height);
        let preview_rect = egui::Rect::from_min_size(ui.cursor().min, preview_size);
        let is_visible = ui.is_rect_visible(preview_rect);

        if !texture_cache.is_cached(item.id) {
            if !is_visible {
                // Offscreen image: reserve exact layout space without fetching or decoding PNG.
                ui.allocate_exact_size(preview_size, egui::Sense::hover());
                if let (Some(w), Some(h)) = (item.width, item.height) {
                    ui.label(
                        egui::RichText::new(format!("{w} × {h} px"))
                            .size(10.0)
                            .color(crate::theme::text_secondary(is_dark)),
                    );
                }
                return;
            }
            if *image_decode_budget == 0 {
                // Defer remaining visible image decodes to the next frame for instant first paint.
                ui.allocate_exact_size(preview_size, egui::Sense::hover());
                if let (Some(w), Some(h)) = (item.width, item.height) {
                    ui.label(
                        egui::RichText::new(format!("{w} × {h} px"))
                            .size(10.0)
                            .color(crate::theme::text_secondary(is_dark)),
                    );
                }
                ctx.request_repaint();
                return;
            }
            *image_decode_budget -= 1;
        }

        let texture = texture_cache.get_or_load(item.id, db, ctx);

        if let Some(texture) = texture {
            ui.add(egui::Image::new(texture).max_size(egui::vec2(340.0, 160.0)));

            if let (Some(w), Some(h)) = (item.width, item.height) {
                ui.label(
                    egui::RichText::new(format!("{w} × {h} px"))
                        .size(10.0)
                        .color(crate::theme::text_secondary(is_dark)),
                );
            }
        } else {
            ui.label(
                egui::RichText::new("Failed to load image preview")
                    .color(crate::theme::text_secondary(is_dark)),
            );
        }
    }

    fn render_files_content(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        is_dark: bool,
        is_minimal: bool,
    ) {
        const MAX_PREVIEW_FILES: usize = 3;

        let files = item.file_refs();
        if files.is_empty() {
            ui.label(
                egui::RichText::new("Invalid file reference entry")
                    .size(11.5)
                    .color(crate::theme::text_secondary(is_dark)),
            );
            return;
        }

        let (accent_c, _, _) = crate::theme::category_pill_colors(is_dark, ItemKind::Files);
        let text_primary = crate::theme::text_primary(is_dark);
        let text_secondary = crate::theme::text_secondary(is_dark);

        if is_minimal {
            let first = &files[0];
            let icon = if first.is_dir_hint {
                icons::FOLDER
            } else {
                icons::FILE_GENERIC
            };
            let summary = if files.len() > 1 {
                format!("{}  (+{} more)", first.display_name, files.len() - 1)
            } else {
                first.display_name.clone()
            };
            ui.horizontal(|ui| {
                ui.label(icons::outlined(icon).size(12.5).color(accent_c));
                ui.add(
                    egui::Label::new(egui::RichText::new(summary).size(12.0).color(text_primary))
                        .truncate(),
                );
            });
            return;
        }

        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for entry in files.iter().take(MAX_PREVIEW_FILES) {
                let icon = if entry.is_dir_hint {
                    icons::FOLDER
                } else {
                    icons::FILE_GENERIC
                };
                ui.horizontal(|ui| {
                    ui.label(icons::outlined(icon).size(13.0).color(accent_c));
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&entry.display_name)
                                .size(12.0)
                                .color(text_primary),
                        )
                        .truncate(),
                    );
                });
            }
            if files.len() > MAX_PREVIEW_FILES {
                let remaining = files.len() - MAX_PREVIEW_FILES;
                ui.label(
                    egui::RichText::new(format!("and {remaining} more"))
                        .size(11.0)
                        .italics()
                        .color(text_secondary),
                );
            }
        });
    }
}

const fn themed_rgba(is_dark: bool, dark: [u8; 4], light: [u8; 4]) -> egui::Color32 {
    let [r, g, b, a] = if is_dark { dark } else { light };
    egui::Color32::from_rgba_premultiplied(r, g, b, a)
}

/// Validates and normalizes a URL before passing it to the OS browser launcher.
/// Only `http` and `https` URLs with a non-empty host are permitted.
fn sanitize_browser_url(raw: &str) -> Option<String> {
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

fn format_relative_time_from(created_at: &str, now: jiff::civil::DateTime) -> String {
    let Ok(parsed) = jiff::civil::DateTime::strptime("%Y-%m-%d %H:%M:%S", created_at.trim()) else {
        return created_at.to_string();
    };

    let elapsed_secs = now.duration_since(parsed).as_secs();
    if elapsed_secs < 60 {
        return "just now".to_string();
    }

    let minutes = elapsed_secs / 60;
    if minutes < 60 {
        return if minutes == 1 {
            "1 minute ago".to_string()
        } else {
            format!("{minutes} minutes ago")
        };
    }

    let hours = minutes / 60;
    if hours < 24 {
        return if hours == 1 {
            "1 hour ago".to_string()
        } else {
            format!("{hours} hours ago")
        };
    }

    let days = hours / 24;
    if days < 30 {
        return if days == 1 {
            "1 day ago".to_string()
        } else {
            format!("{days} days ago")
        };
    }

    let months = days / 30;
    if months < 12 {
        return if months == 1 {
            "1 month ago".to_string()
        } else {
            format!("{months} months ago")
        };
    }

    let years = days / 365;
    if years <= 1 {
        "1 year ago".to_string()
    } else {
        format!("{years} years ago")
    }
}

#[cfg(test)]
mod tests {
    use super::{format_relative_time, format_relative_time_from, sanitize_browser_url};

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
    fn test_item_header_hides_timestamp_when_buttons_would_overlap() {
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

        // Narrow row with selected dynamic action buttons: timestamp must be hidden
        let narrow_selected = render_at_width(340.0, true);
        assert!(
            !narrow_selected
                .iter()
                .any(|(text, _)| text.contains(&expected_ts)),
            "Expected timestamp to be hidden on narrow selected header, got: {narrow_selected:?}"
        );

        // Same narrow width when unselected (fewer buttons): timestamp has room and is shown
        let narrow_unselected = render_at_width(340.0, false);
        assert!(
            narrow_unselected
                .iter()
                .any(|(text, _)| text.contains(&expected_ts)),
            "Expected timestamp to be visible on unselected header"
        );

        // Spacious row with selected dynamic action buttons: timestamp is shown without overlap
        let wide_selected = render_at_width(640.0, true);
        let ts_rect = wide_selected
            .iter()
            .find(|(text, _)| text.contains(&expected_ts))
            .map(|(_, rect)| *rect)
            .expect("Expected timestamp to be visible on wide selected header");
        let open_btn_rect = wide_selected
            .iter()
            .find(|(text, _)| text.contains("Open"))
            .map(|(_, rect)| *rect)
            .expect("Expected Open button on selected URL header");
        assert!(
            ts_rect.max.x <= open_btn_rect.min.x,
            "Timestamp {ts_rect:?} must not overlap dynamic action button {open_btn_rect:?}"
        );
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
