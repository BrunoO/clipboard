use super::{ActiveView, ClipboardApp};
use crate::icons;
use eframe::egui;

const SIDEBAR_MIN_WIDTH: f32 = 520.0;
const SIDEBAR_WIDTH: f32 = 162.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(crate) enum SettingsSection {
    #[default]
    General,
    Shortcuts,
    Security,
    Developer,
    Diagnostics,
}

impl SettingsSection {
    const ALL: [Self; 5] = [
        Self::General,
        Self::Shortcuts,
        Self::Security,
        Self::Developer,
        Self::Diagnostics,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Shortcuts => "Shortcuts",
            Self::Security => "Vault & Security",
            Self::Developer => "Developer Tools",
            Self::Diagnostics => "Logs & About",
        }
    }

    const fn short_label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Shortcuts => "Shortcuts",
            Self::Security => "Security",
            Self::Developer => "Tools",
            Self::Diagnostics => "About",
        }
    }

    const fn icon(self) -> &'static str {
        match self {
            Self::General => icons::SLIDERS,
            Self::Shortcuts => icons::KEYBOARD,
            Self::Security => icons::SHIELD_CHECK,
            Self::Developer => icons::CODE,
            Self::Diagnostics => icons::INFO,
        }
    }
}

#[derive(Clone, Copy)]
enum HotkeyRowAction {
    None,
    StartRecording,
    Cancel,
    Clear,
    Reset,
    ManualEdit,
}

impl ClipboardApp {
    fn settings_card<R>(
        ui: &mut egui::Ui,
        is_dark: bool,
        add_contents: impl FnOnce(&mut egui::Ui) -> R,
    ) -> R {
        let fill = crate::theme::card_fill(is_dark, false);
        let stroke = crate::theme::card_stroke(is_dark, false);
        let shadow = crate::theme::card_shadow(is_dark, false);

        egui::Frame::new()
            .corner_radius(crate::theme::card_rounding())
            .fill(fill)
            .stroke(stroke)
            .shadow(shadow)
            .inner_margin(egui::Margin::symmetric(14, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                add_contents(ui)
            })
            .inner
    }

    fn settings_card_header(
        ui: &mut egui::Ui,
        is_dark: bool,
        icon: &str,
        title: &str,
        subtitle: Option<&str>,
    ) {
        ui.label(icons::label_job(
            icon,
            false,
            title,
            13.0,
            crate::theme::text_primary(is_dark),
        ));
        if let Some(sub) = subtitle {
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new(sub)
                    .color(crate::theme::text_secondary(is_dark))
                    .size(11.0),
            );
        }
        ui.add_space(8.0);
    }

    fn settings_row(
        ui: &mut egui::Ui,
        is_dark: bool,
        title: &str,
        subtitle: Option<&str>,
        control_reserve: f32,
        add_control: impl FnOnce(&mut egui::Ui),
    ) {
        ui.horizontal(|ui| {
            let text_width = (ui.available_width() - control_reserve).max(120.0);
            ui.allocate_ui_with_layout(
                egui::vec2(text_width, 0.0),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    ui.label(
                        egui::RichText::new(title)
                            .size(12.0)
                            .color(crate::theme::text_primary(is_dark)),
                    );
                    if let Some(sub) = subtitle {
                        ui.label(
                            egui::RichText::new(sub)
                                .size(10.5)
                                .color(crate::theme::text_secondary(is_dark)),
                        );
                    }
                },
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                add_control(ui);
            });
        });
    }

    fn toggle_switch(ui: &mut egui::Ui, on: &mut bool, is_dark: bool) -> egui::Response {
        let desired_size = egui::vec2(36.0, 20.0);
        let (rect, mut response) = ui.allocate_exact_size(desired_size, egui::Sense::click());
        if response.clicked() {
            *on = !*on;
            response.mark_changed();
        }
        response = response.on_hover_cursor(egui::CursorIcon::PointingHand);

        if ui.is_rect_visible(rect) {
            let how_on = ui.ctx().animate_bool_responsive(response.id, *on);
            let radius = rect.height() * 0.5;
            let off_fill = if is_dark {
                egui::Color32::from_rgb(66, 66, 72)
            } else {
                egui::Color32::from_rgb(198, 198, 206)
            };
            let on_fill = crate::theme::accent_color(is_dark);
            let bg_fill = off_fill.lerp_to_gamma(on_fill, how_on);

            ui.painter().rect_filled(rect, radius, bg_fill);
            let knob_margin = 2.5;
            let knob_radius = radius - knob_margin;
            let knob_x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), how_on);
            ui.painter().circle_filled(
                egui::pos2(knob_x, rect.center().y),
                knob_radius,
                egui::Color32::WHITE,
            );
        }
        response
    }

    pub(super) fn render_settings_panel(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let use_sidebar = ui.available_width() >= SIDEBAR_MIN_WIDTH;

        // Sticky top header so Back (ESC) is always reachable regardless of scroll position.
        egui::Panel::top("settings_sticky_header")
            .frame(
                egui::Frame::new()
                    .fill(crate::theme::panel_background(is_dark))
                    .stroke(egui::Stroke::new(
                        1.0,
                        crate::theme::bottom_panel_stroke(is_dark),
                    ))
                    .inner_margin(egui::Margin::symmetric(14, 10)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(icons::label_job(
                        icons::GEAR,
                        false,
                        "Preferences",
                        15.0,
                        crate::theme::text_primary(is_dark),
                    ));
                    ui.label(
                        egui::RichText::new(format!(
                            "·  {}",
                            self.dialogs.settings_section.label()
                        ))
                        .size(12.5)
                        .color(crate::theme::text_secondary(is_dark)),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(format!("{} Back (ESC)", icons::ARROW_LEFT))
                            .on_hover_text("Return to clipboard history")
                            .clicked()
                        {
                            self.active_view = ActiveView::History;
                        }
                    });
                });
            });

        if use_sidebar {
            self.render_settings_sidebar(ui, is_dark);
        } else {
            self.render_settings_narrow_nav(ui, is_dark);
        }

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(crate::theme::panel_background(is_dark))
                    .inner_margin(egui::Margin::symmetric(14, 12)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("settings_content_scroll", self.dialogs.settings_section))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        match self.dialogs.settings_section {
                            SettingsSection::General => {
                                self.render_appearance_settings_group(ui, is_dark);
                                ui.add_space(10.0);
                                self.render_behavior_settings_group(ui, is_dark);
                            }
                            SettingsSection::Shortcuts => {
                                self.render_hotkey_settings_group(ui, is_dark);
                            }
                            SettingsSection::Security => {
                                self.render_security_settings_group(ui, is_dark);
                            }
                            SettingsSection::Developer => {
                                self.render_scripts_settings_group(ui, is_dark);
                                if crate::platform::shell_history_import_supported() {
                                    ui.add_space(10.0);
                                    self.render_shell_history_settings_group(ui, is_dark);
                                }
                            }
                            SettingsSection::Diagnostics => {
                                self.render_logging_settings_group(ui, is_dark);
                                ui.add_space(10.0);
                                self.render_about_settings_group(ui, is_dark);
                            }
                        }
                        ui.add_space(8.0);
                    });
            });
    }

    fn render_settings_sidebar(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let sidebar_bg = if is_dark {
            egui::Color32::from_rgb(26, 26, 29)
        } else {
            egui::Color32::from_rgb(235, 235, 242)
        };
        egui::Panel::left("settings_sidebar")
            .exact_size(SIDEBAR_WIDTH)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(sidebar_bg)
                    .stroke(egui::Stroke::new(
                        1.0,
                        crate::theme::bottom_panel_stroke(is_dark),
                    ))
                    .inner_margin(egui::Margin::symmetric(8, 10)),
            )
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                let accent = crate::theme::accent_color(is_dark);
                for section in SettingsSection::ALL {
                    let selected = self.dialogs.settings_section == section;
                    let fill = if selected {
                        accent.gamma_multiply(if is_dark { 0.22 } else { 0.14 })
                    } else {
                        egui::Color32::TRANSPARENT
                    };
                    let text_color = if selected {
                        accent
                    } else {
                        crate::theme::text_primary(is_dark)
                    };
                    let button = egui::Button::new(icons::label_job(
                        section.icon(),
                        selected,
                        section.label(),
                        12.0,
                        text_color,
                    ))
                    .fill(fill)
                    .stroke(if selected {
                        egui::Stroke::new(1.0, accent.gamma_multiply(0.4))
                    } else {
                        egui::Stroke::NONE
                    })
                    .corner_radius(crate::theme::button_rounding())
                    .min_size(egui::vec2(ui.available_width(), 30.0));

                    if ui
                        .with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                            ui.add(button)
                        })
                        .inner
                        .clicked()
                    {
                        self.dialogs.settings_section = section;
                    }
                }
            });
    }

    fn render_settings_narrow_nav(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        egui::Panel::top("settings_narrow_nav")
            .frame(
                egui::Frame::new()
                    .fill(crate::theme::panel_background(is_dark))
                    .stroke(egui::Stroke::new(
                        1.0,
                        crate::theme::bottom_panel_stroke(is_dark),
                    ))
                    .inner_margin(egui::Margin::symmetric(10, 6)),
            )
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(5.0, 5.0);
                    let accent = crate::theme::accent_color(is_dark);
                    for section in SettingsSection::ALL {
                        let selected = self.dialogs.settings_section == section;
                        let (fill, text_color) = if selected {
                            (accent, egui::Color32::WHITE)
                        } else {
                            (
                                crate::theme::card_fill(is_dark, false),
                                crate::theme::text_primary(is_dark),
                            )
                        };
                        let btn = egui::Button::new(icons::label_job(
                            section.icon(),
                            selected,
                            section.short_label(),
                            11.0,
                            text_color,
                        ))
                        .fill(fill)
                        .stroke(crate::theme::card_stroke(is_dark, selected))
                        .corner_radius(crate::theme::pill_rounding());
                        if ui.add(btn).clicked() {
                            self.dialogs.settings_section = section;
                        }
                    }
                });
            });
    }

    fn render_appearance_settings_group(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        Self::settings_card(ui, is_dark, |ui| {
            Self::settings_card_header(ui, is_dark, icons::PALETTE, "Appearance", None);

            let current_theme = self.settings.theme;
            let mut selected_theme = current_theme;
            let mut changed = false;
            Self::settings_row(
                ui,
                is_dark,
                "Theme",
                Some("Light, Dark, or follow your operating system appearance"),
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
                        "{} Theme changed to {}",
                        icons::CHECK,
                        selected_theme.display_name()
                    ));
                }
            }

            ui.separator();

            self.render_language_setting_row(ui, is_dark);

            ui.separator();

            let current_ui_mode = self.settings.ui_mode;
            let mut selected_ui_mode = current_ui_mode;
            let mut mode_changed = false;
            Self::settings_row(
                ui,
                is_dark,
                "Interface mode",
                Some("Full cards with tabs, or Minimal compact view (search + dense list)"),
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
                                    .selectable_value(
                                        &mut selected_ui_mode,
                                        mode,
                                        mode.display_name(),
                                    )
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
                        "{} Interface mode set to {}",
                        icons::CHECK,
                        selected_ui_mode.display_name()
                    ));
                }
            }

            ui.separator();
            self.render_invisible_chars_setting_row(ui, is_dark);
        });
    }

    fn render_language_setting_row(&mut self, ui: &mut egui::Ui, is_dark: bool) {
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

    fn render_invisible_chars_setting_row(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let current_invis = self.settings.invisible_chars_mode;
        let mut selected_invis = current_invis;
        let mut invis_changed = false;
        Self::settings_row(
            ui,
            is_dark,
            "Invisible & special characters",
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
                    "{} Invisible characters: {}",
                    icons::CHECK,
                    selected_invis.display_name()
                ));
            }
        }
    }

    fn render_hotkey_settings_group(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        Self::settings_card(ui, is_dark, |ui| {
            ui.label(
                egui::RichText::new(format!("{} Global Shortcuts", icons::KEYBOARD))
                    .color(crate::theme::text_primary(is_dark))
                    .strong(),
            );
            ui.label(
                egui::RichText::new(
                    "Click a shortcut box to record a new combination, or clear it to disable.",
                )
                .color(crate::theme::text_secondary(is_dark))
                .size(11.0),
            );
            ui.add_space(8.0);

            ui.label(
                egui::RichText::new("Toggle Window")
                    .color(crate::theme::text_primary(is_dark))
                    .size(12.0)
                    .strong(),
            );
            ui.label(
                egui::RichText::new("Summon or hide the clipboard manager from anywhere.")
                    .color(crate::theme::text_secondary(is_dark))
                    .size(10.5),
            );
            ui.add_space(4.0);
            self.render_hotkey_editor_row(ui, is_dark, crate::hotkey::HotkeyAction::ToggleWindow);
            if let Some(warn) = self
                .settings
                .toggle_hotkey_parsed()
                .and_then(|p| p.soft_conflict_warning())
            {
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(format!("{} {warn}", icons::WARNING))
                        .color(crate::theme::warning_color(is_dark))
                        .size(10.5),
                );
            }

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);

            ui.label(
                egui::RichText::new("Paste Next (Paste Stack)")
                    .color(crate::theme::text_primary(is_dark))
                    .size(12.0)
                    .strong(),
            );
            ui.label(
                egui::RichText::new(
                    "Paste history entries sequentially without opening the window (LIFO by default, or FIFO from the NEXT marker).",
                )
                .color(crate::theme::text_secondary(is_dark))
                .size(10.5),
            );
            ui.add_space(4.0);
            self.render_hotkey_editor_row(ui, is_dark, crate::hotkey::HotkeyAction::PasteNext);
            if let Some(warn) = self
                .settings
                .paste_next_hotkey_parsed()
                .and_then(|p| p.soft_conflict_warning())
            {
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(format!("{} {warn}", icons::WARNING))
                        .color(crate::theme::warning_color(is_dark))
                        .size(10.5),
                );
            }

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);

            self.render_quick_transform_settings_subsection(ui, is_dark);
            self.render_hotkey_collision_banners(ui, is_dark);
            self.render_hotkey_registration_status(ui, is_dark);
        });
    }

    fn render_hotkey_collision_banners(&self, ui: &mut egui::Ui, is_dark: bool) {
        if self.settings.has_paste_next_collision() {
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(format!(
                    "{} Paste Next is paused because it matches Toggle Window. Record a different binding to re-enable it.",
                    icons::WARNING
                ))
                .color(crate::theme::warning_color(is_dark))
                .size(10.5),
            );
        }
        if self.settings.has_quick_transform_collision() {
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(format!(
                    "{} Quick Transform is paused because it collides with another shortcut. Record a different binding to re-enable it.",
                    icons::WARNING
                ))
                .color(crate::theme::warning_color(is_dark))
                .size(10.5),
            );
        }
        if !self.settings.has_hotkey_collision() {
            if let Some(err) = &self.dialogs.hotkey_conflict_error {
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(format!("{} {err}", icons::WARNING))
                        .color(crate::theme::warning_color(is_dark))
                        .size(10.5),
                );
            }
        }
    }

    fn quick_transform_text_display_label(&self) -> (String, bool) {
        let spec = self.settings.quick_transform_text.trim();
        if let Some(id) = spec.strip_prefix("builtin:") {
            if let Some(t) = crate::transform::TextTransform::from_id(id) {
                return (t.label().to_string(), false);
            }
            return (format!("Unknown transform ({id})"), true);
        }
        if let Some(filename) = spec.strip_prefix("script:") {
            if let Some(script) =
                self.script_registry.scripts().iter().find(|s| {
                    s.filename == filename && s.target == crate::script::ScriptTarget::Text
                })
            {
                return (format!("Script: {}", script.name), false);
            }
            return (format!("Missing script ({filename})"), true);
        }
        ("None".to_string(), false)
    }

    fn quick_transform_image_display_label(&self) -> (String, bool) {
        let spec = self.settings.quick_transform_image.trim();
        if spec.is_empty() {
            return ("None (disabled for images)".to_string(), false);
        }
        if let Some(filename) = spec.strip_prefix("script:") {
            if let Some(script) =
                self.script_registry.scripts().iter().find(|s| {
                    s.filename == filename && s.target == crate::script::ScriptTarget::Image
                })
            {
                return (format!("Script: {}", script.name), false);
            }
            return (format!("Missing script ({filename})"), true);
        }
        (format!("Unknown ({spec})"), true)
    }

    fn render_quick_transform_settings_subsection(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        ui.label(
            egui::RichText::new("Quick Transform")
                .color(crate::theme::text_primary(is_dark))
                .size(12.0)
                .strong(),
        );
        ui.label(
            egui::RichText::new(
                "Run your preferred transform on the latest entry (or selected card when open) and auto-paste it without duplicating history. Masked secrets are skipped.",
            )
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
                egui::RichText::new(format!("{} {warn}", icons::WARNING))
                    .color(crate::theme::warning_color(is_dark))
                    .size(10.5),
            );
        }

        ui.add_space(8.0);
        self.render_quick_transform_text_picker(ui, is_dark);
        ui.add_space(6.0);
        self.render_quick_transform_image_picker(ui, is_dark);
    }

    fn render_builtin_transform_category_items(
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

    fn render_script_picker_items(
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

    fn render_quick_transform_text_picker(&mut self, ui: &mut egui::Ui, is_dark: bool) {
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

        let mut new_spec: Option<String> = None;
        Self::settings_row(
            ui,
            is_dark,
            "Text / code / URL transform",
            Some("Applied to text, code, URL, and color entries"),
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
                            Some("Custom Scripts (Rhai)"),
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
                    "{} The configured text transform is unavailable — select another.",
                    icons::WARNING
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
                    "{} Quick Transform (text) set to {label}",
                    icons::CHECK
                ));
            }
        }
    }

    fn render_quick_transform_image_picker(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let (selected_label, is_missing) = self.quick_transform_image_display_label();
        let image_scripts: Vec<(String, String)> = self
            .script_registry
            .scripts()
            .iter()
            .filter(|s| s.target == crate::script::ScriptTarget::Image)
            .map(|s| (s.filename.clone(), s.name.clone()))
            .collect();

        let mut new_spec: Option<String> = None;
        Self::settings_row(
            ui,
            is_dark,
            "Image transform (optional)",
            Some("Custom Rhai image script applied when the latest entry is an image"),
            220.0,
            |ui| {
                egui::ComboBox::from_id_salt("quick_transform_image_picker")
                    .selected_text(&selected_label)
                    .width(210.0)
                    .show_ui(ui, |ui| {
                        let none_sel = self.settings.quick_transform_image.is_empty();
                        if ui
                            .selectable_label(none_sel, "None (disabled for images)")
                            .clicked()
                            && !none_sel
                        {
                            new_spec = Some(String::new());
                        }
                        if !image_scripts.is_empty() {
                            ui.separator();
                            for (filename, name) in &image_scripts {
                                let spec = format!("script:{filename}");
                                let is_sel = self.settings.quick_transform_image == spec;
                                if ui.selectable_label(is_sel, name).clicked() && !is_sel {
                                    new_spec = Some(spec);
                                }
                            }
                        }
                    });
            },
        );
        if is_missing {
            ui.label(
                egui::RichText::new(format!(
                    "{} The configured image script is unavailable — select another or None.",
                    icons::WARNING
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
                    "{} Quick Transform (image) set to {label}",
                    icons::CHECK
                ));
            }
        }
    }

    fn render_keycap_pill(ui: &mut egui::Ui, label: &str, is_dark: bool, accented: bool) {
        let accent = crate::theme::accent_color(is_dark);
        let fill = if accented {
            accent.gamma_multiply(if is_dark { 0.22 } else { 0.12 })
        } else if is_dark {
            egui::Color32::from_rgb(56, 56, 62)
        } else {
            egui::Color32::from_rgb(236, 236, 241)
        };
        let stroke = if accented {
            egui::Stroke::new(1.0, accent.gamma_multiply(0.65))
        } else {
            crate::theme::card_stroke(is_dark, false)
        };
        let text_color = if accented {
            accent
        } else {
            crate::theme::text_primary(is_dark)
        };

        egui::Frame::new()
            .corner_radius(egui::CornerRadius::same(5))
            .fill(fill)
            .stroke(stroke)
            .inner_margin(egui::Margin::symmetric(7, 2))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new(label)
                        .size(11.5)
                        .color(text_color)
                        .strong(),
                );
            });
    }

    fn render_manual_hotkey_editor(
        &mut self,
        ui: &mut egui::Ui,
        is_dark: bool,
        action: crate::hotkey::HotkeyAction,
    ) {
        let hint = match action {
            crate::hotkey::HotkeyAction::ToggleWindow => "e.g. Ctrl+Shift+V or Ctrl+ù",
            crate::hotkey::HotkeyAction::PasteNext => "e.g. Cmd+Option+V or Ctrl+Alt+V",
            crate::hotkey::HotkeyAction::QuickTransform => "e.g. Cmd+Option+T or Ctrl+Alt+T",
        };
        let mut should_apply = false;
        let mut should_cancel = false;
        ui.horizontal(|ui| {
            let pending = match action {
                crate::hotkey::HotkeyAction::ToggleWindow => {
                    &mut self.dialogs.pending_toggle_hotkey
                }
                crate::hotkey::HotkeyAction::PasteNext => {
                    &mut self.dialogs.pending_paste_next_hotkey
                }
                crate::hotkey::HotkeyAction::QuickTransform => {
                    &mut self.dialogs.pending_quick_transform_hotkey
                }
            };
            let response = ui.add(
                egui::TextEdit::singleline(pending)
                    .hint_text(hint)
                    .desired_width(190.0),
            );
            if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                should_apply = true;
            }
            if ui.button("Save").clicked() {
                should_apply = true;
            }
            if ui.button("Cancel").clicked() {
                should_cancel = true;
            }
        });
        if should_apply {
            match action {
                crate::hotkey::HotkeyAction::ToggleWindow => self.apply_toggle_hotkey(),
                crate::hotkey::HotkeyAction::PasteNext => self.apply_paste_next_hotkey(),
                crate::hotkey::HotkeyAction::QuickTransform => {
                    self.apply_quick_transform_hotkey();
                }
            }
        } else if should_cancel {
            self.cancel_recording_hotkey(action);
        }
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new("Format: Modifier+Key (Ctrl, Alt, Shift, Cmd)")
                .color(crate::theme::text_secondary(is_dark))
                .size(10.0),
        );
    }

    fn render_hotkey_recorder_box_contents(
        ui: &mut egui::Ui,
        current_binding: &str,
        is_dark: bool,
        is_recording: bool,
    ) {
        let accent = crate::theme::accent_color(is_dark);
        ui.set_min_width(180.0);
        ui.set_min_height(20.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if is_recording {
                let held_mods = super::active_modifier_labels(ui.input(|i| i.modifiers));
                if held_mods.is_empty() {
                    ui.label(
                        egui::RichText::new("Press shortcut…")
                            .color(accent)
                            .size(12.0)
                            .strong(),
                    );
                } else {
                    for m in held_mods {
                        Self::render_keycap_pill(ui, m, is_dark, true);
                        ui.label(
                            egui::RichText::new("+")
                                .size(11.0)
                                .color(crate::theme::text_secondary(is_dark)),
                        );
                    }
                    Self::render_keycap_pill(ui, "…", is_dark, true);
                }
            } else if current_binding.is_empty() {
                ui.label(
                    egui::RichText::new("Disabled — click to record…")
                        .color(crate::theme::text_secondary(is_dark))
                        .size(12.0),
                );
            } else {
                for (idx, part) in current_binding
                    .split('+')
                    .map(str::trim)
                    .filter(|p| !p.is_empty())
                    .enumerate()
                {
                    if idx > 0 {
                        ui.label(
                            egui::RichText::new("+")
                                .size(11.0)
                                .color(crate::theme::text_secondary(is_dark)),
                        );
                    }
                    Self::render_keycap_pill(ui, part, is_dark, false);
                }
            }
        });
    }

    const fn is_hotkey_recording(&self, action: crate::hotkey::HotkeyAction) -> bool {
        match action {
            crate::hotkey::HotkeyAction::ToggleWindow => self.dialogs.recording_toggle_hotkey,
            crate::hotkey::HotkeyAction::PasteNext => self.dialogs.recording_paste_next_hotkey,
            crate::hotkey::HotkeyAction::QuickTransform => {
                self.dialogs.recording_quick_transform_hotkey
            }
        }
    }

    fn hotkey_row_descriptors(
        &self,
        action: crate::hotkey::HotkeyAction,
    ) -> (bool, String, String, &'static str) {
        match action {
            crate::hotkey::HotkeyAction::ToggleWindow => (
                self.dialogs.manual_toggle_hotkey_edit,
                self.settings.toggle_hotkey.clone(),
                crate::settings::default_toggle_hotkey(),
                "toggle_hotkey_recorder_box",
            ),
            crate::hotkey::HotkeyAction::PasteNext => (
                self.dialogs.manual_paste_next_hotkey_edit,
                self.settings.paste_next_hotkey.clone(),
                crate::settings::default_paste_next_hotkey(),
                "paste_next_hotkey_recorder_box",
            ),
            crate::hotkey::HotkeyAction::QuickTransform => (
                self.dialogs.manual_quick_transform_hotkey_edit,
                self.settings.quick_transform_hotkey.clone(),
                crate::settings::default_quick_transform_hotkey(),
                "quick_transform_hotkey_recorder_box",
            ),
        }
    }

    fn render_hotkey_editor_row(
        &mut self,
        ui: &mut egui::Ui,
        is_dark: bool,
        action: crate::hotkey::HotkeyAction,
    ) {
        let (is_manual, current_binding, default_binding, box_id) =
            self.hotkey_row_descriptors(action);
        if is_manual {
            self.render_manual_hotkey_editor(ui, is_dark, action);
            return;
        }

        let is_recording = self.is_hotkey_recording(action);

        let accent = crate::theme::accent_color(is_dark);
        let box_fill = if is_recording {
            accent.gamma_multiply(if is_dark { 0.12 } else { 0.07 })
        } else {
            crate::theme::card_fill(is_dark, false)
        };
        let box_stroke = if is_recording {
            egui::Stroke::new(1.5, accent)
        } else {
            crate::theme::card_stroke(is_dark, false)
        };

        let mut row_action = HotkeyRowAction::None;
        let is_default = current_binding == default_binding;
        ui.horizontal(|ui| {
            let frame_resp = egui::Frame::new()
                .corner_radius(egui::CornerRadius::same(7))
                .fill(box_fill)
                .stroke(box_stroke)
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    Self::render_hotkey_recorder_box_contents(
                        ui,
                        &current_binding,
                        is_dark,
                        is_recording,
                    );
                })
                .response;

            let click_resp = ui
                .interact(
                    frame_resp.rect,
                    ui.scope_id().with(box_id),
                    egui::Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(if is_recording {
                    "Listening for a key combination…"
                } else {
                    "Click to record a new shortcut"
                });

            if click_resp.clicked() && !is_recording {
                row_action = HotkeyRowAction::StartRecording;
            }

            let btn_action = Self::render_hotkey_row_buttons(
                ui,
                is_recording,
                !current_binding.is_empty(),
                is_default,
                &default_binding,
            );
            if !matches!(btn_action, HotkeyRowAction::None) {
                row_action = btn_action;
            }
        });

        self.apply_hotkey_row_ui_action(action, row_action);

        let still_recording = self.is_hotkey_recording(action);
        Self::render_hotkey_recorder_hint(
            ui,
            is_dark,
            still_recording,
            self.dialogs.hotkey_recording_hint.as_deref(),
        );
    }

    fn render_hotkey_row_buttons(
        ui: &mut egui::Ui,
        is_recording: bool,
        has_binding: bool,
        is_default: bool,
        default_binding: &str,
    ) -> HotkeyRowAction {
        if is_recording {
            return if ui.button("Cancel").clicked() {
                HotkeyRowAction::Cancel
            } else {
                HotkeyRowAction::None
            };
        }
        let clear_clicked = has_binding && ui.button("Clear").clicked();
        let reset_clicked = !is_default
            && !default_binding.is_empty()
            && ui
                .button("Reset")
                .on_hover_text(format!("Reset to default ({default_binding})"))
                .clicked();
        let manual_clicked = ui
            .button("Type")
            .on_hover_text("Enter shortcut text manually")
            .clicked();

        if clear_clicked {
            HotkeyRowAction::Clear
        } else if reset_clicked {
            HotkeyRowAction::Reset
        } else if manual_clicked {
            HotkeyRowAction::ManualEdit
        } else {
            HotkeyRowAction::None
        }
    }

    fn apply_hotkey_row_ui_action(
        &mut self,
        action: crate::hotkey::HotkeyAction,
        row_action: HotkeyRowAction,
    ) {
        match row_action {
            HotkeyRowAction::None => {}
            HotkeyRowAction::StartRecording => match action {
                crate::hotkey::HotkeyAction::ToggleWindow => self.start_recording_toggle_hotkey(),
                crate::hotkey::HotkeyAction::PasteNext => self.start_recording_paste_next_hotkey(),
                crate::hotkey::HotkeyAction::QuickTransform => {
                    self.start_recording_quick_transform_hotkey();
                }
            },
            HotkeyRowAction::Cancel => self.cancel_recording_hotkey(action),
            HotkeyRowAction::Clear => self.clear_hotkey(action),
            HotkeyRowAction::Reset => match action {
                crate::hotkey::HotkeyAction::ToggleWindow => self.reset_toggle_hotkey(),
                crate::hotkey::HotkeyAction::PasteNext => self.reset_paste_next_hotkey(),
                crate::hotkey::HotkeyAction::QuickTransform => {
                    self.clear_quick_transform_hotkey();
                }
            },
            HotkeyRowAction::ManualEdit => {
                self.cancel_all_hotkey_recorders();
                match action {
                    crate::hotkey::HotkeyAction::ToggleWindow => {
                        self.dialogs.manual_toggle_hotkey_edit = true;
                        self.dialogs
                            .pending_toggle_hotkey
                            .clone_from(&self.settings.toggle_hotkey);
                    }
                    crate::hotkey::HotkeyAction::PasteNext => {
                        self.dialogs.manual_paste_next_hotkey_edit = true;
                        self.dialogs
                            .pending_paste_next_hotkey
                            .clone_from(&self.settings.paste_next_hotkey);
                    }
                    crate::hotkey::HotkeyAction::QuickTransform => {
                        self.dialogs.manual_quick_transform_hotkey_edit = true;
                        self.dialogs
                            .pending_quick_transform_hotkey
                            .clone_from(&self.settings.quick_transform_hotkey);
                    }
                }
            }
        }
    }

    fn render_hotkey_recorder_hint(
        ui: &mut egui::Ui,
        is_dark: bool,
        is_recording: bool,
        recording_hint: Option<&str>,
    ) {
        ui.add_space(4.0);
        if is_recording {
            let accent = crate::theme::accent_color(is_dark);
            let (hint_text, hint_color) = recording_hint.map_or_else(
                || {
                    (
                        "Esc to cancel · Backspace to clear",
                        crate::theme::text_secondary(is_dark),
                    )
                },
                |hint| (hint, accent),
            );
            ui.label(egui::RichText::new(hint_text).color(hint_color).size(10.5));
        } else {
            ui.label(
                egui::RichText::new(
                    "Click the box to record a shortcut, or use Type for manual entry",
                )
                .color(crate::theme::text_secondary(is_dark))
                .size(10.0),
            );
        }
    }

    fn render_hotkey_registration_status(&self, ui: &mut egui::Ui, is_dark: bool) {
        let Some(service) = &self.services.hotkey_service else {
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(format!(
                    "{} Global shortcuts are unavailable in this session (for example, pure Wayland or OS hotkey manager initialization failed).",
                    icons::WARNING
                ))
                .size(11.0)
                .color(crate::theme::warning_color(is_dark)),
            );
            return;
        };
        let results = service.registration_results();
        if results.is_empty() {
            return;
        }

        ui.add_space(8.0);
        ui.separator();
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new("Registration Status:")
                .color(crate::theme::text_primary(is_dark))
                .strong(),
        );
        for result in results {
            ui.horizontal(|ui| {
                let (icon, color) = if result.success {
                    (icons::CHECK, crate::theme::text_secondary(is_dark))
                } else {
                    (icons::WARNING, crate::theme::warning_color(is_dark))
                };
                ui.label(egui::RichText::new(icon).color(color));
                ui.label(
                    egui::RichText::new(format!("{}: {}", result.action.label(), result.hotkey))
                        .color(color),
                );
                if let Some(err) = &result.error {
                    ui.label(
                        egui::RichText::new(format!("({err})"))
                            .color(crate::theme::text_secondary(is_dark))
                            .size(10.0),
                    );
                }
            });
        }
    }

    /// Updates hotkeys from current settings.
    /// Returns `true` if all requested hotkeys registered successfully (or none were requested).
    pub(super) fn update_hotkeys_from_settings(&mut self) -> bool {
        if let Some(service) = &mut self.services.hotkey_service {
            let toggle = self.settings.active_toggle_hotkey();
            let paste_next = self.settings.active_paste_next_hotkey();
            let quick_transform = self.settings.active_quick_transform_hotkey();
            let results = service.update_hotkeys(toggle, paste_next, quick_transform);
            results.iter().all(|r| r.success)
        } else {
            false
        }
    }

    fn cancel_all_hotkey_recorders(&mut self) {
        self.cancel_recording_toggle_hotkey();
        self.cancel_recording_paste_next_hotkey();
        self.cancel_recording_quick_transform_hotkey();
    }

    pub(super) fn cancel_recording_hotkey(&mut self, action: crate::hotkey::HotkeyAction) {
        match action {
            crate::hotkey::HotkeyAction::ToggleWindow => self.cancel_recording_toggle_hotkey(),
            crate::hotkey::HotkeyAction::PasteNext => self.cancel_recording_paste_next_hotkey(),
            crate::hotkey::HotkeyAction::QuickTransform => {
                self.cancel_recording_quick_transform_hotkey();
            }
        }
    }

    pub(super) fn clear_hotkey(&mut self, action: crate::hotkey::HotkeyAction) {
        match action {
            crate::hotkey::HotkeyAction::ToggleWindow => self.clear_toggle_hotkey(),
            crate::hotkey::HotkeyAction::PasteNext => self.clear_paste_next_hotkey(),
            crate::hotkey::HotkeyAction::QuickTransform => self.clear_quick_transform_hotkey(),
        }
    }

    /// Starts recording a toggle hotkey (cancels any other active hotkey recorder).
    pub(super) fn start_recording_toggle_hotkey(&mut self) {
        self.cancel_all_hotkey_recorders();
        self.dialogs.recording_toggle_hotkey = true;
        self.dialogs.hotkey_conflict_error = None;
    }

    /// Cancels toggle hotkey recording or manual text editing.
    pub(super) fn cancel_recording_toggle_hotkey(&mut self) {
        self.dialogs.recording_toggle_hotkey = false;
        self.dialogs.manual_toggle_hotkey_edit = false;
        self.dialogs.hotkey_recording_hint = None;
        self.dialogs.pending_toggle_hotkey.clear();
    }

    /// Clears the saved toggle hotkey and unregisters it.
    pub(super) fn clear_toggle_hotkey(&mut self) {
        self.settings.toggle_hotkey.clear();
        self.dialogs.hotkey_conflict_error = None;
        let saved = self.persist_settings();
        self.update_hotkeys_from_settings();
        self.cancel_recording_toggle_hotkey();
        if !saved {
            self.show_warning_toast(&format!(
                "{} Shortcut cleared for this session, but the change could not be saved.",
                icons::WARNING
            ));
        }
    }

    /// Resets the toggle hotkey back to the platform default.
    pub(super) fn reset_toggle_hotkey(&mut self) {
        self.dialogs.pending_toggle_hotkey = crate::settings::default_toggle_hotkey();
        self.apply_toggle_hotkey();
    }

    /// Applies the pending toggle hotkey after validating hard conflict rules.
    pub(super) fn apply_toggle_hotkey(&mut self) {
        let parsed = match crate::settings::ParsedHotkey::parse_detailed(
            &self.dialogs.pending_toggle_hotkey,
        ) {
            Ok(parsed) => parsed,
            Err(err) => {
                let msg = err.message();
                self.dialogs.hotkey_conflict_error = Some(msg.clone());
                self.show_warning_toast(&format!("{} {msg}", icons::WARNING));
                if self.dialogs.recording_toggle_hotkey {
                    self.dialogs.hotkey_recording_hint = Some(msg);
                    self.dialogs.pending_toggle_hotkey.clear();
                } else {
                    self.cancel_recording_toggle_hotkey();
                }
                return;
            }
        };

        let other_paste_next = self.settings.paste_next_hotkey_parsed();
        let other_quick_transform = self.settings.quick_transform_hotkey_parsed();
        if let Err(err) = parsed
            .validate_binding_against(&[other_paste_next.as_ref(), other_quick_transform.as_ref()])
        {
            let msg = err.message().to_string();
            self.dialogs.hotkey_conflict_error = Some(msg.clone());
            self.show_warning_toast(&format!("{} {msg}", icons::WARNING));
            if self.dialogs.recording_toggle_hotkey {
                self.dialogs.hotkey_recording_hint = Some(msg);
                self.dialogs.pending_toggle_hotkey.clear();
            } else {
                self.cancel_recording_toggle_hotkey();
            }
            return;
        }

        self.dialogs.hotkey_conflict_error = None;
        self.settings.toggle_hotkey = parsed.format();
        let saved = self.persist_settings();
        let registered = self.update_hotkeys_from_settings();
        if !registered {
            let msg = format!(
                "Could not register {} (may be in use by OS)",
                self.settings.toggle_hotkey
            );
            self.dialogs.hotkey_conflict_error = Some(msg.clone());
            self.show_warning_toast(&format!("{} {msg}", icons::WARNING));
        } else if saved {
            self.show_toast(&format!(
                "{} Shortcut set to {}",
                icons::CHECK,
                self.settings.toggle_hotkey
            ));
        }
        self.cancel_recording_toggle_hotkey();
    }

    /// Starts recording a Paste Next hotkey (cancels any other active hotkey recorder).
    pub(super) fn start_recording_paste_next_hotkey(&mut self) {
        self.cancel_all_hotkey_recorders();
        self.dialogs.recording_paste_next_hotkey = true;
        self.dialogs.hotkey_conflict_error = None;
    }

    /// Cancels Paste Next hotkey recording or manual text editing.
    pub(super) fn cancel_recording_paste_next_hotkey(&mut self) {
        self.dialogs.recording_paste_next_hotkey = false;
        self.dialogs.manual_paste_next_hotkey_edit = false;
        self.dialogs.hotkey_recording_hint = None;
        self.dialogs.pending_paste_next_hotkey.clear();
    }

    /// Clears the saved Paste Next hotkey and unregisters it.
    pub(super) fn clear_paste_next_hotkey(&mut self) {
        self.settings.paste_next_hotkey.clear();
        self.dialogs.hotkey_conflict_error = None;
        let saved = self.persist_settings();
        self.update_hotkeys_from_settings();
        self.cancel_recording_paste_next_hotkey();
        if !saved {
            self.show_warning_toast(&format!(
                "{} Shortcut cleared for this session, but the change could not be saved.",
                icons::WARNING
            ));
        }
    }

    /// Resets the Paste Next hotkey back to the platform default.
    pub(super) fn reset_paste_next_hotkey(&mut self) {
        self.dialogs.pending_paste_next_hotkey = crate::settings::default_paste_next_hotkey();
        self.apply_paste_next_hotkey();
    }

    /// Applies the pending Paste Next hotkey after validating hard conflict rules.
    pub(super) fn apply_paste_next_hotkey(&mut self) {
        let parsed = match crate::settings::ParsedHotkey::parse_detailed(
            &self.dialogs.pending_paste_next_hotkey,
        ) {
            Ok(parsed) => parsed,
            Err(err) => {
                let msg = err.message();
                self.dialogs.hotkey_conflict_error = Some(msg.clone());
                self.show_warning_toast(&format!("{} {msg}", icons::WARNING));
                if self.dialogs.recording_paste_next_hotkey {
                    self.dialogs.hotkey_recording_hint = Some(msg);
                    self.dialogs.pending_paste_next_hotkey.clear();
                } else {
                    self.cancel_recording_paste_next_hotkey();
                }
                return;
            }
        };

        let other_toggle = self.settings.toggle_hotkey_parsed();
        let other_quick_transform = self.settings.quick_transform_hotkey_parsed();
        if let Err(err) = parsed
            .validate_binding_against(&[other_toggle.as_ref(), other_quick_transform.as_ref()])
        {
            let msg = err.message().to_string();
            self.dialogs.hotkey_conflict_error = Some(msg.clone());
            self.show_warning_toast(&format!("{} {msg}", icons::WARNING));
            if self.dialogs.recording_paste_next_hotkey {
                self.dialogs.hotkey_recording_hint = Some(msg);
                self.dialogs.pending_paste_next_hotkey.clear();
            } else {
                self.cancel_recording_paste_next_hotkey();
            }
            return;
        }

        let was_cleared = self.settings.paste_next_hotkey.is_empty();
        self.dialogs.hotkey_conflict_error = None;
        self.settings.paste_next_hotkey = parsed.format();
        if was_cleared {
            self.reset_paste_stack_to_newest();
        }
        let saved = self.persist_settings();
        let registered = self.update_hotkeys_from_settings();
        if !registered {
            let msg = format!(
                "Could not register {} (may be in use by OS)",
                self.settings.paste_next_hotkey
            );
            self.dialogs.hotkey_conflict_error = Some(msg.clone());
            self.show_warning_toast(&format!("{} {msg}", icons::WARNING));
        } else if saved {
            self.show_toast(&format!(
                "{} Paste Next shortcut set to {}",
                icons::CHECK,
                self.settings.paste_next_hotkey
            ));
        }
        self.cancel_recording_paste_next_hotkey();
    }

    /// Starts recording a Quick Transform hotkey (cancels any other active hotkey recorder).
    pub(super) fn start_recording_quick_transform_hotkey(&mut self) {
        self.cancel_all_hotkey_recorders();
        self.dialogs.recording_quick_transform_hotkey = true;
        self.dialogs.hotkey_conflict_error = None;
    }

    /// Cancels Quick Transform hotkey recording or manual text editing.
    pub(super) fn cancel_recording_quick_transform_hotkey(&mut self) {
        self.dialogs.recording_quick_transform_hotkey = false;
        self.dialogs.manual_quick_transform_hotkey_edit = false;
        self.dialogs.hotkey_recording_hint = None;
        self.dialogs.pending_quick_transform_hotkey.clear();
    }

    /// Clears the saved Quick Transform hotkey and unregisters it.
    pub(super) fn clear_quick_transform_hotkey(&mut self) {
        self.settings.quick_transform_hotkey.clear();
        self.dialogs.hotkey_conflict_error = None;
        let saved = self.persist_settings();
        self.update_hotkeys_from_settings();
        self.cancel_recording_quick_transform_hotkey();
        if !saved {
            self.show_warning_toast(&format!(
                "{} Shortcut cleared for this session, but the change could not be saved.",
                icons::WARNING
            ));
        }
    }

    /// Applies the pending Quick Transform hotkey after validating hard conflict rules.
    pub(super) fn apply_quick_transform_hotkey(&mut self) {
        let parsed = match crate::settings::ParsedHotkey::parse_detailed(
            &self.dialogs.pending_quick_transform_hotkey,
        ) {
            Ok(parsed) => parsed,
            Err(err) => {
                let msg = err.message();
                self.dialogs.hotkey_conflict_error = Some(msg.clone());
                self.show_warning_toast(&format!("{} {msg}", icons::WARNING));
                if self.dialogs.recording_quick_transform_hotkey {
                    self.dialogs.hotkey_recording_hint = Some(msg);
                    self.dialogs.pending_quick_transform_hotkey.clear();
                } else {
                    self.cancel_recording_quick_transform_hotkey();
                }
                return;
            }
        };

        let other_toggle = self.settings.toggle_hotkey_parsed();
        let other_paste_next = self.settings.paste_next_hotkey_parsed();
        if let Err(err) =
            parsed.validate_binding_against(&[other_toggle.as_ref(), other_paste_next.as_ref()])
        {
            let msg = err.message().to_string();
            self.dialogs.hotkey_conflict_error = Some(msg.clone());
            self.show_warning_toast(&format!("{} {msg}", icons::WARNING));
            if self.dialogs.recording_quick_transform_hotkey {
                self.dialogs.hotkey_recording_hint = Some(msg);
                self.dialogs.pending_quick_transform_hotkey.clear();
            } else {
                self.cancel_recording_quick_transform_hotkey();
            }
            return;
        }

        self.dialogs.hotkey_conflict_error = None;
        self.settings.quick_transform_hotkey = parsed.format();
        let saved = self.persist_settings();
        let registered = self.update_hotkeys_from_settings();
        if !registered {
            let msg = format!(
                "Could not register {} (may be in use by OS)",
                self.settings.quick_transform_hotkey
            );
            self.dialogs.hotkey_conflict_error = Some(msg.clone());
            self.show_warning_toast(&format!("{} {msg}", icons::WARNING));
        } else if saved {
            self.show_toast(&format!(
                "{} Quick Transform shortcut set to {}",
                icons::CHECK,
                self.settings.quick_transform_hotkey
            ));
        }
        self.cancel_recording_quick_transform_hotkey();
    }

    pub(super) fn settings_toggle_row(
        ui: &mut egui::Ui,
        is_dark: bool,
        title: &str,
        subtitle: &str,
        value: &mut bool,
    ) -> bool {
        let mut changed = false;
        Self::settings_row(ui, is_dark, title, Some(subtitle), 48.0, |ui| {
            changed = Self::toggle_switch(ui, value, is_dark).changed();
        });
        changed
    }

    fn render_behavior_settings_group(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        Self::settings_card(ui, is_dark, |ui| {
            Self::settings_card_header(
                ui,
                is_dark,
                icons::SLIDERS,
                "Window & Clipboard Behavior",
                None,
            );

            let mut changed = false;
            changed |= Self::settings_toggle_row(
                ui,
                is_dark,
                "Close after copying",
                "Hide CipherClipboard immediately after selecting an entry",
                &mut self.settings.hide_on_copy,
            );

            ui.separator();
            changed |= Self::settings_toggle_row(
                ui,
                is_dark,
                "Dismiss on click outside",
                "Automatically hide when switching to another app",
                &mut self.settings.hide_on_blur,
            );

            if crate::platform::supports_minimize_to_taskbar() {
                ui.separator();
                changed |= Self::settings_toggle_row(
                    ui,
                    is_dark,
                    "Keep in Taskbar & Alt+Tab",
                    "Minimize to taskbar instead of hiding to the system tray",
                    &mut self.settings.minimize_to_taskbar,
                );
            }

            ui.separator();
            changed |= Self::settings_toggle_row(
                ui,
                is_dark,
                "Restore previous window focus",
                "Return focus to the app you were using after copying or hiding",
                &mut self.settings.restore_focus,
            );

            ui.separator();
            changed |= Self::settings_toggle_row(
                ui,
                is_dark,
                "Auto-paste on selection",
                "Paste the selected entry directly into the previous window",
                &mut self.settings.auto_paste,
            );

            if changed {
                self.persist_settings();
            }

            if self.settings.auto_paste || !self.settings.paste_next_hotkey.trim().is_empty() {
                Self::render_auto_paste_accessibility_notice(ui, is_dark);
            }

            self.render_autostart_setting_row(ui, is_dark);
        });
    }

    fn render_autostart_setting_row(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let status = *self
            .dialogs
            .autostart_status
            .get_or_insert_with(crate::platform::autostart_status);
        if status == crate::platform::AutostartStatus::Unsupported {
            return;
        }

        ui.separator();
        let mut enabled = status == crate::platform::AutostartStatus::Enabled;
        if Self::settings_toggle_row(
            ui,
            is_dark,
            "Start at logon",
            "Launch CipherClipboard quietly in the background when you sign in",
            &mut enabled,
        ) {
            match crate::platform::set_autostart(enabled) {
                Ok(()) => {
                    self.dialogs.autostart_status = Some(crate::platform::autostart_status());
                    let msg = if enabled {
                        format!("{} CipherClipboard will start at logon", icons::CHECK)
                    } else {
                        format!("{} Start at logon disabled", icons::CHECK)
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
                        "{} Could not update Start at logon: {error}",
                        icons::WARNING
                    ));
                }
            }
        }

        if status == crate::platform::AutostartStatus::DisabledByOs {
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(format!(
                    "{} Disabled in Windows Startup settings — toggle on to re-enable.",
                    icons::WARNING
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

    fn render_auto_paste_accessibility_notice(ui: &mut egui::Ui, is_dark: bool) {
        if !crate::platform::auto_paste_permission_missing() {
            return;
        }
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(format!(
                "{} macOS note: Direct auto-paste and Paste Next require Accessibility permissions in System Settings > Privacy & Security > Accessibility.\nNote: When running via terminal, grant permission to your terminal app as well.",
                icons::WARNING
            ))
            .size(11.0)
            .color(crate::theme::warning_color(is_dark)),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui
                .small_button(format!("{} Prompt Permission", icons::SHIELD_CHECK))
                .clicked()
            {
                crate::platform::prompt_auto_paste_permission();
            }
            if ui
                .small_button(format!("{} Open System Settings", icons::ARROW_SQUARE_OUT))
                .clicked()
            {
                crate::platform::open_auto_paste_permission_settings();
            }
        });
    }

    fn render_vault_storage_limit_selector(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let mut max_mb = self.settings.max_db_size_mb;
        let mut new_limit_mb = None;
        Self::settings_row(
            ui,
            is_dark,
            "Vault storage limit",
            Some("Maximum unpinned history size before oldest items are pruned (pinned items are never pruned)"),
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
                        "{} Pruned {deleted} older item(s) to fit {}",
                        icons::CHECK,
                        format_max_db_size_mb(limit_mb)
                    )),
                    Err(err) => {
                        crate::logging::log_message(
                            "WARN",
                            &format!("Failed to compact database after pruning: {err}"),
                        );
                        self.show_warning_toast(&format!(
                            "{} Pruned {deleted} older item(s), but could not compact the database.",
                            icons::WARNING
                        ));
                    }
                },
                Ok(_) => {}
                Err(err) => self.report_db_write_failure("prune history", &err),
            }
            self.refresh_items();
        }
    }

    fn render_security_settings_group(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        Self::settings_card(ui, is_dark, |ui| {
            Self::settings_card_header(
                ui,
                is_dark,
                icons::SHIELD_CHECK,
                "Privacy & Secret Protection",
                Some("All data stays local and is encrypted at rest with SQLCipher (AES-256-CBC + HMAC-SHA512)."),
            );
            Self::render_keyring_fallback_notice(ui, self.key_storage_mode, is_dark);

            let mut ignore_concealed = self.settings.ignore_concealed;
            let mut changed_concealed = false;
            Self::settings_row(
                ui,
                is_dark,
                "Ignore concealed password manager items",
                Some("Respects OS privacy flags from 1Password, Bitwarden, KeePass, and Keychain"),
                48.0,
                |ui| {
                    changed_concealed =
                        Self::toggle_switch(ui, &mut ignore_concealed, is_dark).changed();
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
                    "Allow Remote Desktop clipboard capture",
                    Some("Captures copies from Remote Desktop clients (mstsc, Citrix, VMware) even when marked excluded, while still ignoring password managers"),
                    48.0,
                    |ui| {
                        changed_rdp = Self::toggle_switch(ui, &mut allow_rdp, is_dark).changed();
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
                "Auto-detect & mask secrets",
                Some("Automatically mask API keys, JWTs, private keys, and high-entropy passwords"),
                48.0,
                |ui| {
                    changed_detect = Self::toggle_switch(ui, &mut auto_detect, is_dark).changed();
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
            "clipboard_history.db · {} · {} entries",
            super::format_byte_size(self.dialogs.db_size_bytes),
            self.items.len()
        );
        Self::settings_card(ui, is_dark, |ui| {
            Self::settings_card_header(
                ui,
                is_dark,
                icons::DATABASE,
                "Vault Storage & Backup",
                Some(&vault_subtitle),
            );
            self.render_vault_storage_limit_selector(ui, is_dark);
            ui.separator();
            self.render_backup_restore_group(ui, is_dark);
        });
    }

    fn render_source_app_settings(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        ui.separator();
        ui.label(
            egui::RichText::new("Source Application")
                .strong()
                .color(crate::theme::text_primary(is_dark)),
        );
        ui.label(
            egui::RichText::new(
                "Record which application each item was copied from and show it on cards as `via <app>`. The app name is stored encrypted in the vault, never leaves your device, and cannot be detected on Wayland.",
            )
            .size(10.5)
            .color(crate::theme::text_secondary(is_dark)),
        );

        let mut record = self.settings.record_source_app;
        let mut record_changed = false;
        Self::settings_row(
            ui,
            is_dark,
            "Record source application",
            Some("Detect the app that owned the clipboard when an item was copied"),
            48.0,
            |ui| {
                record_changed = Self::toggle_switch(ui, &mut record, is_dark).changed();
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
            "Show source app on cards",
            Some("Append `via <app>` to the card metadata line (hidden in Minimal mode)"),
            48.0,
            |ui| {
                show_changed = Self::toggle_switch(ui, &mut show, is_dark).changed();
            },
        );
        if show_changed {
            self.settings.show_source_app = show;
            self.persist_settings();
        }

        ui.horizontal(|ui| {
            if ui
                .button(format!("{} Clear stored source apps", icons::TRASH))
                .on_hover_text("Remove the recorded source app from every history entry")
                .clicked()
            {
                self.dialogs.show_clear_source_apps_confirm = true;
            }
        });
    }

    fn render_image_index_settings(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        ui.separator();
        ui.label(
            egui::RichText::new("Image Search Index")
                .strong()
                .color(crate::theme::text_primary(is_dark)),
        );
        ui.label(
            egui::RichText::new(
                "Extract text and QR links from clipboard images in the background so you can search them. Extracted text stays encrypted in the vault and never leaves your device. Screenshots may contain passwords or tokens; extracted text is searchable even if it looks like a secret.",
            )
            .size(10.5)
            .color(crate::theme::text_secondary(is_dark)),
        );

        let mut qr_enabled = self.settings.index_images_qr;
        let mut qr_changed = false;
        Self::settings_row(
            ui,
            is_dark,
            "Index QR codes",
            Some("Decode QR payloads so their contents are searchable"),
            48.0,
            |ui| {
                qr_changed = Self::toggle_switch(ui, &mut qr_enabled, is_dark).changed();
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
                "Extract text with OCR",
                Some("Runs on-device OCR on clipboard images so their text is searchable"),
                48.0,
                |ui| {
                    ocr_changed = Self::toggle_switch(ui, &mut ocr_enabled, is_dark).changed();
                },
            );
            if ocr_changed {
                self.settings.index_images_ocr = ocr_enabled;
                self.persist_settings();
                self.wake_image_indexer(ui.ctx());
            }
        } else {
            ui.label(
                egui::RichText::new(
                    "OCR is not available on this platform; only QR indexing runs here.",
                )
                .size(10.5)
                .color(crate::theme::text_secondary(is_dark)),
            );
        }

        let mut index_all = self.settings.index_all_images;
        let mut index_all_changed = false;
        Self::settings_row(
            ui,
            is_dark,
            "Index all images",
            Some("By default only the newest 2,000 images are indexed in the background"),
            48.0,
            |ui| {
                index_all_changed = Self::toggle_switch(ui, &mut index_all, is_dark).changed();
            },
        );
        if index_all_changed {
            self.settings.index_all_images = index_all;
            self.persist_settings();
            self.wake_image_indexer(ui.ctx());
        }

        ui.horizontal(|ui| {
            if ui
                .button(format!("{} Clear image index", icons::TRASH))
                .on_hover_text("Delete all stored OCR text and QR payloads")
                .clicked()
            {
                self.dialogs.show_clear_image_index_confirm = true;
            }
        });
    }

    fn render_backup_restore_group(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let mut do_export = false;
        let key_hint = crate::platform::KEYRING_RECOVERY_HINT;
        Self::settings_row(
            ui,
            is_dark,
            "Export encrypted backup",
            Some("Creates an encrypted copy of clipboard_history.db (requires the original key to restore)"),
            128.0,
            |ui| {
                if ui
                    .button(format!("{} Export…", icons::DATABASE))
                    .on_hover_text(format!(
                        "Export a consistent encrypted SQLCipher backup.\nRestore requires the original encryption key on the target machine.\n{key_hint}"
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
            "Restore encrypted backup",
            Some("Replaces current history on next restart after backing up your current DB first"),
            128.0,
            |ui| {
                if ui
                    .button(format!("{} Restore…", icons::ARROWS_CLOCKWISE))
                    .on_hover_text(
                        "Replace current history from an encrypted backup on next restart. A pre-restore backup is created automatically before applying.",
                    )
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

        Self::settings_row(
            ui,
            is_dark,
            "Encryption key & keyring",
            Some("Service `cipherclipboard`, account `db_encryption_key`"),
            128.0,
            |ui| {
                if ui
                    .button(format!("{} Keyring Info", icons::SHIELD_CHECK))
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
            "Clear unpinned history",
            Some("Permanently removes unpinned items; pinned snippets and secrets are preserved"),
            128.0,
            |ui| {
                if ui.button(format!("{} Clear All…", icons::TRASH)).clicked() {
                    self.dialogs.show_clear_confirm_dialog = true;
                }
            },
        );
    }

    fn render_keyring_fallback_notice(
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
                "Keyring fallback active, but key file permissions could not be restricted (Windows ACL hardening failed or USERNAME/USERDOMAIN was unavailable). Unlock the keyring and restart to migrate the key."
            } else {
                "Keyring fallback active: the encryption key is stored in a restricted local file (.encryption_key) because the OS Keyring was unavailable."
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

    fn render_auto_clear_secret_selector(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let mut clear_secs = self.settings.auto_clear_secret_secs;
        let mut changed = false;
        Self::settings_row(
            ui,
            is_dark,
            "Auto-clear copied secrets",
            Some("Automatically wipe the OS clipboard after copying a masked secret"),
            92.0,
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

    fn render_logging_settings_group(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        Self::settings_card(ui, is_dark, |ui| {
            ui.label(
                egui::RichText::new(format!("{} Diagnostics & Logs", icons::FILE_TEXT))
                    .color(crate::theme::text_primary(is_dark))
                    .strong(),
            );
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(
                    "Application events, errors, and crash diagnostics are recorded to a local log file.",
                )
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
                egui::RichText::new("Log file path:")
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
                        egui::Button::new(format!("{} Open Folder", icons::ARROW_SQUARE_OUT)),
                    )
                    .on_hover_text("Open the folder containing the log file in your file manager")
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
                        egui::Button::new(format!("{} Copy Path", icons::COPY)),
                    )
                    .on_hover_text("Copy the full path of the log file to clipboard")
                    .clicked()
                {
                    self.copy_plain_text(
                        &path_str,
                        &format!("{} Copied log path to clipboard!", icons::CHECK),
                    );
                }
            });
        });
    }

    fn render_scripts_settings_group(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        Self::settings_card(ui, is_dark, |ui| {
            ui.label(
                egui::RichText::new(format!("{} Custom Transform Scripts (Rhai)", icons::CODE))
                    .color(crate::theme::text_primary(is_dark))
                    .strong(),
            );
            ui.label(
                egui::RichText::new(
                    "Drop sandboxed .rhai scripts into the transforms folder to add custom menu actions. Scripts cannot access disk, network, or environment variables.",
                )
                .color(crate::theme::text_secondary(is_dark))
                .size(11.0),
            );
            ui.add_space(6.0);

            let display_dir =
                crate::platform::resolve_user_visible_path(self.script_registry.scripts_dir());
            let dir_str = display_dir.display().to_string();
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("Folder:")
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
                egui::RichText::new(format!(
                    "Loaded: {loaded_count} script(s){}",
                    if err_count > 0 {
                        format!(" · {err_count} error(s)")
                    } else {
                        String::new()
                    }
                ))
                .size(11.0)
                .color(crate::theme::text_secondary(is_dark)),
            );

            for script in self.script_registry.scripts() {
                let badge = match script.target {
                    crate::script::ScriptTarget::Text => script.category.label(),
                    crate::script::ScriptTarget::Image => "Image",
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

    fn render_scripts_settings_actions(&mut self, ui: &mut egui::Ui, dir_str: &str) {
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("Reload Scripts")
                .on_hover_text("Rescan and recompile all .rhai scripts in the transforms folder")
                .clicked()
            {
                self.script_registry.reload();
                let count = self.script_registry.scripts().len();
                let errs = self.script_registry.errors().len();
                if errs > 0 {
                    self.show_warning_toast(&format!(
                        "{} Loaded {count} script(s) with {errs} error(s).",
                        icons::WARNING
                    ));
                } else {
                    self.show_toast(&format!(
                        "{} Reloaded {count} custom script(s)!",
                        icons::CHECK
                    ));
                }
            }

            if ui
                .button("Restore Demo Scripts")
                .on_hover_text(
                    "Write the bundled demo scripts (filter_errors.rhai, black_and_white.rhai) and reload",
                )
                .clicked()
            {
                match self.script_registry.restore_demo_script() {
                    Ok(_) => self.show_toast(&format!(
                        "{} Restored bundled demo scripts!",
                        icons::CHECK
                    )),
                    Err(e) => self.show_warning_toast(&format!(
                        "{} Failed to restore demo scripts: {e}",
                        icons::WARNING
                    )),
                }
            }

            if ui
                .button(format!("{} Open Folder", icons::ARROW_SQUARE_OUT))
                .on_hover_text("Open the transforms folder in your file manager")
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
                .button(format!("{} Copy Folder Path", icons::COPY))
                .on_hover_text("Copy the transforms folder path to clipboard")
                .clicked()
            {
                self.copy_plain_text(
                    dir_str,
                    &format!(
                        "{} Copied transforms folder path to clipboard!",
                        icons::CHECK
                    ),
                );
            }
        });
    }

    fn render_shell_history_settings_group(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let mut open_picker = false;
        Self::settings_card(ui, is_dark, |ui| {
            Self::settings_card_header(
                ui,
                is_dark,
                icons::TERMINAL,
                "Shell History Curation",
                None,
            );
            let title = format!(
                "Pin from {} history",
                crate::platform::SHELL_HISTORY_DESCRIPTION
            );
            Self::settings_row(
                ui,
                is_dark,
                &title,
                Some("Search local history files read-only (commands are never executed) and pin reusable commands"),
                154.0,
                |ui| {
                    if ui
                        .button(format!("{} Open Picker…", icons::TERMINAL))
                        .on_hover_text(
                            "Open the shell history picker to search and pin reusable commands.",
                        )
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

    fn render_about_settings_group(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let mut open_github = false;
        Self::settings_card(ui, is_dark, |ui| {
            Self::settings_card_header(
                ui,
                is_dark,
                icons::INFO,
                "About CipherClipboard",
                Some(concat!(
                    "Version ",
                    env!("CARGO_PKG_VERSION"),
                    " · Developer-centric encrypted clipboard & snippet vault (SQLCipher AES-256)."
                )),
            );
            Self::settings_row(
                ui,
                is_dark,
                "Source code & releases",
                Some("github.com/BrunoO/clipboard"),
                138.0,
                |ui| {
                    if ui
                        .button(format!("{} GitHub", icons::ARROW_SQUARE_OUT))
                        .clicked()
                    {
                        open_github = true;
                    }
                },
            );
            super::changelog::render_inline_changelog(ui, is_dark);
        });
        if open_github {
            self.open_url_in_browser("https://github.com/BrunoO/clipboard");
        }
    }
}

fn format_secret_clear_secs(secs: u64) -> String {
    if secs == 0 {
        "Off".to_string()
    } else {
        format!("{secs}s")
    }
}

fn format_max_db_size_mb(limit_mb: u64) -> String {
    if limit_mb == 0 {
        "Unlimited".to_string()
    } else if limit_mb >= 1024 && limit_mb.is_multiple_of(1024) {
        format!("{} GB", limit_mb / 1024)
    } else {
        format!("{limit_mb} MB")
    }
}
