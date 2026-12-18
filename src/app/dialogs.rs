//! Modal dialog state and rendering (Clear History, Keyring Info, Edit Annotation, New Secret).

use super::{ditto_import_view, settings_view, shell_history_import, ClipboardApp};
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
    pub(crate) ditto_import: ditto_import_view::DittoImportState,
    pub(crate) settings_section: settings_view::SettingsSection,
    pub(crate) settings_filter: String,
    pub(crate) history_visible_limit: usize,
    pub(crate) db_size_bytes: u64,
    pub(crate) autostart_status: Option<crate::platform::AutostartStatus>,
}

#[derive(Clone, Copy)]
struct DestructiveConfirmSpec<'a> {
    backdrop_id: &'static str,
    window_title: &'a str,
    heading: &'a str,
    body: &'a str,
    confirm_label: &'a str,
    max_width: f32,
}

impl ClipboardApp {
    pub(super) fn render_modal_backdrop(ctx: &egui::Context, id: &'static str) -> bool {
        let screen_rect = ctx.content_rect();
        let mut clicked = false;
        egui::Area::new(egui::Id::unique(id))
            .order(egui::Order::Middle)
            .movable(false)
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

        let dlg = &crate::i18n::current().dialogs;
        let confirmed = Self::render_destructive_confirm_modal(
            ctx,
            is_dark,
            &mut self.dialogs.show_clear_confirm_dialog,
            DestructiveConfirmSpec {
                backdrop_id: "clear_confirm_backdrop",
                window_title: &dlg.clear_history_title,
                heading: &dlg.clear_history_heading,
                body: &dlg.clear_history_body,
                confirm_label: &dlg.clear_all,
                max_width: 320.0_f32,
            },
        );
        if confirmed {
            self.clear_pending_undo_delete();
            match self.db.clear() {
                Ok(()) => {
                    self.texture_cache.clear();
                    self.refresh_items();
                    self.reset_paste_stack_to_newest();
                    self.dialogs.show_clear_confirm_dialog = false;
                    self.show_toast(&format!("{} {}", icons::CHECK, dlg.clear_history_toast));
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
                        &crate::i18n::current()
                            .dialogs
                            .clear_history_compaction_failed,
                    );
                }
            }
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

        let dlg = &crate::i18n::current().dialogs;
        let confirmed = Self::render_destructive_confirm_modal(
            ctx,
            is_dark,
            &mut self.dialogs.show_clear_image_index_confirm,
            DestructiveConfirmSpec {
                backdrop_id: "clear_image_index_backdrop",
                window_title: &dlg.clear_image_index_title,
                heading: &dlg.clear_image_index_heading,
                body: &dlg.clear_image_index_body,
                confirm_label: &dlg.clear,
                max_width: 340.0_f32,
            },
        );
        if confirmed {
            match self.db.clear_image_index() {
                Ok(_) => {
                    self.qr_scan_results.clear();
                    self.refresh_items();
                    self.dialogs.show_clear_image_index_confirm = false;
                    self.show_toast(&format!("{} {}", icons::CHECK, dlg.clear_image_index_toast));
                }
                Err(error) => {
                    self.report_db_write_failure("clear the image index", &error);
                }
            }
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

        let dlg = &crate::i18n::current().dialogs;
        let confirmed = Self::render_destructive_confirm_modal(
            ctx,
            is_dark,
            &mut self.dialogs.show_clear_source_apps_confirm,
            DestructiveConfirmSpec {
                backdrop_id: "clear_source_apps_backdrop",
                window_title: &dlg.clear_source_apps_title,
                heading: &dlg.clear_source_apps_heading,
                body: &dlg.clear_source_apps_body,
                confirm_label: &dlg.clear,
                max_width: 340.0_f32,
            },
        );
        if confirmed {
            match self.db.clear_source_apps() {
                Ok(_) => {
                    self.refresh_items();
                    self.dialogs.show_clear_source_apps_confirm = false;
                    self.show_toast(&format!("{} {}", icons::CHECK, dlg.clear_source_apps_toast));
                }
                Err(error) => {
                    self.report_db_write_failure("clear stored source apps", &error);
                }
            }
        }
    }

    fn render_destructive_confirm_modal(
        ctx: &egui::Context,
        is_dark: bool,
        is_open: &mut bool,
        spec: DestructiveConfirmSpec<'_>,
    ) -> bool {
        if Self::render_modal_backdrop(ctx, spec.backdrop_id) {
            *is_open = false;
        }

        let mut open = *is_open;
        let mut confirmed = false;
        Self::modal_window(
            format!("{} {}", icons::WARNING, spec.window_title),
            &mut open,
            ctx,
            is_dark,
            300.0_f32,
            spec.max_width,
        )
        .show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(4.0_f32);
                ui.label(
                    egui::RichText::new(spec.heading)
                        .color(crate::theme::text_primary(is_dark))
                        .strong()
                        .size(15.0_f32),
                );
                ui.add_space(8.0_f32);
                ui.label(
                    egui::RichText::new(spec.body)
                        .size(12.0_f32)
                        .color(crate::theme::text_secondary(is_dark)),
                );
                ui.add_space(16.0_f32);

                ui.horizontal(|ui| {
                    let btn_width = 120.0_f32;
                    let btn_height = 44.0_f32;
                    let available_width = ui.available_width();
                    let spacing =
                        btn_width.mul_add(-2.0_f32, available_width).max(0.0_f32) / 2.0_f32;
                    ui.add_space(spacing);

                    if ui
                        .add_sized(
                            [btn_width, btn_height],
                            egui::Button::new(&crate::i18n::current().dialogs.cancel),
                        )
                        .clicked()
                    {
                        *is_open = false;
                    }

                    let confirm_label = icons::label_job(
                        icons::TRASH,
                        false,
                        spec.confirm_label,
                        14.0,
                        egui::Color32::WHITE,
                    );
                    let confirm_btn =
                        egui::Button::new(confirm_label).fill(crate::theme::danger_button_fill());

                    if ui.add_sized([btn_width, btn_height], confirm_btn).clicked() {
                        confirmed = true;
                    }
                });
                ui.add_space(4.0_f32);
            });
        });

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            *is_open = false;
        }

        if !open {
            *is_open = false;
        }
        confirmed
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

                ui.add_space(16.0_f32);

                ui.horizontal(|ui| {
                    let btn_width = 120.0_f32;
                    let btn_height = 44.0_f32;
                    let available_width = ui.available_width();
                    let spacing =
                        btn_width.mul_add(-1.0_f32, available_width).max(0.0_f32) / 2.0_f32;
                    ui.add_space(spacing);

                    if ui
                        .add_sized(
                            [btn_width, btn_height],
                            egui::Button::new(icons::button_label_job(
                                ui,
                                icons::CHECK,
                                &crate::i18n::current().dialogs.got_it,
                            )),
                        )
                        .clicked()
                    {
                        self.dialogs.show_keyring_explanation = false;
                        self.settings.keyring_explanation_shown = true;
                        self.persist_settings();
                    }
                });
            });
        });

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.dialogs.show_keyring_explanation = false;
            self.settings.keyring_explanation_shown = true;
            self.persist_settings();
        }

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

        let dlg = &crate::i18n::current().dialogs;
        let mut open = true;
        Self::modal_window(
            format!("{} {}", icons::PENCIL, dlg.edit_annotation_title),
            &mut open,
            ctx,
            is_dark,
            360.0_f32,
            420.0_f32,
        )
        .show(ctx, |ui| {
            ui.label(
                egui::RichText::new(&dlg.annotation_label)
                    .color(crate::theme::text_primary(is_dark))
                    .strong(),
            );
            ui.add(
                egui::TextEdit::singleline(&mut self.dialogs.annotation_label_input)
                    .hint_text(&dlg.annotation_label_hint)
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(&dlg.annotation_notes)
                    .color(crate::theme::text_primary(is_dark))
                    .strong(),
            );
            ui.add(
                egui::TextEdit::multiline(&mut self.dialogs.annotation_notes_input)
                    .hint_text(&dlg.annotation_notes_hint)
                    .desired_rows(4)
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(12.0);
            let save_shortcut = ui.input(|i| {
                i.key_pressed(egui::Key::Enter) && (i.modifiers.command || i.modifiers.ctrl)
            });
            ui.horizontal(|ui| {
                let btn_width = 120.0_f32;
                let btn_height = 44.0_f32;
                let available_width = ui.available_width();
                let spacing = btn_width.mul_add(-2.0_f32, available_width).max(0.0_f32) / 2.0_f32;
                ui.add_space(spacing);

                if ui
                    .add_sized([btn_width, btn_height], egui::Button::new(&dlg.cancel_esc))
                    .clicked()
                {
                    self.dialogs.editing_annotation_id = None;
                }

                let save_label = icons::button_label_job(ui, icons::CHECK, &dlg.save);
                let save_btn = egui::Button::new(save_label);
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
                            self.show_toast(&format!(
                                "{} {}",
                                icons::CHECK,
                                dlg.annotation_saved_toast
                            ));
                        }
                        Err(error) => {
                            self.report_db_write_failure("save annotation", &error);
                        }
                    }
                }
            });
        });

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.dialogs.editing_annotation_id = None;
        }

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
            format!(
                "{} {}",
                icons::LOCK_KEY,
                crate::i18n::current().dialogs.new_secret_title
            ),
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
        let dlg = &crate::i18n::current().dialogs;
        ui.label(
            egui::RichText::new(&dlg.new_secret_label)
                .color(crate::theme::text_primary(is_dark))
                .strong(),
        );
        ui.add(
            egui::TextEdit::singleline(&mut dialogs.new_secret_label)
                .hint_text(&dlg.new_secret_label_hint)
                .desired_width(f32::INFINITY),
        );
        ui.add_space(8.0);

        ui.label(
            egui::RichText::new(&dlg.new_secret_value)
                .color(crate::theme::text_primary(is_dark))
                .strong(),
        );
        ui.horizontal(|ui| {
            let edit = egui::TextEdit::singleline(&mut *dialogs.new_secret_value)
                .password(!dialogs.new_secret_reveal)
                .hint_text(&dlg.new_secret_value_hint)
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
                    &dlg.new_secret_hide
                } else {
                    &dlg.new_secret_reveal
                })
                .clicked()
            {
                dialogs.new_secret_reveal = !dialogs.new_secret_reveal;
            }
        });
        ui.add_space(8.0);

        ui.label(
            egui::RichText::new(&dlg.new_secret_notes)
                .color(crate::theme::text_primary(is_dark))
                .strong(),
        );
        ui.add(
            egui::TextEdit::multiline(&mut dialogs.new_secret_notes)
                .hint_text(&dlg.new_secret_notes_hint)
                .desired_rows(3)
                .desired_width(f32::INFINITY),
        );
    }

    fn render_new_secret_actions(&mut self, ui: &mut egui::Ui) {
        let dlg = &crate::i18n::current().dialogs;
        let can_save = !self.dialogs.new_secret_value.trim().is_empty();
        let save_shortcut = can_save
            && ui.input_mut(|i| {
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)
                    || i.consume_key(egui::Modifiers::CTRL, egui::Key::Enter)
            });
        ui.horizontal(|ui| {
            let btn_width = 120.0_f32;
            let btn_height = 44.0_f32;
            let available_width = ui.available_width();
            let spacing = btn_width.mul_add(-2.0_f32, available_width).max(0.0_f32) / 2.0_f32;
            ui.add_space(spacing);

            if ui
                .add_sized([btn_width, btn_height], egui::Button::new(&dlg.cancel_esc))
                .clicked()
            {
                self.close_new_secret_dialog();
                return;
            }

            let save_clicked = ui
                .add_enabled(
                    can_save,
                    egui::Button::new(icons::button_label_job(
                        ui,
                        icons::LOCK,
                        &dlg.new_secret_save,
                    ))
                    .min_size(egui::vec2(btn_width, btn_height)),
                )
                .on_hover_text(&dlg.new_secret_save_tooltip)
                .clicked();
            if save_clicked || save_shortcut {
                self.save_new_secret_from_dialog();
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.close_new_secret_dialog();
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
                self.show_toast(&format!(
                    "{} {}",
                    icons::LOCK,
                    crate::i18n::current().dialogs.new_secret_saved_toast
                ));
            }
            Err(error) => {
                self.report_db_write_failure("save pinned secret", &error);
            }
        }
    }
}
