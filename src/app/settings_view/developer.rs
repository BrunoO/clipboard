//! Settings view: developer group.

use super::super::ClipboardApp;
use crate::icons;
use eframe::egui;

impl ClipboardApp {
    pub(super) fn render_scripts_settings_group(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let s = &crate::i18n::current().settings;
        Self::settings_card(ui, is_dark, |ui| {
            ui.label(
                egui::RichText::new(format!("{} {}", icons::CODE, s.scripts_title))
                    .color(crate::theme::text_primary(is_dark))
                    .strong(),
            );
            ui.label(
                egui::RichText::new(&s.scripts_desc)
                    .color(crate::theme::text_secondary(is_dark))
                    .size(11.0),
            );
            ui.add_space(6.0);

            let display_dir =
                crate::platform::resolve_user_visible_path(self.script_registry.scripts_dir());
            let dir_str = display_dir.display().to_string();
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(&s.folder_label)
                        .size(11.0)
                        .color(crate::theme::text_secondary(is_dark)),
                );
                ui.label(
                    egui::RichText::new(&dir_str)
                        .monospace()
                        .size(10.5)
                        .color(crate::theme::text_primary(is_dark)),
                );
            });
            ui.add_space(4.0);

            let loaded_count = self.script_registry.scripts().len();
            let err_count = self.script_registry.errors().len();
            ui.label(
                egui::RichText::new(crate::i18n::fmt2(
                    &crate::i18n::current().settings.scripts_loaded,
                    loaded_count,
                    if err_count > 0 {
                        crate::i18n::fmt1(
                            &crate::i18n::current().settings.scripts_error_suffix,
                            err_count,
                        )
                    } else {
                        String::new()
                    },
                ))
                .size(11.0)
                .color(crate::theme::text_secondary(is_dark)),
            );

            for script in self.script_registry.scripts() {
                let badge = match script.target {
                    crate::script::ScriptTarget::Text => script.category.label(),
                    crate::script::ScriptTarget::Image => {
                        crate::i18n::current().settings.script_target_image.as_str()
                    }
                };
                ui.label(
                    egui::RichText::new(format!(
                        "• {} [{}] ({})",
                        script.name, badge, script.filename
                    ))
                    .size(10.5)
                    .color(crate::theme::text_primary(is_dark)),
                );
            }

            for err in self.script_registry.errors() {
                ui.label(
                    egui::RichText::new(format!(
                        "{} {}: {}",
                        icons::WARNING,
                        err.filename,
                        err.message
                    ))
                    .size(10.5)
                    .color(crate::theme::warning_color(is_dark)),
                );
            }

            ui.add_space(6.0);
            self.render_scripts_settings_actions(ui, &dir_str);
        });
    }

    pub(super) fn render_scripts_settings_actions(&mut self, ui: &mut egui::Ui, dir_str: &str) {
        let s = &crate::i18n::current().settings;
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(&s.scripts_reload)
                .on_hover_text(&s.reload_scripts_tooltip)
                .clicked()
            {
                self.script_registry.reload();
                let count = self.script_registry.scripts().len();
                let errs = self.script_registry.errors().len();
                if errs > 0 {
                    self.show_warning_toast(&format!(
                        "{} {}",
                        icons::WARNING,
                        crate::i18n::fmt2(
                            &crate::i18n::current().settings.scripts_loaded_with_errors,
                            count,
                            errs
                        )
                    ));
                } else {
                    self.show_toast(&format!(
                        "{} {}",
                        icons::CHECK,
                        crate::i18n::fmt1(&crate::i18n::current().settings.scripts_reloaded, count)
                    ));
                }
            }

            if ui
                .button(&s.scripts_restore_demo)
                .on_hover_text(&crate::i18n::current().settings.restore_demo_tooltip)
                .clicked()
            {
                match self.script_registry.restore_demo_script() {
                    Ok(_) => self.show_toast(&format!(
                        "{} {}",
                        icons::CHECK,
                        crate::i18n::current().settings.scripts_demo_restored
                    )),
                    Err(e) => self.show_warning_toast(&format!(
                        "{} {}",
                        icons::WARNING,
                        crate::i18n::fmt1(
                            &crate::i18n::current().settings.scripts_demo_restore_failed,
                            &e
                        )
                    )),
                }
            }

            if ui
                .button(icons::button_label_job(
                    ui,
                    icons::ARROW_SQUARE_OUT,
                    &s.open_folder,
                ))
                .on_hover_text(&s.open_transforms_folder_tooltip)
                .clicked()
            {
                let dir = self.script_registry.scripts_dir().to_path_buf();
                let _ = std::fs::create_dir_all(&dir);
                crate::platform::fs_security::set_restricted_dir_permissions(&dir);
                if let Err(e) = crate::platform::open_directory(&dir) {
                    self.show_warning_toast(&format!("{} {e}", icons::WARNING));
                }
            }

            if ui
                .button(icons::button_label_job(
                    ui,
                    icons::COPY,
                    &s.copy_folder_path,
                ))
                .on_hover_text(&s.copy_transforms_folder_tooltip)
                .clicked()
            {
                self.copy_plain_text(
                    dir_str,
                    &format!(
                        "{} {}",
                        icons::CHECK,
                        crate::i18n::current().settings.copied_transforms_path
                    ),
                );
            }
        });
    }

    pub(super) fn render_shell_history_settings_group(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let s = &crate::i18n::current().settings;
        let mut open_picker = false;
        Self::settings_card(ui, is_dark, |ui| {
            Self::settings_card_header(ui, is_dark, icons::TERMINAL, &s.shell_history_title, None);
            let title = crate::i18n::fmt1(
                &crate::i18n::current().settings.pin_from_history_title,
                crate::platform::shell_history_description(),
            );
            Self::settings_row(
                ui,
                is_dark,
                &title,
                Some(&s.shell_history_desc),
                164.0,
                |ui| {
                    if ui
                        .button(icons::button_label_job(
                            ui,
                            icons::TERMINAL,
                            &s.shell_history_open_picker,
                        ))
                        .on_hover_text(&crate::i18n::current().settings.shell_picker_tooltip)
                        .clicked()
                    {
                        open_picker = true;
                    }
                },
            );
        });
        if open_picker {
            self.open_shell_history_import();
        }
    }
}
