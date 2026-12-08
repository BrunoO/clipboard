//! Modal dialog state and rendering (Clear History, Keyring Info, Edit Annotation, New Secret).

use super::{settings_view, shell_history_import, ClipboardApp};
use crate::db::ClearError;
use crate::icons;
use eframe::egui;

#[allow(
    clippy::struct_excessive_bools,
    reason = "tracks independent modal dialog and hotkey-recording UI flags"
)]
#[derive(Debug, Default)]
pub(crate) struct DialogState {
    pub(crate) show_clear_confirm_dialog: bool,
    pub(crate) show_clear_image_index_confirm: bool,
    pub(crate) show_clear_source_apps_confirm: bool,
    pub(crate) show_keyring_explanation: bool,
    pub(crate) recording_toggle_hotkey: bool,
    pub(crate) manual_toggle_hotkey_edit: bool,
    pub(crate) pending_toggle_hotkey: String,
    pub(crate) recording_paste_next_hotkey: bool,
    pub(crate) manual_paste_next_hotkey_edit: bool,
    pub(crate) pending_paste_next_hotkey: String,
    pub(crate) recording_quick_transform_hotkey: bool,
    pub(crate) manual_quick_transform_hotkey_edit: bool,
    pub(crate) pending_quick_transform_hotkey: String,
    pub(crate) hotkey_conflict_error: Option<String>,
    pub(crate) hotkey_recording_hint: Option<String>,
    pub(crate) show_new_secret_dialog: bool,
    pub(crate) new_secret_label: String,
    pub(crate) new_secret_value: zeroize::Zeroizing<String>,
    pub(crate) new_secret_notes: String,
    pub(crate) new_secret_reveal: bool,
    pub(crate) editing_annotation_id: Option<i64>,
    pub(crate) annotation_label_input: String,
    pub(crate) annotation_notes_input: String,
    pub(crate) shell_history_import: shell_history_import::ShellHistoryImportState,
    pub(crate) settings_section: settings_view::SettingsSection,
    pub(crate) history_visible_limit: usize,
    pub(crate) db_size_bytes: u64,
}

impl ClipboardApp {
    pub(super) fn render_modal_backdrop(ctx: &egui::Context, id: &'static str) -> bool {
        let screen_rect = ctx.content_rect();
        let mut clicked = false;
        egui::Area::new(egui::Id::unique(id))
            .order(egui::Order::Foreground)
            .fixed_pos(screen_rect.min)
            .show(ctx, |ui| {
                let response = ui.allocate_response(screen_rect.size(), egui::Sense::click());
                ui.painter().rect_filled(
                    screen_rect,
                    0.0_f32,
                    egui::Color32::from_black_alpha(150),
                );
                clicked = response.clicked();
            });
        clicked
    }

    fn modal_window<'a>(
        title: String,
        open: &'a mut bool,
        ctx: &egui::Context,
        is_dark: bool,
        default_width: f32,
        max_width: f32,
    ) -> egui::Window<'a> {
        egui::Window::new(title)
            .open(open)
            .collapsible(false)
            .resizable(false)
            .movable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0_f32, 0.0_f32))
            .order(egui::Order::Foreground)
            .default_width(default_width)
            .max_width(max_width)
            .frame(
                egui::Frame::window(&ctx.global_style())
                    .inner_margin(egui::Margin::symmetric(16, 14))
                    .corner_radius(crate::theme::card_rounding())
                    .stroke(crate::theme::card_stroke(is_dark, false))
                    .shadow(crate::theme::card_shadow(is_dark, true)),
            )
    }

    pub(super) fn render_clear_confirm_modal(&mut self, ctx: &egui::Context, is_dark: bool) {
        if !self.dialogs.show_clear_confirm_dialog {
            return;
        }

        if Self::render_modal_backdrop(ctx, "clear_confirm_backdrop") {
            self.dialogs.show_clear_confirm_dialog = false;
        }

        let mut open = self.dialogs.show_clear_confirm_dialog;
        Self::modal_window(
            format!("{} Clear History?", icons::WARNING),
            &mut open,
            ctx,
            is_dark,
            300.0_f32,
            320.0_f32,
        )
        .show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(4.0_f32);
                ui.label(
                    egui::RichText::new("Clear all clipboard history?")
                        .color(crate::theme::text_primary(is_dark))
                        .strong()
                        .size(15.0_f32),
                );
                ui.add_space(8.0_f32);
                ui.label(
                    egui::RichText::new(
                        "This action cannot be undone. Unpinned items will be permanently erased. Pinned items are kept.",
                    )
                    .size(12.0_f32)
                    .color(crate::theme::text_secondary(is_dark)),
                );
                ui.add_space(16.0_f32);

                ui.horizontal(|ui| {
                    let btn_width = 110.0_f32;
                    let btn_height = 28.0_f32;
                    let available_width = ui.available_width();
                    let spacing =
                        btn_width.mul_add(-2.0_f32, available_width).max(0.0_f32) / 2.0_f32;
                    ui.add_space(spacing);

                    if ui
                        .add_sized([btn_width, btn_height], egui::Button::new("Cancel"))
                        .clicked()
                    {
                        self.dialogs.show_clear_confirm_dialog = false;
                    }

                    let clear_btn = egui::Button::new(
                        egui::RichText::new(format!("{} Clear All", icons::TRASH))
                            .color(egui::Color32::WHITE),
                    )
                    .fill(egui::Color32::from_rgb(220, 53, 69));

                    if ui.add_sized([btn_width, btn_height], clear_btn).clicked() {
                        match self.db.clear() {
                            Ok(()) => {
                                self.texture_cache.clear();
                                self.refresh_items();
                                self.reset_paste_stack_to_newest();
                                self.dialogs.show_clear_confirm_dialog = false;
                                self.show_toast(&format!(
                                    "{} History cleared. Pinned items kept.",
                                    icons::CHECK
                                ));
                            }
                            Err(ClearError::Delete(error)) => {
                                self.report_db_write_failure("clear history", &error);
                            }
                            Err(error @ ClearError::Compaction { .. }) => {
                                crate::logging::log_message(
                                    "ERROR",
                                    &format!("Failed to clear history: {error}"),
                                );
                                self.texture_cache.clear();
                                self.refresh_items();
                                self.reset_paste_stack_to_newest();
                                self.dialogs.show_clear_confirm_dialog = false;
                                self.show_error_toast(
                                    "History rows were removed, but secure compaction failed. Restart and clear again to purge residual data.",
                                );
                            }
                        }
                    }
                });
                ui.add_space(4.0_f32);
            });
        });

        if !open {
            self.dialogs.show_clear_confirm_dialog = false;
        }
    }

    pub(super) fn render_clear_image_index_confirm_modal(
        &mut self,
        ctx: &egui::Context,
        is_dark: bool,
    ) {
        if !self.dialogs.show_clear_image_index_confirm {
            return;
        }

        if Self::render_modal_backdrop(ctx, "clear_image_index_backdrop") {
            self.dialogs.show_clear_image_index_confirm = false;
        }

        let mut open = self.dialogs.show_clear_image_index_confirm;
        Self::modal_window(
            format!("{} Clear image index?", icons::WARNING),
            &mut open,
            ctx,
            is_dark,
            300.0_f32,
            340.0_f32,
        )
        .show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(4.0_f32);
                ui.label(
                    egui::RichText::new("Delete extracted image text?")
                        .color(crate::theme::text_primary(is_dark))
                        .strong()
                        .size(15.0_f32),
                );
                ui.add_space(8.0_f32);
                ui.label(
                    egui::RichText::new(
                        "Removes the stored OCR text and QR payloads for every image. Images stay in history and can be re-indexed; background indexing rebuilds them while it is enabled.",
                    )
                    .size(12.0_f32)
                    .color(crate::theme::text_secondary(is_dark)),
                );
                ui.add_space(16.0_f32);

                ui.horizontal(|ui| {
                    let btn_width = 110.0_f32;
                    let btn_height = 28.0_f32;
                    let available_width = ui.available_width();
                    let spacing =
                        btn_width.mul_add(-2.0_f32, available_width).max(0.0_f32) / 2.0_f32;
                    ui.add_space(spacing);

                    if ui
                        .add_sized([btn_width, btn_height], egui::Button::new("Cancel"))
                        .clicked()
                    {
                        self.dialogs.show_clear_image_index_confirm = false;
                    }

                    let clear_btn = egui::Button::new(
                        egui::RichText::new(format!("{} Clear", icons::TRASH))
                            .color(egui::Color32::WHITE),
                    )
                    .fill(egui::Color32::from_rgb(220, 53, 69));

                    if ui.add_sized([btn_width, btn_height], clear_btn).clicked() {
                        match self.db.clear_image_index() {
                            Ok(_) => {
                                self.qr_scan_results.clear();
                                self.refresh_items();
                                self.dialogs.show_clear_image_index_confirm = false;
                                self.show_toast(&format!(
                                    "{} Image index cleared.",
                                    icons::CHECK
                                ));
                            }
                            Err(error) => {
                                self.report_db_write_failure("clear the image index", &error);
                            }
                        }
                    }
                });
                ui.add_space(4.0_f32);
            });
        });

        if !open {
            self.dialogs.show_clear_image_index_confirm = false;
        }
    }

    pub(super) fn render_clear_source_apps_confirm_modal(
        &mut self,
        ctx: &egui::Context,
        is_dark: bool,
    ) {
        if !self.dialogs.show_clear_source_apps_confirm {
            return;
        }

        if Self::render_modal_backdrop(ctx, "clear_source_apps_backdrop") {
            self.dialogs.show_clear_source_apps_confirm = false;
        }

        let mut open = self.dialogs.show_clear_source_apps_confirm;
        Self::modal_window(
            format!("{} Clear stored source apps?", icons::WARNING),
            &mut open,
            ctx,
            is_dark,
            300.0_f32,
            340.0_f32,
        )
        .show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(4.0_f32);
                ui.label(
                    egui::RichText::new("Remove the recorded source app?")
                        .color(crate::theme::text_primary(is_dark))
                        .strong()
                        .size(15.0_f32),
                );
                ui.add_space(8.0_f32);
                ui.label(
                    egui::RichText::new(
                        "Removes the recorded application name from every history entry. Items and their contents stay untouched; new captures keep recording if the toggle is on.",
                    )
                    .size(12.0_f32)
                    .color(crate::theme::text_secondary(is_dark)),
                );
                ui.add_space(16.0_f32);

                ui.horizontal(|ui| {
                    let btn_width = 110.0_f32;
                    let btn_height = 28.0_f32;
                    let available_width = ui.available_width();
                    let spacing =
                        btn_width.mul_add(-2.0_f32, available_width).max(0.0_f32) / 2.0_f32;
                    ui.add_space(spacing);

                    if ui
                        .add_sized([btn_width, btn_height], egui::Button::new("Cancel"))
                        .clicked()
                    {
                        self.dialogs.show_clear_source_apps_confirm = false;
                    }

                    let clear_btn = egui::Button::new(
                        egui::RichText::new(format!("{} Clear", icons::TRASH))
                            .color(egui::Color32::WHITE),
                    )
                    .fill(egui::Color32::from_rgb(220, 53, 69));

                    if ui.add_sized([btn_width, btn_height], clear_btn).clicked() {
                        match self.db.clear_source_apps() {
                            Ok(_) => {
                                self.refresh_items();
                                self.dialogs.show_clear_source_apps_confirm = false;
                                self.show_toast(&format!(
                                    "{} Stored source apps cleared.",
                                    icons::CHECK
                                ));
                            }
                            Err(error) => {
                                self.report_db_write_failure("clear stored source apps", &error);
                            }
                        }
                    }
                });
                ui.add_space(4.0_f32);
            });
        });

        if !open {
            self.dialogs.show_clear_source_apps_confirm = false;
        }
    }

    pub(super) fn render_keyring_explanation_modal(&mut self, ctx: &egui::Context, is_dark: bool) {
        if !self.dialogs.show_keyring_explanation {
            return;
        }

        if Self::render_modal_backdrop(ctx, "keyring_explanation_backdrop") {
            // Allow dismissing by clicking the backdrop.
            self.dialogs.show_keyring_explanation = false;
            self.settings.keyring_explanation_shown = true;
            self.persist_settings();
        }

        let (title_icon, title, heading, body) =
            Self::keyring_explanation_copy(self.key_storage_mode);
        let is_fallback = matches!(
            self.key_storage_mode,
            crate::crypto::KeyStorageMode::LocalFileFallback
                | crate::crypto::KeyStorageMode::LocalFileFallbackDegraded
        );
        let heading_color = if is_fallback {
            crate::theme::warning_color(is_dark)
        } else {
            crate::theme::text_primary(is_dark)
        };
        let body_color = if is_fallback {
            crate::theme::warning_color(is_dark)
        } else {
            crate::theme::text_secondary(is_dark)
        };

        let mut open = self.dialogs.show_keyring_explanation;
        Self::modal_window(
            format!("{title_icon} {title}"),
            &mut open,
            ctx,
            is_dark,
            360.0_f32,
            400.0_f32,
        )
        .show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(4.0_f32);
                ui.label(
                    egui::RichText::new(heading)
                        .color(heading_color)
                        .strong()
                        .size(15.0_f32),
                );
                ui.add_space(8.0_f32);
                ui.label(egui::RichText::new(body).size(12.0_f32).color(body_color));
                ui.add_space(16.0_f32);

                ui.horizontal(|ui| {
                    let btn_width = 120.0_f32;
                    let btn_height = 28.0_f32;
                    let available_width = ui.available_width();
                    let spacing =
                        btn_width.mul_add(-1.0_f32, available_width).max(0.0_f32) / 2.0_f32;
                    ui.add_space(spacing);

                    if ui
                        .add_sized(
                            [btn_width, btn_height],
                            egui::Button::new(format!("{} Got it", icons::CHECK)),
                        )
                        .clicked()
                    {
                        self.dialogs.show_keyring_explanation = false;
                        self.settings.keyring_explanation_shown = true;
                        self.persist_settings();
                    }
                });
                ui.add_space(4.0_f32);
            });
        });

        if !open {
            self.dialogs.show_keyring_explanation = false;
            self.settings.keyring_explanation_shown = true;
            self.persist_settings();
        }
    }

    pub(super) fn render_annotation_edit_modal(&mut self, ctx: &egui::Context, is_dark: bool) {
        let Some(edit_id) = self.dialogs.editing_annotation_id else {
            return;
        };

        if Self::render_modal_backdrop(ctx, "annotation_edit_backdrop") {
            self.dialogs.editing_annotation_id = None;
        }

        let mut open = true;
        Self::modal_window(
            format!("{} Edit Annotation", icons::PENCIL),
            &mut open,
            ctx,
            is_dark,
            360.0_f32,
            420.0_f32,
        )
        .show(ctx, |ui| {
            ui.label(
                egui::RichText::new("Title / Label")
                    .color(crate::theme::text_primary(is_dark))
                    .strong(),
            );
            ui.add(
                egui::TextEdit::singleline(&mut self.dialogs.annotation_label_input)
                    .hint_text("e.g. GitHub Production PAT")
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new("Notes")
                    .color(crate::theme::text_primary(is_dark))
                    .strong(),
            );
            ui.add(
                egui::TextEdit::multiline(&mut self.dialogs.annotation_notes_input)
                    .hint_text("Optional notes, username, recovery info...")
                    .desired_rows(4)
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(12.0);
            let save_shortcut = ui.input(|i| {
                i.key_pressed(egui::Key::Enter) && (i.modifiers.command || i.modifiers.ctrl)
            });
            ui.horizontal(|ui| {
                let btn_width = 110.0_f32;
                let btn_height = 28.0_f32;
                let available_width = ui.available_width();
                let spacing = btn_width.mul_add(-2.0_f32, available_width).max(0.0_f32) / 2.0_f32;
                ui.add_space(spacing);

                if ui
                    .add_sized([btn_width, btn_height], egui::Button::new("Cancel (Esc)"))
                    .clicked()
                {
                    self.dialogs.editing_annotation_id = None;
                }

                let save_btn = egui::Button::new(format!("{} Save", icons::CHECK));
                let save_clicked = ui.add_sized([btn_width, btn_height], save_btn).clicked();
                if save_clicked || save_shortcut {
                    let label = self.dialogs.annotation_label_input.clone();
                    let notes = self.dialogs.annotation_notes_input.clone();
                    match self.db.set_item_annotation(
                        edit_id,
                        Some(label.as_str()),
                        Some(notes.as_str()),
                    ) {
                        Ok(()) => {
                            self.dialogs.editing_annotation_id = None;
                            self.refresh_items();
                            self.show_toast(&format!("{} Annotation saved.", icons::CHECK));
                        }
                        Err(error) => {
                            self.report_db_write_failure("save annotation", &error);
                        }
                    }
                }
            });
        });

        if !open {
            self.dialogs.editing_annotation_id = None;
        }
    }

    pub(super) fn open_new_secret_dialog(&mut self) {
        self.dialogs.show_new_secret_dialog = true;
        self.dialogs.new_secret_label.clear();
        self.dialogs.new_secret_value = zeroize::Zeroizing::new(String::new());
        self.dialogs.new_secret_notes.clear();
        self.dialogs.new_secret_reveal = false;
    }

    pub(super) fn open_new_secret_dialog_prefilled(&mut self, secret: String) {
        self.dialogs.show_new_secret_dialog = true;
        self.dialogs.new_secret_label.clear();
        self.dialogs.new_secret_value = zeroize::Zeroizing::new(secret);
        self.dialogs.new_secret_notes.clear();
        self.dialogs.new_secret_reveal = false;
    }

    pub(super) fn close_new_secret_dialog(&mut self) {
        self.dialogs.show_new_secret_dialog = false;
        self.dialogs.new_secret_value = zeroize::Zeroizing::new(String::new());
        self.dialogs.new_secret_label.clear();
        self.dialogs.new_secret_notes.clear();
        self.dialogs.new_secret_reveal = false;
    }

    pub(super) fn render_new_secret_modal(&mut self, ctx: &egui::Context, is_dark: bool) {
        if !self.dialogs.show_new_secret_dialog {
            return;
        }

        if Self::render_modal_backdrop(ctx, "new_secret_backdrop") {
            self.close_new_secret_dialog();
            return;
        }

        let mut open = self.dialogs.show_new_secret_dialog;
        Self::modal_window(
            format!("{} New Secret", icons::LOCK_KEY),
            &mut open,
            ctx,
            is_dark,
            400.0_f32,
            460.0_f32,
        )
        .show(ctx, |ui| {
            Self::render_new_secret_form_fields(ui, &mut self.dialogs, is_dark);
            ui.add_space(12.0);
            self.render_new_secret_actions(ui);
        });

        if !open {
            self.close_new_secret_dialog();
        }
    }

    fn render_new_secret_form_fields(ui: &mut egui::Ui, dialogs: &mut DialogState, is_dark: bool) {
        ui.label(
            egui::RichText::new("Label / Title")
                .color(crate::theme::text_primary(is_dark))
                .strong(),
        );
        ui.add(
            egui::TextEdit::singleline(&mut dialogs.new_secret_label)
                .hint_text("e.g. AWS Root Password")
                .desired_width(f32::INFINITY),
        );
        ui.add_space(8.0);

        ui.label(
            egui::RichText::new("Secret Value")
                .color(crate::theme::text_primary(is_dark))
                .strong(),
        );
        ui.horizontal(|ui| {
            let edit = egui::TextEdit::singleline(&mut *dialogs.new_secret_value)
                .password(!dialogs.new_secret_reveal)
                .hint_text("Enter secret value")
                .desired_width(ui.available_width() - 34.0);
            ui.add(edit);
            let eye = if dialogs.new_secret_reveal {
                icons::EYE_SLASH
            } else {
                icons::EYE
            };
            if ui
                .small_button(icons::button_icon(eye))
                .on_hover_text(if dialogs.new_secret_reveal {
                    "Hide secret"
                } else {
                    "Reveal secret"
                })
                .clicked()
            {
                dialogs.new_secret_reveal = !dialogs.new_secret_reveal;
            }
        });
        ui.add_space(8.0);

        ui.label(
            egui::RichText::new("Notes / Username (optional)")
                .color(crate::theme::text_primary(is_dark))
                .strong(),
        );
        ui.add(
            egui::TextEdit::multiline(&mut dialogs.new_secret_notes)
                .hint_text("Optional notes or username")
                .desired_rows(3)
                .desired_width(f32::INFINITY),
        );
    }

    fn render_new_secret_actions(&mut self, ui: &mut egui::Ui) {
        let can_save = !self.dialogs.new_secret_value.trim().is_empty();
        let save_shortcut = can_save
            && ui.input_mut(|i| {
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)
                    || i.consume_key(egui::Modifiers::CTRL, egui::Key::Enter)
            });
        ui.horizontal(|ui| {
            let btn_width = 120.0_f32;
            let btn_height = 28.0_f32;
            let available_width = ui.available_width();
            let spacing = btn_width.mul_add(-2.0_f32, available_width).max(0.0_f32) / 2.0_f32;
            ui.add_space(spacing);

            if ui
                .add_sized([btn_width, btn_height], egui::Button::new("Cancel (Esc)"))
                .clicked()
            {
                self.close_new_secret_dialog();
                return;
            }

            let save_clicked = ui
                .add_enabled(
                    can_save,
                    egui::Button::new(format!("{} Save Secret", icons::LOCK))
                        .min_size(egui::vec2(btn_width, btn_height)),
                )
                .on_hover_text("Save directly as a pinned secret (without copying to clipboard)")
                .clicked();
            if save_clicked || save_shortcut {
                self.save_new_secret_from_dialog();
            }
        });
    }

    fn save_new_secret_from_dialog(&mut self) {
        let secret = self.dialogs.new_secret_value.clone();
        let label = self.dialogs.new_secret_label.clone();
        let notes = self.dialogs.new_secret_notes.clone();
        match self.db.insert_manual_secret(
            secret.as_str(),
            Some(label.as_str()),
            Some(notes.as_str()),
            true,
        ) {
            Ok(_) => {
                self.close_new_secret_dialog();
                self.refresh_items();
                self.show_toast(&format!("{} Secret saved & pinned.", icons::LOCK));
            }
            Err(error) => {
                self.report_db_write_failure("save pinned secret", &error);
            }
        }
    }
}
