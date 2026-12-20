use super::ClipboardApp;
use crate::icons;
use eframe::egui;

mod appearance;
mod behavior;
mod developer;
mod diagnostics;
mod hotkeys;
mod quick_transform;
mod security;

const SIDEBAR_MIN_WIDTH: f32 = 480.0;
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
        let haystacks: &[&str] = match self {
            Self::Appearance => &[
                self.section().label(),
                &tr.settings_appearance.title,
                &tr.settings_appearance.theme_label,
                &tr.settings_appearance.language_label,
                &tr.settings_appearance.ui_mode_label,
                "theme dark light system language minimal full compact invisibles whitespace font weight semibold zoom scale graisse police",
            ],
            Self::Behavior => &[
                self.section().label(),
                &tr.settings.behavior_title,
                &tr.settings.auto_paste_label,
                &tr.settings.preserve_formatting_label,
                &tr.settings.preserve_formatting_desc,
                &tr.settings.restore_focus_label,
                &tr.settings.autostart_label,
                "auto-paste focus restore autostart startup login tray taskbar behavior formatting formatted rtf html rich text plain",
            ],
            Self::Hotkeys => &[
                self.section().label(),
                &tr.settings.shortcuts_title,
                &tr.settings.toggle_window_label,
                &tr.settings.paste_next_label,
                &tr.settings.quick_transform_label,
                "hotkey shortcut toggle paste next stack lifo fifo quick transform",
            ],
            Self::Security => &[
                self.section().label(),
                &tr.settings.security_title,
                &tr.settings.vault_limit_label,
                &tr.settings.image_index_title,
                &tr.settings.vault_storage_title,
                "vault security encryption sqlcipher keyring secret mask ocr qr storage budget backup restore ditto clear source app",
            ],
            Self::Scripts => &[
                self.section().label(),
                &tr.settings.scripts_title,
                &tr.settings.scripts_desc,
                "developer rhai script custom transform folder reload",
            ],
            Self::ShellHistory => &[
                self.section().label(),
                &tr.settings.shell_history_title,
                &tr.settings.shell_history_desc,
                "shell history zsh bash powershell terminal pin command",
            ],
            Self::Logging => &[
                self.section().label(),
                &tr.settings.diagnostics_title,
                &tr.settings.log_file_path,
                "diagnostics log logging debug file folder",
            ],
            Self::About => &[
                self.section().label(),
                &tr.settings.about_title,
                &tr.changelog.title,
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
        crate::theme::card_frame(is_dark)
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

    fn toggle_switch(
        ui: &mut egui::Ui,
        on: &mut bool,
        is_dark: bool,
        reduce_motion: bool,
    ) -> egui::Response {
        let desired_size = egui::vec2(36.0, 20.0);
        let (rect, mut response) = ui.allocate_exact_size(desired_size, egui::Sense::click());
        if response.clicked() {
            *on = !*on;
            response.mark_changed();
        }
        response = response.on_hover_cursor(egui::CursorIcon::PointingHand);

        if ui.is_rect_visible(rect) {
            let how_on = if reduce_motion {
                if *on {
                    1.0
                } else {
                    0.0
                }
            } else {
                ui.ctx().animate_bool_responsive(response.id, *on)
            };
            let radius = rect.height() * 0.5;
            let off_fill = crate::theme::toggle_off_fill(is_dark);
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

            // Focus ring for keyboard navigation
            if response.has_focus() {
                ui.painter().rect_stroke(
                    rect.expand(2.0),
                    radius + 1.0,
                    egui::Stroke::new(2.0, crate::theme::accent_color(is_dark)),
                    egui::StrokeKind::Inside,
                );
            }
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
        let sidebar_bg = crate::theme::sidebar_background(is_dark);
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
    pub(super) fn settings_toggle_row(
        ui: &mut egui::Ui,
        is_dark: bool,
        title: &str,
        subtitle: &str,
        value: &mut bool,
        reduce_motion: bool,
    ) -> bool {
        let mut changed = false;
        Self::settings_row(ui, is_dark, title, Some(subtitle), 48.0, |ui| {
            changed = Self::toggle_switch(ui, value, is_dark, reduce_motion).changed();
        });
        changed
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
