//! Settings view: appearance group.

use super::super::ClipboardApp;
use crate::icons;
use eframe::egui;

impl ClipboardApp {
    pub(super) fn render_appearance_settings_group(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let app_tr = &crate::i18n::current().settings_appearance;
        Self::settings_card(ui, is_dark, |ui| {
            Self::settings_card_header(ui, is_dark, icons::PALETTE, &app_tr.title, None);

            let current_theme = self.settings.theme;
            let mut selected_theme = current_theme;
            let mut changed = false;
            Self::settings_row(
                ui,
                is_dark,
                &app_tr.theme_label,
                Some(&app_tr.theme_desc),
                110.0,
                |ui| {
                    egui::ComboBox::from_id_salt("appearance_theme_combo")
                        .selected_text(selected_theme.display_name())
                        .width(96.0)
                        .show_ui(ui, |ui| {
                            for mode in [
                                crate::settings::AppThemeMode::System,
                                crate::settings::AppThemeMode::Dark,
                                crate::settings::AppThemeMode::Light,
                            ] {
                                if ui
                                    .selectable_value(
                                        &mut selected_theme,
                                        mode,
                                        mode.display_name(),
                                    )
                                    .clicked()
                                    && selected_theme != current_theme
                                {
                                    changed = true;
                                }
                            }
                        });
                },
            );

            if changed {
                self.settings.theme = selected_theme;
                let saved = self.persist_settings();
                let new_is_dark = selected_theme.resolve(ui.ctx());
                crate::theme::setup_theme(ui.ctx(), new_is_dark);
                self.current_is_dark = Some(new_is_dark);
                ui.ctx().request_repaint();
                if saved {
                    self.show_toast(&format!(
                        "{} {}",
                        icons::CHECK,
                        crate::i18n::fmt1(
                            &crate::i18n::current().settings.theme_changed,
                            selected_theme.display_name()
                        )
                    ));
                }
            }

            ui.separator();

            self.render_language_setting_row(ui, is_dark);

            ui.separator();

            self.render_ui_mode_setting_row(ui, is_dark);

            ui.separator();
            self.render_font_family_setting_row(ui, is_dark);

            ui.separator();
            self.render_font_weight_setting_row(ui, is_dark);

            ui.separator();
            self.render_ui_zoom_setting_row(ui, is_dark);

            ui.separator();
            self.render_invisible_chars_setting_row(ui, is_dark);
        });
    }

    pub(super) fn render_font_family_setting_row(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let app_tr = &crate::i18n::current().settings_appearance;
        let current_family = self.settings.font_family;
        let mut selected_family = current_family;
        let mut family_changed = false;
        let mut choices = vec![
            crate::settings::AppFontFamily::System,
            crate::settings::AppFontFamily::InterMedium,
        ];
        let show_tahoma = crate::platform::has_tahoma_font()
            || current_family == crate::settings::AppFontFamily::Tahoma;
        if show_tahoma {
            choices.push(crate::settings::AppFontFamily::Tahoma);
        }
        let desc = if show_tahoma {
            &app_tr.font_family_desc
        } else {
            &app_tr.font_family_desc_no_tahoma
        };

        Self::settings_row(
            ui,
            is_dark,
            &app_tr.font_family_label,
            Some(desc),
            126.0,
            |ui| {
                egui::ComboBox::from_id_salt("appearance_font_family_combo")
                    .selected_text(selected_family.display_name())
                    .width(114.0)
                    .show_ui(ui, |ui| {
                        for family in choices {
                            if ui
                                .selectable_value(
                                    &mut selected_family,
                                    family,
                                    family.display_name(),
                                )
                                .clicked()
                                && selected_family != current_family
                            {
                                family_changed = true;
                            }
                        }
                    });
            },
        );

        if family_changed {
            self.settings.font_family = selected_family;
            let native_ppp = ui.ctx().native_pixels_per_point().unwrap_or(1.0);
            let prefer_semibold = self
                .settings
                .font_weight
                .resolve_prefer_semibold(native_ppp);
            let _ = crate::theme::reload_fonts(ui.ctx(), selected_family, prefer_semibold);
            self.persist_settings();
        }
    }

    pub(super) fn render_font_weight_setting_row(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let app_tr = &crate::i18n::current().settings_appearance;
        let current_weight = self.settings.font_weight;
        let mut selected_weight = current_weight;
        let mut weight_changed = false;
        let uses_system_font = self.settings.font_family == crate::settings::AppFontFamily::System;
        Self::settings_row(
            ui,
            is_dark,
            &app_tr.font_weight_label,
            Some(&app_tr.font_weight_desc),
            110.0,
            |ui| {
                ui.add_enabled_ui(uses_system_font, |ui| {
                    egui::ComboBox::from_id_salt("appearance_font_weight_combo")
                        .selected_text(selected_weight.display_name())
                        .width(96.0)
                        .show_ui(ui, |ui| {
                            for weight in [
                                crate::settings::FontWeight::Auto,
                                crate::settings::FontWeight::Regular,
                                crate::settings::FontWeight::Semibold,
                            ] {
                                if ui
                                    .selectable_value(
                                        &mut selected_weight,
                                        weight,
                                        weight.display_name(),
                                    )
                                    .clicked()
                                    && selected_weight != current_weight
                                {
                                    weight_changed = true;
                                }
                            }
                        });
                });
            },
        );

        if weight_changed {
            self.settings.font_weight = selected_weight;
            let native_ppp = ui.ctx().native_pixels_per_point().unwrap_or(1.0);
            let prefer_semibold = selected_weight.resolve_prefer_semibold(native_ppp);
            let _ =
                crate::theme::reload_fonts(ui.ctx(), self.settings.font_family, prefer_semibold);
            self.persist_settings();
        }
    }

    pub(super) fn render_ui_zoom_setting_row(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        const ZOOM_PRESETS: [u16; 7] = [90, 100, 110, 115, 125, 135, 150];
        let app_tr = &crate::i18n::current().settings_appearance;
        let desc = crate::i18n::fmt1(&app_tr.ui_zoom_desc, crate::platform::PRIMARY_MODIFIER_NAME);
        let current_zoom = self.settings.ui_zoom_percent;
        let mut selected_zoom = current_zoom;
        let mut zoom_changed = false;

        Self::settings_row(
            ui,
            is_dark,
            &app_tr.ui_zoom_label,
            Some(&desc),
            110.0,
            |ui| {
                egui::ComboBox::from_id_salt("appearance_ui_zoom_combo")
                    .selected_text(format!("{selected_zoom}%"))
                    .width(96.0)
                    .show_ui(ui, |ui| {
                        for pct in ZOOM_PRESETS {
                            if ui
                                .selectable_value(&mut selected_zoom, pct, format!("{pct}%"))
                                .clicked()
                                && selected_zoom != current_zoom
                            {
                                zoom_changed = true;
                            }
                        }
                    });
            },
        );

        if zoom_changed {
            self.apply_ui_zoom(ui.ctx(), selected_zoom);
        }
    }

    pub(super) fn render_ui_mode_setting_row(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let app_tr = &crate::i18n::current().settings_appearance;
        let current_ui_mode = self.settings.ui_mode;
        let mut selected_ui_mode = current_ui_mode;
        let mut mode_changed = false;
        Self::settings_row(
            ui,
            is_dark,
            &app_tr.ui_mode_label,
            Some(&app_tr.ui_mode_desc),
            110.0,
            |ui| {
                egui::ComboBox::from_id_salt("appearance_ui_mode_combo")
                    .selected_text(selected_ui_mode.display_name())
                    .width(96.0)
                    .show_ui(ui, |ui| {
                        for mode in [
                            crate::settings::UiMode::Full,
                            crate::settings::UiMode::Minimal,
                        ] {
                            if ui
                                .selectable_value(&mut selected_ui_mode, mode, mode.display_name())
                                .clicked()
                                && selected_ui_mode != current_ui_mode
                            {
                                mode_changed = true;
                            }
                        }
                    });
            },
        );

        if mode_changed {
            self.settings.ui_mode = selected_ui_mode;
            if self.persist_settings() {
                self.show_toast(&format!(
                    "{} {}",
                    icons::CHECK,
                    crate::i18n::fmt1(
                        &crate::i18n::current().settings.ui_mode_changed,
                        selected_ui_mode.display_name()
                    )
                ));
            }
        }
    }

    pub(super) fn render_language_setting_row(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let tr = &crate::i18n::current().settings_appearance;
        let current_lang = self.settings.language;
        let mut selected_lang = current_lang;
        let mut lang_changed = false;
        let sys_label = tr.language_system_auto.as_str();
        Self::settings_row(
            ui,
            is_dark,
            &tr.language_label,
            Some(&tr.language_desc),
            118.0,
            |ui| {
                egui::ComboBox::from_id_salt("appearance_language_combo")
                    .selected_text(selected_lang.display_name(sys_label))
                    .width(104.0)
                    .show_ui(ui, |ui| {
                        for lang in crate::settings::AppLanguage::ALL {
                            if ui
                                .selectable_value(
                                    &mut selected_lang,
                                    lang,
                                    lang.display_name(sys_label),
                                )
                                .clicked()
                                && selected_lang != current_lang
                            {
                                lang_changed = true;
                            }
                        }
                    });
            },
        );

        if lang_changed {
            self.settings.language = selected_lang;
            crate::i18n::set_active_locale(selected_lang.resolve());
            let saved = self.persist_settings();
            ui.ctx().request_repaint();
            if saved {
                let updated_sys = crate::i18n::current()
                    .settings_appearance
                    .language_system_auto
                    .as_str();
                self.show_toast(&format!(
                    "{} {} → {}",
                    icons::CHECK,
                    crate::i18n::current().settings_appearance.language_label,
                    selected_lang.display_name(updated_sys),
                ));
            }
        }
    }

    pub(super) fn render_invisible_chars_setting_row(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let current_invis = self.settings.invisible_chars_mode;
        let mut selected_invis = current_invis;
        let mut invis_changed = false;
        Self::settings_row(
            ui,
            is_dark,
            &crate::i18n::current().settings_appearance.invisibles_label,
            Some(current_invis.description()),
            156.0,
            |ui| {
                egui::ComboBox::from_id_salt("appearance_invisible_chars_combo")
                    .selected_text(selected_invis.display_name())
                    .width(146.0)
                    .show_ui(ui, |ui| {
                        for mode in [
                            crate::settings::InvisibleCharsMode::Off,
                            crate::settings::InvisibleCharsMode::SpecialOnly,
                            crate::settings::InvisibleCharsMode::AllWhitespace,
                        ] {
                            if ui
                                .selectable_value(&mut selected_invis, mode, mode.display_name())
                                .on_hover_text(mode.description())
                                .clicked()
                                && selected_invis != current_invis
                            {
                                invis_changed = true;
                            }
                        }
                    });
            },
        );

        if invis_changed {
            self.settings.invisible_chars_mode = selected_invis;
            if self.persist_settings() {
                self.show_toast(&format!(
                    "{} {}",
                    icons::CHECK,
                    crate::i18n::fmt1(
                        &crate::i18n::current().settings.invisible_chars_changed,
                        selected_invis.display_name()
                    )
                ));
            }
        }
    }
}
