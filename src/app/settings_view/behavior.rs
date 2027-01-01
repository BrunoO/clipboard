//! Settings view: behavior group.

use super::super::ClipboardApp;
use super::format_max_db_size_mb;
use crate::icons;
use eframe::egui;

impl ClipboardApp {
    pub(super) fn render_behavior_settings_group(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let s = &crate::i18n::current().settings;
        Self::settings_card(ui, is_dark, |ui| {
            Self::settings_card_header(ui, is_dark, icons::SLIDERS, &s.behavior_title, None);

            let mut changed = false;
            let mut reduce_motion_val = self.settings.reduce_motion;
            changed |= Self::settings_toggle_row(
                ui,
                is_dark,
                &s.close_after_copy_label,
                &s.close_after_copy_desc,
                &mut self.settings.hide_on_copy,
                reduce_motion_val,
            );

            if crate::platform::supports_hide_on_blur(self.has_live_tray()) {
                ui.separator();
                changed |= Self::settings_toggle_row(
                    ui,
                    is_dark,
                    &s.dismiss_blur_label,
                    &s.dismiss_blur_desc,
                    &mut self.settings.hide_on_blur,
                    reduce_motion_val,
                );
            }

            if crate::platform::supports_minimize_to_taskbar() {
                ui.separator();
                changed |= Self::settings_toggle_row(
                    ui,
                    is_dark,
                    &s.taskbar_label,
                    &s.taskbar_desc,
                    &mut self.settings.minimize_to_taskbar,
                    reduce_motion_val,
                );
            }

            ui.separator();
            changed |= Self::settings_toggle_row(
                ui,
                is_dark,
                &s.restore_focus_label,
                &s.restore_focus_desc,
                &mut self.settings.restore_focus,
                reduce_motion_val,
            );

            ui.separator();
            changed |= Self::settings_toggle_row(
                ui,
                is_dark,
                &s.auto_paste_label,
                &s.auto_paste_desc,
                &mut self.settings.auto_paste,
                reduce_motion_val,
            );

            ui.separator();
            changed |= Self::settings_toggle_row(
                ui,
                is_dark,
                &s.preserve_formatting_label,
                &s.preserve_formatting_desc,
                &mut self.settings.preserve_formatting,
                reduce_motion_val,
            );

            if crate::platform::supports_cursor_window_placement() {
                ui.separator();
                changed |= Self::settings_toggle_row(
                    ui,
                    is_dark,
                    &s.open_at_cursor_label,
                    &s.open_at_cursor_desc,
                    &mut self.settings.open_window_at_cursor,
                    reduce_motion_val,
                );
            }

            ui.separator();
            let reduce_motion_for_anim = reduce_motion_val;
            changed |= Self::settings_toggle_row(
                ui,
                is_dark,
                "Reduce Motion",
                "Disable animated transitions (e.g. toggle switch animation)",
                &mut reduce_motion_val,
                reduce_motion_for_anim,
            );
            self.settings.reduce_motion = reduce_motion_val;

            if changed {
                self.persist_settings();
            }

            if self.settings.auto_paste || !self.settings.paste_next_hotkey.trim().is_empty() {
                Self::render_auto_paste_accessibility_notice(ui, is_dark);
            }

            self.render_autostart_setting_row(ui, is_dark);
        });
    }

    pub(super) fn render_autostart_setting_row(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let status = *self
            .dialogs
            .autostart_status
            .get_or_insert_with(crate::platform::autostart_status);
        if status == crate::platform::AutostartStatus::Unsupported {
            return;
        }

        let s = &crate::i18n::current().settings;
        ui.separator();
        let mut enabled = status == crate::platform::AutostartStatus::Enabled;
        let reduce_motion_val = self.settings.reduce_motion;
        if Self::settings_toggle_row(
            ui,
            is_dark,
            &s.autostart_label,
            &s.autostart_desc,
            &mut enabled,
            reduce_motion_val,
        ) {
            self.settings.reduce_motion = reduce_motion_val;
            match crate::platform::set_autostart(enabled) {
                Ok(()) => {
                    self.dialogs.autostart_status = Some(crate::platform::autostart_status());
                    let msg = if enabled {
                        format!(
                            "{} {}",
                            icons::CHECK,
                            crate::i18n::current().settings.autostart_enabled
                        )
                    } else {
                        format!(
                            "{} {}",
                            icons::CHECK,
                            crate::i18n::current().settings.autostart_disabled
                        )
                    };
                    self.show_toast(&msg);
                }
                Err(error) => {
                    self.dialogs.autostart_status = Some(crate::platform::autostart_status());
                    crate::logging::log_message(
                        "WARN",
                        &format!("Failed to update Start at logon: {error}"),
                    );
                    self.show_warning_toast(&format!(
                        "{} {}",
                        icons::WARNING,
                        crate::i18n::fmt1(&crate::i18n::current().settings.autostart_error, &error)
                    ));
                }
            }
        }

        if status == crate::platform::AutostartStatus::DisabledByOs {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(format!(
                    "{} {}",
                    icons::WARNING,
                    crate::i18n::current().settings.autostart_disabled_in_os
                ))
                .size(11.0)
                .color(crate::theme::warning_color(is_dark)),
            );
        }

        if let Some(warning) = crate::platform::autostart_path_warning() {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(format!("{} {warning}", icons::WARNING))
                    .size(11.0)
                    .color(crate::theme::warning_color(is_dark)),
            );
        }
    }

    pub(super) fn render_auto_paste_accessibility_notice(ui: &mut egui::Ui, is_dark: bool) {
        if !crate::platform::auto_paste_permission_missing() {
            return;
        }
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(format!(
                "{} {}",
                icons::WARNING,
                crate::i18n::current().settings.macos_accessibility_note
            ))
            .size(11.0)
            .color(crate::theme::warning_color(is_dark)),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui
                .small_button(icons::button_label_job(
                    ui,
                    icons::SHIELD_CHECK,
                    &crate::i18n::current().settings.permission_prompt,
                ))
                .clicked()
            {
                crate::platform::prompt_auto_paste_permission();
            }
            if ui
                .small_button(icons::button_label_job(
                    ui,
                    icons::ARROW_SQUARE_OUT,
                    &crate::i18n::current().settings.permission_open_settings,
                ))
                .clicked()
            {
                crate::platform::open_auto_paste_permission_settings();
            }
        });
    }

    pub(super) fn render_vault_storage_limit_selector(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let mut max_mb = self.settings.max_db_size_mb;
        let mut new_limit_mb = None;
        let s = &crate::i18n::current().settings;
        Self::settings_row(
            ui,
            is_dark,
            &s.vault_limit_label,
            Some(&s.vault_limit_desc),
            124.0,
            |ui| {
                egui::ComboBox::from_id_salt("max_db_size_combo")
                    .selected_text(format_max_db_size_mb(max_mb))
                    .width(112.0)
                    .show_ui(ui, |ui| {
                        for limit_mb in [25_u64, 50, 100, 250, 500, 1024, 0] {
                            if ui
                                .selectable_value(
                                    &mut max_mb,
                                    limit_mb,
                                    format_max_db_size_mb(limit_mb),
                                )
                                .clicked()
                            {
                                new_limit_mb = Some(limit_mb);
                            }
                        }
                    });
            },
        );
        if let Some(limit_mb) = new_limit_mb {
            self.settings.max_db_size_mb = limit_mb;
            let max_bytes = self.settings.max_db_bytes();
            self.db.set_max_db_bytes(max_bytes);
            self.persist_settings();
            match self.db.prune_by_size(max_bytes) {
                Ok(deleted) if deleted > 0 => match self.db.vacuum() {
                    Ok(()) => self.show_toast(&format!(
                        "{} {}",
                        icons::CHECK,
                        crate::i18n::fmt2(
                            &crate::i18n::current().settings.pruned_items,
                            deleted,
                            format_max_db_size_mb(limit_mb)
                        )
                    )),
                    Err(err) => {
                        crate::logging::log_message(
                            "WARN",
                            &format!("Failed to compact database after pruning: {err}"),
                        );
                        self.show_warning_toast(&format!(
                            "{} {}",
                            icons::WARNING,
                            crate::i18n::fmt1(
                                &crate::i18n::current().settings.pruned_no_compact,
                                deleted
                            )
                        ));
                    }
                },
                Ok(_) => {}
                Err(err) => self.report_db_write_failure("prune history", &err),
            }
            self.refresh_items();
        }
    }
}
