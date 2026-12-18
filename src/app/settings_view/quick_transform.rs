//! Settings view: quick transform group.

use super::super::ClipboardApp;
use crate::icons;
use eframe::egui;

impl ClipboardApp {
    pub(super) fn quick_transform_text_display_label(&self) -> (String, bool) {
        let spec = self.settings.quick_transform_text.trim();
        if let Some(id) = spec.strip_prefix("builtin:") {
            if let Some(t) = crate::transform::TextTransform::from_id(id) {
                return (t.label().to_string(), false);
            }
            return (
                crate::i18n::fmt1(
                    &crate::i18n::current()
                        .settings
                        .quick_transform_unknown_transform,
                    id,
                ),
                true,
            );
        }
        if let Some(filename) = spec.strip_prefix("script:") {
            if let Some(script) =
                self.script_registry.scripts().iter().find(|s| {
                    s.filename == filename && s.target == crate::script::ScriptTarget::Text
                })
            {
                return (
                    crate::i18n::fmt1(
                        &crate::i18n::current().settings.quick_transform_script_label,
                        &script.name,
                    ),
                    false,
                );
            }
            return (
                crate::i18n::fmt1(
                    &crate::i18n::current()
                        .settings
                        .quick_transform_missing_script,
                    filename,
                ),
                true,
            );
        }
        (
            crate::i18n::current().settings.quick_transform_none.clone(),
            false,
        )
    }

    pub(crate) fn quick_transform_image_display_label(&self) -> (String, bool) {
        let spec = self.settings.quick_transform_image.trim();
        if spec.is_empty() {
            return (
                crate::i18n::current()
                    .settings
                    .quick_transform_image_none
                    .clone(),
                false,
            );
        }
        if let Some(id) = spec.strip_prefix("builtin:") {
            if let Some(transform) = crate::image_transform::ImageTransform::from_id(id) {
                return (transform.label().to_string(), false);
            }
            return (
                crate::i18n::fmt1(
                    &crate::i18n::current()
                        .settings
                        .quick_transform_unknown_transform,
                    id,
                ),
                true,
            );
        }
        if let Some(filename) = spec.strip_prefix("script:") {
            if let Some(script) =
                self.script_registry.scripts().iter().find(|s| {
                    s.filename == filename && s.target == crate::script::ScriptTarget::Image
                })
            {
                return (
                    crate::i18n::fmt1(
                        &crate::i18n::current().settings.quick_transform_script_label,
                        &script.name,
                    ),
                    false,
                );
            }
            return (
                crate::i18n::fmt1(
                    &crate::i18n::current()
                        .settings
                        .quick_transform_missing_script,
                    filename,
                ),
                true,
            );
        }
        (
            crate::i18n::fmt1(
                &crate::i18n::current().settings.quick_transform_unknown_spec,
                spec,
            ),
            true,
        )
    }

    pub(super) fn render_quick_transform_settings_subsection(
        &mut self,
        ui: &mut egui::Ui,
        is_dark: bool,
    ) {
        let s = &crate::i18n::current().settings;
        ui.label(
            egui::RichText::new(&s.quick_transform_label)
                .color(crate::theme::text_primary(is_dark))
                .size(12.0)
                .strong(),
        );
        ui.label(
            egui::RichText::new(&s.quick_transform_desc)
                .color(crate::theme::text_secondary(is_dark))
                .size(10.5),
        );
        ui.add_space(4.0);
        self.render_hotkey_editor_row(ui, is_dark, crate::hotkey::HotkeyAction::QuickTransform);
        if let Some(warn) = self
            .settings
            .quick_transform_hotkey_parsed()
            .and_then(|p| p.soft_conflict_warning())
        {
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new(format!("{} {}", icons::WARNING, warn))
                    .color(crate::theme::warning_color(is_dark))
                    .size(10.5),
            );
        }

        ui.add_space(8.0);
        self.render_quick_transform_text_picker(ui, is_dark);
        ui.add_space(6.0);
        self.render_quick_transform_image_picker(ui, is_dark);
    }

    pub(super) fn render_builtin_transform_category_items(
        ui: &mut egui::Ui,
        is_dark: bool,
        cat: crate::transform::TransformCategory,
        current_spec: &str,
    ) -> Option<String> {
        ui.label(
            egui::RichText::new(cat.label())
                .size(10.5)
                .strong()
                .color(crate::theme::text_secondary(is_dark)),
        );
        let mut selected = None;
        for &t in crate::transform::TextTransform::ALL
            .iter()
            .filter(|t| t.category() == cat)
        {
            let spec = format!("builtin:{}", t.id());
            let is_sel = current_spec == spec;
            if ui.selectable_label(is_sel, t.label()).clicked() && !is_sel {
                selected = Some(spec);
            }
        }
        ui.separator();
        selected
    }

    pub(super) fn render_script_picker_items(
        ui: &mut egui::Ui,
        is_dark: bool,
        heading: Option<&str>,
        scripts: &[(String, String)],
        current_spec: &str,
    ) -> Option<String> {
        if scripts.is_empty() {
            return None;
        }
        if let Some(title) = heading {
            ui.label(
                egui::RichText::new(title)
                    .size(10.5)
                    .strong()
                    .color(crate::theme::text_secondary(is_dark)),
            );
        }
        let mut selected = None;
        for (filename, name) in scripts {
            let spec = format!("script:{filename}");
            let is_sel = current_spec == spec;
            if ui.selectable_label(is_sel, name).clicked() && !is_sel {
                selected = Some(spec);
            }
        }
        selected
    }

    pub(super) fn render_quick_transform_text_picker(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        const CATEGORIES: &[crate::transform::TransformCategory] = &[
            crate::transform::TransformCategory::AiPrompt,
            crate::transform::TransformCategory::Excel,
            crate::transform::TransformCategory::PowerBi,
            crate::transform::TransformCategory::Cleanup,
            crate::transform::TransformCategory::Case,
            crate::transform::TransformCategory::Lines,
            crate::transform::TransformCategory::Developer,
            crate::transform::TransformCategory::Url,
        ];

        let (selected_label, is_missing) = self.quick_transform_text_display_label();
        let text_scripts: Vec<(String, String)> = self
            .script_registry
            .scripts()
            .iter()
            .filter(|s| s.target == crate::script::ScriptTarget::Text)
            .map(|s| (s.filename.clone(), s.name.clone()))
            .collect();

        let s = &crate::i18n::current().settings;
        let mut new_spec: Option<String> = None;
        Self::settings_row(
            ui,
            is_dark,
            &s.quick_transform_text_label,
            Some(&s.quick_transform_text_desc),
            220.0,
            |ui| {
                egui::ComboBox::from_id_salt("quick_transform_text_picker")
                    .selected_text(&selected_label)
                    .width(210.0)
                    .show_ui(ui, |ui| {
                        for &cat in CATEGORIES {
                            if let Some(spec) = Self::render_builtin_transform_category_items(
                                ui,
                                is_dark,
                                cat,
                                &self.settings.quick_transform_text,
                            ) {
                                new_spec = Some(spec);
                            }
                        }
                        if let Some(spec) = Self::render_script_picker_items(
                            ui,
                            is_dark,
                            Some(&s.quick_transform_custom_scripts),
                            &text_scripts,
                            &self.settings.quick_transform_text,
                        ) {
                            new_spec = Some(spec);
                        }
                    });
            },
        );
        if is_missing {
            ui.label(
                egui::RichText::new(format!(
                    "{} {}",
                    icons::WARNING,
                    crate::i18n::current().settings.text_transform_unavailable
                ))
                .color(crate::theme::warning_color(is_dark))
                .size(10.5),
            );
        }
        if let Some(spec) = new_spec {
            self.settings.quick_transform_text = spec;
            let (label, _) = self.quick_transform_text_display_label();
            if self.persist_settings() {
                self.show_toast(&format!(
                    "{} {}",
                    icons::CHECK,
                    crate::i18n::fmt1(
                        &crate::i18n::current().settings.quick_transform_text_set,
                        &label
                    )
                ));
            }
        }
    }

    pub(super) fn render_image_transform_category_items(
        ui: &mut egui::Ui,
        is_dark: bool,
        cat: crate::image_transform::ImageTransformCategory,
        current_spec: &str,
    ) -> Option<String> {
        ui.label(
            egui::RichText::new(cat.label())
                .size(10.5)
                .strong()
                .color(crate::theme::text_secondary(is_dark)),
        );
        let mut selected = None;
        for &transform in crate::image_transform::ImageTransform::ALL
            .iter()
            .filter(|t| t.category() == cat)
        {
            let spec = format!("builtin:{}", transform.id());
            let is_sel = current_spec == spec;
            let resp = ui
                .selectable_label(is_sel, transform.label())
                .on_hover_text(transform.tooltip());
            if resp.clicked() && !is_sel {
                selected = Some(spec);
            }
        }
        ui.separator();
        selected
    }

    pub(super) fn render_quick_transform_image_picker(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let (selected_label, is_missing) = self.quick_transform_image_display_label();
        let image_scripts: Vec<(String, String)> = self
            .script_registry
            .scripts()
            .iter()
            .filter(|s| s.target == crate::script::ScriptTarget::Image)
            .map(|s| (s.filename.clone(), s.name.clone()))
            .collect();

        let s = &crate::i18n::current().settings;
        let wb = &crate::i18n::current().workbench;
        let mut new_spec: Option<String> = None;
        Self::settings_row(
            ui,
            is_dark,
            &s.quick_transform_image_label,
            Some(&s.quick_transform_image_desc),
            220.0,
            |ui| {
                egui::ComboBox::from_id_salt("quick_transform_image_picker")
                    .selected_text(&selected_label)
                    .width(210.0)
                    .show_ui(ui, |ui| {
                        let none_sel = self.settings.quick_transform_image.is_empty();
                        if ui
                            .selectable_label(none_sel, &s.quick_transform_image_none)
                            .clicked()
                            && !none_sel
                        {
                            new_spec = Some(String::new());
                        }
                        ui.separator();
                        ui.label(
                            egui::RichText::new(&wb.image_transforms_heading)
                                .size(10.5)
                                .strong()
                                .color(crate::theme::text_secondary(is_dark)),
                        );
                        for cat in crate::image_transform::ImageTransformCategory::ALL {
                            if let Some(spec) = Self::render_image_transform_category_items(
                                ui,
                                is_dark,
                                cat,
                                &self.settings.quick_transform_image,
                            ) {
                                new_spec = Some(spec);
                            }
                        }
                        if !image_scripts.is_empty() {
                            if let Some(spec) = Self::render_script_picker_items(
                                ui,
                                is_dark,
                                Some(&wb.image_scripts_heading),
                                &image_scripts,
                                &self.settings.quick_transform_image,
                            ) {
                                new_spec = Some(spec);
                            }
                        }
                    });
            },
        );
        if is_missing {
            ui.label(
                egui::RichText::new(format!(
                    "{} {}",
                    icons::WARNING,
                    crate::i18n::current().settings.image_script_unavailable
                ))
                .color(crate::theme::warning_color(is_dark))
                .size(10.5),
            );
        }
        if let Some(spec) = new_spec {
            self.settings.quick_transform_image = spec;
            let (label, _) = self.quick_transform_image_display_label();
            if self.persist_settings() {
                self.show_toast(&format!(
                    "{} {}",
                    icons::CHECK,
                    crate::i18n::fmt1(
                        &crate::i18n::current().settings.quick_transform_image_set,
                        &label
                    )
                ));
            }
        }
    }
}
