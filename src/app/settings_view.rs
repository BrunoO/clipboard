use super::ClipboardApp;
use crate::icons;
use eframe::egui;

const SIDEBAR_MIN_WIDTH: f32 = 520.0;
const SIDEBAR_WIDTH: f32 = 178.0;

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

    fn label(self) -> &'static str {
        let s = &crate::i18n::current().settings;
        match self {
            Self::General => &s.section_general,
            Self::Shortcuts => &s.section_shortcuts,
            Self::Security => &s.section_security,
            Self::Developer => &s.section_developer,
            Self::Diagnostics => &s.section_diagnostics,
        }
    }

    fn short_label(self) -> &'static str {
        let s = &crate::i18n::current().settings;
        match self {
            Self::General => &s.short_general,
            Self::Shortcuts => &s.short_shortcuts,
            Self::Security => &s.short_security,
            Self::Developer => &s.short_developer,
            Self::Diagnostics => &s.short_diagnostics,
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

    pub(super) fn matches_filter(self, query: &str) -> bool {
        SettingsGroup::ALL
            .into_iter()
            .any(|group| group.section() == self && group.matches_filter(query))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsGroup {
    Appearance,
    Behavior,
    Hotkeys,
    Security,
    Scripts,
    ShellHistory,
    Logging,
    About,
}

impl SettingsGroup {
    const ALL: [Self; 8] = [
        Self::Appearance,
        Self::Behavior,
        Self::Hotkeys,
        Self::Security,
        Self::Scripts,
        Self::ShellHistory,
        Self::Logging,
        Self::About,
    ];

    const fn section(self) -> SettingsSection {
        match self {
            Self::Appearance | Self::Behavior => SettingsSection::General,
            Self::Hotkeys => SettingsSection::Shortcuts,
            Self::Security => SettingsSection::Security,
            Self::Scripts | Self::ShellHistory => SettingsSection::Developer,
            Self::Logging | Self::About => SettingsSection::Diagnostics,
        }
    }

    fn matches_filter(self, query: &str) -> bool {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return true;
        }
        let tr = crate::i18n::current();
        let haystacks: [&str; 6] = match self {
            Self::Appearance => [
                self.section().label(),
                &tr.settings_appearance.title,
                &tr.settings_appearance.theme_label,
                &tr.settings_appearance.language_label,
                &tr.settings_appearance.ui_mode_label,
                "theme dark light system language minimal full compact invisibles whitespace font weight semibold zoom scale graisse police",
            ],
            Self::Behavior => [
                self.section().label(),
                &tr.settings.behavior_title,
                &tr.settings.auto_paste_label,
                &tr.settings.restore_focus_label,
                &tr.settings.autostart_label,
                "auto-paste focus restore autostart startup login tray taskbar behavior",
            ],
            Self::Hotkeys => [
                self.section().label(),
                &tr.settings.shortcuts_title,
                &tr.settings.toggle_window_label,
                &tr.settings.paste_next_label,
                &tr.settings.quick_transform_label,
                "hotkey shortcut toggle paste next stack lifo fifo quick transform",
            ],
            Self::Security => [
                self.section().label(),
                &tr.settings.security_title,
                &tr.settings.vault_limit_label,
                &tr.settings.image_index_title,
                &tr.settings.vault_storage_title,
                "vault security encryption sqlcipher keyring secret mask ocr qr storage budget backup restore ditto clear source app",
            ],
            Self::Scripts => [
                self.section().label(),
                &tr.settings.scripts_title,
                &tr.settings.scripts_desc,
                "",
                "",
                "developer rhai script custom transform folder reload",
            ],
            Self::ShellHistory => [
                self.section().label(),
                &tr.settings.shell_history_title,
                &tr.settings.shell_history_desc,
                "",
                "",
                "shell history zsh bash powershell terminal pin command",
            ],
            Self::Logging => [
                self.section().label(),
                &tr.settings.diagnostics_title,
                &tr.settings.log_file_path,
                "",
                "",
                "diagnostics log logging debug file folder",
            ],
            Self::About => [
                self.section().label(),
                &tr.settings.about_title,
                &tr.changelog.title,
                "",
                "",
                "about version changelog release notes github support",
            ],
        };
        let combined = haystacks.join(" ").to_lowercase();
        q.split_whitespace().all(|term| combined.contains(term))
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
                            .size(13.0)
                            .color(crate::theme::text_primary(is_dark)),
                    );
                    if let Some(sub) = subtitle {
                        ui.label(
                            egui::RichText::new(sub)
                                .size(11.0)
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
                let s = &crate::i18n::current().settings;
                ui.horizontal(|ui| {
                    ui.label(icons::label_job(
                        icons::GEAR,
                        false,
                        &s.preferences_title,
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
                        let filter = self.dialogs.settings_filter.clone();
                        if filter.trim().is_empty() {
                            self.render_settings_section_groups(
                                ui,
                                self.dialogs.settings_section,
                                is_dark,
                            );
                        } else {
                            self.render_filtered_settings_groups(ui, &filter, is_dark);
                        }
                        ui.add_space(8.0);
                    });
            });
    }

    fn render_settings_group(&mut self, ui: &mut egui::Ui, group: SettingsGroup, is_dark: bool) {
        match group {
            SettingsGroup::Appearance => self.render_appearance_settings_group(ui, is_dark),
            SettingsGroup::Behavior => self.render_behavior_settings_group(ui, is_dark),
            SettingsGroup::Hotkeys => self.render_hotkey_settings_group(ui, is_dark),
            SettingsGroup::Security => self.render_security_settings_group(ui, is_dark),
            SettingsGroup::Scripts => self.render_scripts_settings_group(ui, is_dark),
            SettingsGroup::ShellHistory => {
                if crate::platform::shell_history_import_supported() {
                    self.render_shell_history_settings_group(ui, is_dark);
                }
            }
            SettingsGroup::Logging => self.render_logging_settings_group(ui, is_dark),
            SettingsGroup::About => self.render_about_settings_group(ui, is_dark),
        }
    }

    fn render_settings_section_groups(
        &mut self,
        ui: &mut egui::Ui,
        section: SettingsSection,
        is_dark: bool,
    ) {
        let mut first = true;
        for group in SettingsGroup::ALL {
            if group.section() != section {
                continue;
            }
            if group == SettingsGroup::ShellHistory
                && !crate::platform::shell_history_import_supported()
            {
                continue;
            }
            if !first {
                ui.add_space(10.0);
            }
            first = false;
            self.render_settings_group(ui, group, is_dark);
        }
    }

    fn render_filtered_settings_groups(&mut self, ui: &mut egui::Ui, filter: &str, is_dark: bool) {
        let mut first = true;
        for group in SettingsGroup::ALL {
            if group == SettingsGroup::ShellHistory
                && !crate::platform::shell_history_import_supported()
            {
                continue;
            }
            if !group.matches_filter(filter) {
                continue;
            }
            if !first {
                ui.add_space(10.0);
            }
            first = false;
            self.render_settings_group(ui, group, is_dark);
        }
        if first {
            ui.vertical_centered(|ui| {
                ui.add_space(24.0);
                ui.label(
                    egui::RichText::new(&crate::i18n::current().settings.filter_no_matches)
                        .size(13.0)
                        .color(crate::theme::text_secondary(is_dark)),
                );
            });
        }
    }

    fn render_settings_filter_input(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let s = &crate::i18n::current().settings;
        let filter_id = ui.make_persistent_id("settings_quick_filter_input");
        let is_focused = ui.memory(|mem| mem.has_focus(filter_id));
        let has_query = !self.dialogs.settings_filter.is_empty();

        egui::Frame::new()
            .fill(crate::theme::search_bg(is_dark))
            .stroke(crate::theme::search_stroke(is_dark, is_focused))
            .corner_radius(crate::theme::search_rounding())
            .inner_margin(egui::Margin::symmetric(6, 4))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label(
                        egui::RichText::new(icons::MAGNIFYING_GLASS)
                            .color(crate::theme::text_secondary(is_dark))
                            .size(11.0_f32),
                    );
                    let trailing = if has_query { 22.0_f32 } else { 4.0_f32 };
                    let edit_w = (ui.available_width() - trailing).max(40.0_f32);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.dialogs.settings_filter)
                            .id(filter_id)
                            .hint_text(
                                egui::RichText::new(&s.filter_hint)
                                    .size(11.0_f32)
                                    .color(crate::theme::text_secondary(is_dark)),
                            )
                            .frame(egui::Frame::NONE)
                            .desired_width(edit_w),
                    );
                    if has_query
                        && ui
                            .add(
                                egui::Button::new(icons::button_icon(icons::X))
                                    .frame(false)
                                    .min_size(egui::vec2(16.0, 16.0)),
                            )
                            .clicked()
                    {
                        self.dialogs.settings_filter.clear();
                    }
                });
            });

        if !self.dialogs.settings_filter.trim().is_empty()
            && !self
                .dialogs
                .settings_section
                .matches_filter(&self.dialogs.settings_filter)
        {
            if let Some(first_match) = SettingsSection::ALL
                .into_iter()
                .find(|sec| sec.matches_filter(&self.dialogs.settings_filter))
            {
                self.dialogs.settings_section = first_match;
            }
        }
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
                self.render_settings_filter_input(ui, is_dark);
                ui.add_space(4.0);

                let accent = crate::theme::accent_color(is_dark);
                let mut any_match = false;
                for section in SettingsSection::ALL {
                    if !section.matches_filter(&self.dialogs.settings_filter) {
                        continue;
                    }
                    any_match = true;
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
                        11.0,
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
                if !any_match {
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(&crate::i18n::current().settings.filter_no_matches)
                            .size(11.0)
                            .color(crate::theme::text_secondary(is_dark)),
                    );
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
                self.render_settings_filter_input(ui, is_dark);
                ui.add_space(5.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(5.0, 5.0);
                    let accent = crate::theme::accent_color(is_dark);
                    for section in SettingsSection::ALL {
                        if !section.matches_filter(&self.dialogs.settings_filter) {
                            continue;
                        }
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

    fn render_font_family_setting_row(&mut self, ui: &mut egui::Ui, is_dark: bool) {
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

    fn render_font_weight_setting_row(&mut self, ui: &mut egui::Ui, is_dark: bool) {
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

    fn render_ui_zoom_setting_row(&mut self, ui: &mut egui::Ui, is_dark: bool) {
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

    fn render_ui_mode_setting_row(&mut self, ui: &mut egui::Ui, is_dark: bool) {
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

    fn render_hotkey_settings_group(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let s = &crate::i18n::current().settings;
        Self::settings_card(ui, is_dark, |ui| {
            ui.label(
                egui::RichText::new(format!("{} {}", icons::KEYBOARD, s.shortcuts_title))
                    .color(crate::theme::text_primary(is_dark))
                    .strong(),
            );
            ui.label(
                egui::RichText::new(&s.shortcuts_desc)
                    .color(crate::theme::text_secondary(is_dark))
                    .size(11.0),
            );
            ui.add_space(8.0);

            ui.label(
                egui::RichText::new(&s.toggle_window_label)
                    .color(crate::theme::text_primary(is_dark))
                    .size(12.0)
                    .strong(),
            );
            ui.label(
                egui::RichText::new(&s.toggle_window_desc)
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
                    egui::RichText::new(format!("{} {}", icons::WARNING, warn))
                        .color(crate::theme::warning_color(is_dark))
                        .size(10.5),
                );
            }

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);

            ui.label(
                egui::RichText::new(&s.paste_next_label)
                    .color(crate::theme::text_primary(is_dark))
                    .size(12.0)
                    .strong(),
            );
            ui.label(
                egui::RichText::new(&s.paste_next_desc)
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
                    egui::RichText::new(format!("{} {}", icons::WARNING, warn))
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
                    "{} {}",
                    icons::WARNING,
                    crate::i18n::current().settings.collision_paste_next
                ))
                .color(crate::theme::warning_color(is_dark))
                .size(10.5),
            );
        }
        if self.settings.has_quick_transform_collision() {
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(format!(
                    "{} {}",
                    icons::WARNING,
                    crate::i18n::current().settings.collision_quick_transform
                ))
                .color(crate::theme::warning_color(is_dark))
                .size(10.5),
            );
        }
        if !self.settings.has_hotkey_collision() {
            if let Some(err) = &self.dialogs.hotkey_conflict_error {
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(format!("{} {}", icons::WARNING, err))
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

    fn quick_transform_image_display_label(&self) -> (String, bool) {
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

    fn render_quick_transform_settings_subsection(&mut self, ui: &mut egui::Ui, is_dark: bool) {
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

    fn render_quick_transform_image_picker(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let (selected_label, is_missing) = self.quick_transform_image_display_label();
        let image_scripts: Vec<(String, String)> = self
            .script_registry
            .scripts()
            .iter()
            .filter(|s| s.target == crate::script::ScriptTarget::Image)
            .map(|s| (s.filename.clone(), s.name.clone()))
            .collect();

        let s = &crate::i18n::current().settings;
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
            crate::hotkey::HotkeyAction::ToggleWindow => crate::i18n::current()
                .settings
                .manual_hotkey_hint_toggle
                .as_str(),
            crate::hotkey::HotkeyAction::PasteNext => crate::i18n::current()
                .settings
                .manual_hotkey_hint_paste_next
                .as_str(),
            crate::hotkey::HotkeyAction::QuickTransform => crate::i18n::current()
                .settings
                .manual_hotkey_hint_quick_transform
                .as_str(),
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
            let s = &crate::i18n::current().settings;
            if ui.button(&s.shortcut_save).clicked() {
                should_apply = true;
            }
            if ui.button(&s.shortcut_cancel).clicked() {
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
            egui::RichText::new(&crate::i18n::current().settings.hotkey_format_hint)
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
                        egui::RichText::new(&crate::i18n::current().settings.hotkey_press)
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
                    egui::RichText::new(&crate::i18n::current().settings.hotkey_disabled)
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
                    crate::i18n::current().settings.listening_for_keys.as_str()
                } else {
                    crate::i18n::current().settings.click_to_record_new.as_str()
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
        let s = &crate::i18n::current().settings;
        if is_recording {
            return if ui.button(&s.shortcut_cancel).clicked() {
                HotkeyRowAction::Cancel
            } else {
                HotkeyRowAction::None
            };
        }
        let clear_clicked = has_binding && ui.button(&s.shortcut_clear).clicked();
        let reset_clicked = !is_default
            && !default_binding.is_empty()
            && ui
                .button(&s.shortcut_reset)
                .on_hover_text(crate::i18n::fmt1(
                    &crate::i18n::current().settings.hotkey_reset_tooltip,
                    default_binding,
                ))
                .clicked();
        let manual_clicked = ui
            .button(&s.shortcut_type)
            .on_hover_text(&s.hotkey_manual_tooltip)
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
                        crate::i18n::current().settings.esc_to_cancel.as_str(),
                        crate::theme::text_secondary(is_dark),
                    )
                },
                |hint| (hint, accent),
            );
            ui.label(egui::RichText::new(hint_text).color(hint_color).size(10.5));
        } else {
            ui.label(
                egui::RichText::new(crate::i18n::current().settings.click_box_to_record.as_str())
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
                    "{} {}",
                    icons::WARNING,
                    crate::i18n::current().settings.global_shortcuts_unavailable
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
            egui::RichText::new(&crate::i18n::current().settings.registration_status)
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
                    egui::RichText::new(crate::i18n::fmt2(
                        &crate::i18n::current().settings.registration_entry,
                        result.action.label(),
                        result.hotkey,
                    ))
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
                "{} {}",
                icons::WARNING,
                crate::i18n::current().settings.shortcut_not_saved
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

        self.dialogs.hotkey_conflict_error = None;
        self.settings.toggle_hotkey = parsed.format();
        let saved = self.persist_settings();
        let registered = self.update_hotkeys_from_settings();
        if !registered {
            let msg = crate::i18n::fmt1(
                &crate::i18n::current().settings.shortcut_registration_failed,
                &self.settings.toggle_hotkey,
            );
            self.dialogs.hotkey_conflict_error = Some(msg.clone());
            self.show_warning_toast(&format!("{} {msg}", icons::WARNING));
        } else if saved {
            self.show_toast(&format!(
                "{} {}",
                icons::CHECK,
                crate::i18n::fmt1(
                    &crate::i18n::current().settings.shortcut_set,
                    &self.settings.toggle_hotkey
                )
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
                "{} {}",
                icons::WARNING,
                crate::i18n::current().settings.shortcut_not_saved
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

        let was_cleared = self.settings.paste_next_hotkey.is_empty();
        self.dialogs.hotkey_conflict_error = None;
        self.settings.paste_next_hotkey = parsed.format();
        if was_cleared {
            self.reset_paste_stack_to_newest();
        }
        let saved = self.persist_settings();
        let registered = self.update_hotkeys_from_settings();
        if !registered {
            let msg = crate::i18n::fmt1(
                &crate::i18n::current().settings.shortcut_registration_failed,
                &self.settings.paste_next_hotkey,
            );
            self.dialogs.hotkey_conflict_error = Some(msg.clone());
            self.show_warning_toast(&format!("{} {msg}", icons::WARNING));
        } else if saved {
            self.show_toast(&format!(
                "{} {}",
                icons::CHECK,
                crate::i18n::fmt1(
                    &crate::i18n::current().settings.paste_next_shortcut_set,
                    &self.settings.paste_next_hotkey
                )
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
                "{} {}",
                icons::WARNING,
                crate::i18n::current().settings.shortcut_not_saved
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

        self.dialogs.hotkey_conflict_error = None;
        self.settings.quick_transform_hotkey = parsed.format();
        let saved = self.persist_settings();
        let registered = self.update_hotkeys_from_settings();
        if !registered {
            let msg = crate::i18n::fmt1(
                &crate::i18n::current().settings.shortcut_registration_failed,
                &self.settings.quick_transform_hotkey,
            );
            self.dialogs.hotkey_conflict_error = Some(msg.clone());
            self.show_warning_toast(&format!("{} {msg}", icons::WARNING));
        } else if saved {
            self.show_toast(&format!(
                "{} {}",
                icons::CHECK,
                crate::i18n::fmt1(
                    &crate::i18n::current().settings.quick_transform_shortcut_set,
                    &self.settings.quick_transform_hotkey
                )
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
        let s = &crate::i18n::current().settings;
        Self::settings_card(ui, is_dark, |ui| {
            Self::settings_card_header(ui, is_dark, icons::SLIDERS, &s.behavior_title, None);

            let mut changed = false;
            changed |= Self::settings_toggle_row(
                ui,
                is_dark,
                &s.close_after_copy_label,
                &s.close_after_copy_desc,
                &mut self.settings.hide_on_copy,
            );

            ui.separator();
            changed |= Self::settings_toggle_row(
                ui,
                is_dark,
                &s.dismiss_blur_label,
                &s.dismiss_blur_desc,
                &mut self.settings.hide_on_blur,
            );

            if crate::platform::supports_minimize_to_taskbar() {
                ui.separator();
                changed |= Self::settings_toggle_row(
                    ui,
                    is_dark,
                    &s.taskbar_label,
                    &s.taskbar_desc,
                    &mut self.settings.minimize_to_taskbar,
                );
            }

            ui.separator();
            changed |= Self::settings_toggle_row(
                ui,
                is_dark,
                &s.restore_focus_label,
                &s.restore_focus_desc,
                &mut self.settings.restore_focus,
            );

            ui.separator();
            changed |= Self::settings_toggle_row(
                ui,
                is_dark,
                &s.auto_paste_label,
                &s.auto_paste_desc,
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

        let s = &crate::i18n::current().settings;
        ui.separator();
        let mut enabled = status == crate::platform::AutostartStatus::Enabled;
        if Self::settings_toggle_row(
            ui,
            is_dark,
            &s.autostart_label,
            &s.autostart_desc,
            &mut enabled,
        ) {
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

    fn render_auto_paste_accessibility_notice(ui: &mut egui::Ui, is_dark: bool) {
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

    fn render_vault_storage_limit_selector(&mut self, ui: &mut egui::Ui, is_dark: bool) {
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

    #[allow(clippy::too_many_lines)]
    fn render_security_settings_group(&mut self, ui: &mut egui::Ui, is_dark: bool) {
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
                    &s.allow_rdp_label,
                    Some(&s.allow_rdp_desc),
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
                &s.auto_detect_secrets_label,
                Some(&s.auto_detect_secrets_desc),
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
            "clipboard_history.db · {}",
            crate::i18n::fmt2(
                &crate::i18n::current().settings.vault_summary,
                super::format_byte_size(self.dialogs.db_size_bytes),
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

    fn render_source_app_settings(&mut self, ui: &mut egui::Ui, is_dark: bool) {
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
            &s.show_source_app_label,
            Some(&s.show_source_app_desc),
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

    fn render_image_index_settings(&mut self, ui: &mut egui::Ui, is_dark: bool) {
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
                &s.index_ocr_label,
                Some(&s.index_ocr_desc),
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

    fn render_import_ditto_row(&mut self, ui: &mut egui::Ui, is_dark: bool) {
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

    fn render_backup_restore_group(&mut self, ui: &mut egui::Ui, is_dark: bool) {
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

    fn render_auto_clear_secret_selector(&mut self, ui: &mut egui::Ui, is_dark: bool) {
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

    fn render_logging_settings_group(&mut self, ui: &mut egui::Ui, is_dark: bool) {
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

    fn render_scripts_settings_group(&mut self, ui: &mut egui::Ui, is_dark: bool) {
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

    fn render_scripts_settings_actions(&mut self, ui: &mut egui::Ui, dir_str: &str) {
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

    fn render_shell_history_settings_group(&mut self, ui: &mut egui::Ui, is_dark: bool) {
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

    fn render_about_settings_group(&mut self, ui: &mut egui::Ui, is_dark: bool) {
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
            super::changelog::render_inline_changelog(ui, is_dark);
        });
        if open_github {
            self.open_url_in_browser("https://github.com/BrunoO/clipboard");
        }
    }
}

fn format_secret_clear_secs(secs: u64) -> String {
    if secs == 0 {
        crate::i18n::current().settings.off.clone()
    } else {
        format!("{secs}s")
    }
}

fn format_max_db_size_mb(limit_mb: u64) -> String {
    if limit_mb == 0 {
        crate::i18n::current().settings.unlimited.clone()
    } else if limit_mb >= 1024 && limit_mb.is_multiple_of(1024) {
        format!("{} GB", limit_mb / 1024)
    } else {
        format!("{limit_mb} MB")
    }
}
