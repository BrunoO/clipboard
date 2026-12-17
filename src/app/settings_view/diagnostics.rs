//! Settings view: diagnostics group.

use super::super::ClipboardApp;
use crate::icons;
use eframe::egui;

impl ClipboardApp {
    pub(super) fn render_logging_settings_group(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let s = &crate::i18n::current().settings;
        Self::settings_card(ui, is_dark, |ui| {
            ui.label(
                egui::RichText::new(format!("{} {}", icons::FILE_TEXT, s.diagnostics_title))
                    .color(crate::theme::text_primary(is_dark))
                    .strong(),
            );
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(&s.diagnostics_desc)
                    .color(crate::theme::text_secondary(is_dark))
                    .size(11.0),
            );
            ui.add_space(6.0);

            let log_path = crate::logging::log_file_path();
            let display_log_path = log_path.map(crate::platform::resolve_user_visible_path);
            let log_dir = log_path.and_then(std::path::Path::parent);
            let path_str = display_log_path
                .as_deref()
                .map_or_else(|| "(unavailable)".to_string(), |p| p.display().to_string());

            ui.label(
                egui::RichText::new(&s.log_file_path)
                    .color(crate::theme::text_secondary(is_dark))
                    .size(11.0),
            );
            ui.add_space(2.0);

            egui::Frame::new()
                .fill(crate::theme::search_bg(is_dark))
                .stroke(crate::theme::card_stroke(is_dark, false))
                .corner_radius(4)
                .inner_margin(egui::Margin::symmetric(8, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&path_str)
                                    .monospace()
                                    .size(11.0)
                                    .color(crate::theme::text_primary(is_dark)),
                            )
                            .selectable(true)
                            .wrap(),
                        );
                    });
                });

            ui.add_space(6.0);

            ui.horizontal(|ui| {
                let open_enabled = log_dir.is_some();
                if ui
                    .add_enabled(
                        open_enabled,
                        egui::Button::new(icons::button_label_job(
                            ui,
                            icons::ARROW_SQUARE_OUT,
                            &s.open_folder,
                        )),
                    )
                    .on_hover_text(&s.open_log_folder_tooltip)
                    .clicked()
                {
                    if let Some(dir) = log_dir {
                        if let Err(e) = crate::platform::open_directory(dir) {
                            self.show_warning_toast(&format!("{} {e}", icons::WARNING));
                        }
                    }
                }

                let copy_enabled = log_path.is_some();
                if ui
                    .add_enabled(
                        copy_enabled,
                        egui::Button::new(icons::button_label_job(ui, icons::COPY, &s.copy_path)),
                    )
                    .on_hover_text(&s.copy_log_path_tooltip)
                    .clicked()
                {
                    self.copy_plain_text(
                        &path_str,
                        &format!(
                            "{} {}",
                            icons::CHECK,
                            crate::i18n::current().settings.copied_log_path
                        ),
                    );
                }
            });
        });
    }

    pub(super) fn render_about_settings_group(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let s = &crate::i18n::current().settings;
        let mut open_github = false;
        Self::settings_card(ui, is_dark, |ui| {
            Self::settings_card_header(
                ui,
                is_dark,
                icons::INFO,
                &s.about_title,
                Some(&crate::i18n::fmt1(
                    &crate::i18n::current().settings.about_subtitle,
                    env!("CARGO_PKG_VERSION"),
                )),
            );
            Self::settings_row(
                ui,
                is_dark,
                &s.about_source_code,
                Some("github.com/BrunoO/clipboard"),
                138.0,
                |ui| {
                    if ui
                        .button(icons::button_label_job(
                            ui,
                            icons::ARROW_SQUARE_OUT,
                            &crate::i18n::current().settings.github_button,
                        ))
                        .clicked()
                    {
                        open_github = true;
                    }
                },
            );
            super::super::changelog::render_inline_changelog(ui, is_dark);
        });
        if open_github {
            self.open_url_in_browser("https://github.com/BrunoO/clipboard");
        }
    }
}
