//! Settings view: security group.

use super::super::ClipboardApp;
use super::format_secret_clear_secs;
use crate::icons;
use eframe::egui;

impl ClipboardApp {
    #[allow(
        clippy::too_many_lines,
        reason = "security settings group renders many related toggles and fields in one cohesive panel"
    )]
    pub(super) fn render_security_settings_group(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let s = &crate::i18n::current().settings;
        Self::settings_card(ui, is_dark, |ui| {
            Self::settings_card_header(
                ui,
                is_dark,
                icons::SHIELD_CHECK,
                &s.security_title,
                Some(&s.security_subtitle),
            );
            Self::render_keyring_fallback_notice(ui, self.key_storage_mode, is_dark);

            let mut ignore_concealed = self.settings.ignore_concealed;
            let mut changed_concealed = false;
            Self::settings_row(
                ui,
                is_dark,
                &s.ignore_concealed_label,
                Some(&s.ignore_concealed_desc),
                48.0,
                |ui| {
                    changed_concealed = Self::toggle_switch(
                        ui,
                        &mut ignore_concealed,
                        is_dark,
                        self.settings.reduce_motion(),
                    )
                    .changed();
                },
            );
            if changed_concealed {
                self.settings.ignore_concealed = ignore_concealed;
                self.db.set_ignore_concealed(ignore_concealed);
                self.persist_settings();
            }

            if crate::platform::rdp_concealed_exemption_supported()
                && self.settings.ignore_concealed
            {
                ui.add_space(2.0);
                let mut allow_rdp = self.settings.allow_rdp_concealed;
                let mut changed_rdp = false;
                Self::settings_row(
                    ui,
                    is_dark,
                    &s.allow_rdp_label,
                    Some(&s.allow_rdp_desc),
                    48.0,
                    |ui| {
                        changed_rdp = Self::toggle_switch(
                            ui,
                            &mut allow_rdp,
                            is_dark,
                            self.settings.reduce_motion(),
                        )
                        .changed();
                    },
                );
                if changed_rdp {
                    self.settings.allow_rdp_concealed = allow_rdp;
                    self.db.set_allow_rdp_concealed(allow_rdp);
                    self.persist_settings();
                }
            }

            if let Some(limitation) = crate::platform::concealed_marker_limitation() {
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(limitation)
                        .color(crate::theme::text_secondary(is_dark))
                        .size(10.5),
                );
            }

            ui.separator();

            let mut auto_detect = self.settings.auto_detect_secrets;
            let mut changed_detect = false;
            Self::settings_row(
                ui,
                is_dark,
                &s.auto_detect_secrets_label,
                Some(&s.auto_detect_secrets_desc),
                48.0,
                |ui| {
                    changed_detect = Self::toggle_switch(
                        ui,
                        &mut auto_detect,
                        is_dark,
                        self.settings.reduce_motion(),
                    )
                    .changed();
                },
            );
            if changed_detect {
                self.settings.auto_detect_secrets = auto_detect;
                self.db.set_auto_detect_secrets(auto_detect);
                self.persist_settings();
            }

            ui.separator();
            self.render_auto_clear_secret_selector(ui, is_dark);
            self.render_image_index_settings(ui, is_dark);
            self.render_source_app_settings(ui, is_dark);
        });

        ui.add_space(10.0);

        let vault_subtitle = format!(
            "clipboard_history.db · {}",
            crate::i18n::fmt2(
                &crate::i18n::current().settings.vault_summary,
                super::super::format_byte_size(self.dialogs.db_size_bytes),
                self.items.len()
            )
        );
        Self::settings_card(ui, is_dark, |ui| {
            Self::settings_card_header(
                ui,
                is_dark,
                icons::DATABASE,
                &s.vault_storage_title,
                Some(&vault_subtitle),
            );
            self.render_vault_storage_limit_selector(ui, is_dark);
            ui.separator();
            self.render_backup_restore_group(ui, is_dark);
        });
    }

    pub(super) fn render_source_app_settings(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let s = &crate::i18n::current().settings;
        ui.separator();
        ui.label(
            egui::RichText::new(&s.source_app_title)
                .strong()
                .color(crate::theme::text_primary(is_dark)),
        );
        ui.label(
            egui::RichText::new(&crate::i18n::current().settings.source_app_blurb)
                .size(10.5)
                .color(crate::theme::text_secondary(is_dark)),
        );

        let mut record = self.settings.record_source_app;
        let mut record_changed = false;
        Self::settings_row(
            ui,
            is_dark,
            &s.record_source_app_label,
            Some(&s.record_source_app_desc),
            48.0,
            |ui| {
                record_changed =
                    Self::toggle_switch(ui, &mut record, is_dark, self.settings.reduce_motion())
                        .changed();
            },
        );
        if record_changed {
            self.settings.record_source_app = record;
            self.db.set_record_source_app(record);
            self.persist_settings();
        }

        let mut show = self.settings.show_source_app;
        let mut show_changed = false;
        Self::settings_row(
            ui,
            is_dark,
            &s.show_source_app_label,
            Some(&s.show_source_app_desc),
            48.0,
            |ui| {
                show_changed =
                    Self::toggle_switch(ui, &mut show, is_dark, self.settings.reduce_motion())
                        .changed();
            },
        );
        if show_changed {
            self.settings.show_source_app = show;
            self.persist_settings();
        }

        ui.horizontal(|ui| {
            if ui
                .button(icons::button_label_job(
                    ui,
                    icons::TRASH,
                    &s.clear_source_apps_btn,
                ))
                .on_hover_text(&s.clear_source_apps_tooltip)
                .clicked()
            {
                self.dialogs.show_clear_source_apps_confirm = true;
            }
        });
    }

    pub(super) fn render_image_index_settings(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let s = &crate::i18n::current().settings;
        ui.separator();
        ui.label(
            egui::RichText::new(&s.image_index_title)
                .strong()
                .color(crate::theme::text_primary(is_dark)),
        );
        ui.label(
            egui::RichText::new(&s.image_index_desc)
                .size(10.5)
                .color(crate::theme::text_secondary(is_dark)),
        );

        let mut qr_enabled = self.settings.index_images_qr;
        let mut qr_changed = false;
        Self::settings_row(
            ui,
            is_dark,
            &s.index_qr_label,
            Some(&s.index_qr_desc),
            48.0,
            |ui| {
                qr_changed = Self::toggle_switch(
                    ui,
                    &mut qr_enabled,
                    is_dark,
                    self.settings.reduce_motion(),
                )
                .changed();
            },
        );
        if qr_changed {
            self.settings.index_images_qr = qr_enabled;
            self.persist_settings();
            self.wake_image_indexer(ui.ctx());
        }

        if crate::platform::supports_image_ocr() {
            let mut ocr_enabled = self.settings.index_images_ocr;
            let mut ocr_changed = false;
            Self::settings_row(
                ui,
                is_dark,
                &s.index_ocr_label,
                Some(&s.index_ocr_desc),
                48.0,
                |ui| {
                    ocr_changed = Self::toggle_switch(
                        ui,
                        &mut ocr_enabled,
                        is_dark,
                        self.settings.reduce_motion(),
                    )
                    .changed();
                },
            );
            if ocr_changed {
                self.settings.index_images_ocr = ocr_enabled;
                self.persist_settings();
                self.wake_image_indexer(ui.ctx());
            }
        } else {
            ui.label(
                egui::RichText::new(&crate::i18n::current().settings.ocr_unavailable_note)
                    .size(10.5)
                    .color(crate::theme::text_secondary(is_dark)),
            );
        }

        let mut index_all = self.settings.index_all_images;
        let mut index_all_changed = false;
        Self::settings_row(
            ui,
            is_dark,
            &s.index_all_label,
            Some(&s.index_all_desc),
            48.0,
            |ui| {
                index_all_changed =
                    Self::toggle_switch(ui, &mut index_all, is_dark, self.settings.reduce_motion())
                        .changed();
            },
        );
        if index_all_changed {
            self.settings.index_all_images = index_all;
            self.persist_settings();
            self.wake_image_indexer(ui.ctx());
        }

        ui.horizontal(|ui| {
            if ui
                .button(icons::button_label_job(
                    ui,
                    icons::TRASH,
                    &s.clear_image_index_btn,
                ))
                .on_hover_text(&s.clear_image_index_tooltip)
                .clicked()
            {
                self.dialogs.show_clear_image_index_confirm = true;
            }
        });
    }

    pub(super) fn render_import_ditto_row(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let s = &crate::i18n::current().settings;
        let mut do_import_ditto = false;
        Self::settings_row(
            ui,
            is_dark,
            &s.import_ditto_label,
            Some(&s.import_ditto_desc),
            136.0,
            |ui| {
                if ui
                    .button(icons::button_label_job(
                        ui,
                        icons::DATABASE,
                        &s.import_ditto_btn,
                    ))
                    .on_hover_text(&crate::i18n::current().settings.import_ditto_tooltip)
                    .clicked()
                {
                    do_import_ditto = true;
                }
            },
        );
        if do_import_ditto {
            let ctx = ui.ctx().clone();
            self.open_ditto_import(&ctx);
        }
    }

    pub(super) fn render_backup_restore_group(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let s = &crate::i18n::current().settings;
        let mut do_export = false;
        let key_hint = crate::platform::KEYRING_RECOVERY_HINT;
        Self::settings_row(
            ui,
            is_dark,
            &s.export_backup_label,
            Some(&s.export_backup_desc),
            136.0,
            |ui| {
                if ui
                    .button(icons::button_label_job(ui, icons::DATABASE, &s.export_btn))
                    .on_hover_text(crate::i18n::fmt1(
                        &crate::i18n::current().settings.export_backup_tooltip,
                        key_hint,
                    ))
                    .clicked()
                {
                    do_export = true;
                }
            },
        );
        if do_export {
            self.export_encrypted_backup();
        }

        ui.separator();

        let mut do_restore = false;
        Self::settings_row(
            ui,
            is_dark,
            &s.restore_backup_label,
            Some(&s.restore_backup_desc),
            136.0,
            |ui| {
                if ui
                    .button(icons::button_label_job(
                        ui,
                        icons::ARROWS_CLOCKWISE,
                        &s.restore_btn,
                    ))
                    .on_hover_text(&crate::i18n::current().settings.restore_backup_tooltip)
                    .clicked()
                {
                    do_restore = true;
                }
            },
        );
        if do_restore {
            self.stage_restore_backup();
        }

        ui.separator();

        self.render_import_ditto_row(ui, is_dark);

        ui.separator();

        Self::settings_row(
            ui,
            is_dark,
            &s.keyring_label,
            Some(&crate::i18n::current().settings.keyring_service_account),
            136.0,
            |ui| {
                if ui
                    .button(icons::button_label_job(
                        ui,
                        icons::SHIELD_CHECK,
                        &s.keyring_info_btn,
                    ))
                    .clicked()
                {
                    self.settings.keyring_explanation_shown = false;
                    self.dialogs.show_keyring_explanation = true;
                }
            },
        );

        ui.separator();

        Self::settings_row(
            ui,
            is_dark,
            &s.clear_history_label,
            Some(&s.clear_history_desc),
            136.0,
            |ui| {
                if ui
                    .button(icons::button_label_job(ui, icons::TRASH, &s.clear_all_btn))
                    .clicked()
                {
                    self.dialogs.show_clear_confirm_dialog = true;
                }
            },
        );
    }

    pub(super) fn render_keyring_fallback_notice(
        ui: &mut egui::Ui,
        key_storage_mode: crate::crypto::KeyStorageMode,
        is_dark: bool,
    ) {
        if matches!(
            key_storage_mode,
            crate::crypto::KeyStorageMode::LocalFileFallback
                | crate::crypto::KeyStorageMode::LocalFileFallbackDegraded
        ) {
            let permissions_degraded =
                key_storage_mode == crate::crypto::KeyStorageMode::LocalFileFallbackDegraded;
            let warning = if permissions_degraded {
                &crate::i18n::current().settings.keyring_fallback_degraded
            } else {
                &crate::i18n::current().settings.keyring_fallback_active
            };
            let color = if permissions_degraded {
                crate::theme::error_color(is_dark)
            } else {
                crate::theme::warning_color(is_dark)
            };
            ui.label(
                egui::RichText::new(format!("{} {warning}", icons::WARNING))
                    .color(color)
                    .size(11.0),
            );
            ui.add_space(6.0);
        }
    }

    pub(super) fn render_auto_clear_secret_selector(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let mut clear_secs = self.settings.auto_clear_secret_secs;
        let mut changed = false;
        let s = &crate::i18n::current().settings;
        Self::settings_row(
            ui,
            is_dark,
            &s.auto_clear_secret_label,
            Some(&s.auto_clear_secret_desc),
            100.0,
            |ui| {
                let selected_label = format_secret_clear_secs(clear_secs);
                egui::ComboBox::from_id_salt("auto_clear_secret_combo")
                    .selected_text(selected_label)
                    .width(78.0)
                    .show_ui(ui, |ui| {
                        for secs in [0_u64, 15, 30, 45, 60, 120] {
                            let label = format_secret_clear_secs(secs);
                            if ui.selectable_value(&mut clear_secs, secs, label).clicked() {
                                changed = true;
                            }
                        }
                    });
            },
        );
        if changed {
            self.settings.auto_clear_secret_secs = clear_secs;
            self.persist_settings();
        }
    }
}
