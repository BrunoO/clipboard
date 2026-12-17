//! Settings view: hotkeys group.

use super::super::ClipboardApp;
use super::HotkeyRowAction;
use crate::icons;
use eframe::egui;

impl ClipboardApp {
    pub(super) fn render_hotkey_settings_group(&mut self, ui: &mut egui::Ui, is_dark: bool) {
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

    pub(super) fn render_hotkey_collision_banners(&self, ui: &mut egui::Ui, is_dark: bool) {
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

    pub(super) fn render_keycap_pill(
        ui: &mut egui::Ui,
        label: &str,
        is_dark: bool,
        accented: bool,
    ) {
        let accent = crate::theme::accent_color(is_dark);
        let fill = if accented {
            accent.gamma_multiply(if is_dark { 0.22 } else { 0.12 })
        } else {
            crate::theme::keycap_fill(is_dark)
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

    pub(super) fn render_manual_hotkey_editor(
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

    pub(super) fn render_hotkey_recorder_box_contents(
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
                let held_mods = super::super::active_modifier_labels(ui.input(|i| i.modifiers));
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

    pub(super) const fn is_hotkey_recording(&self, action: crate::hotkey::HotkeyAction) -> bool {
        match action {
            crate::hotkey::HotkeyAction::ToggleWindow => self.dialogs.recording_toggle_hotkey,
            crate::hotkey::HotkeyAction::PasteNext => self.dialogs.recording_paste_next_hotkey,
            crate::hotkey::HotkeyAction::QuickTransform => {
                self.dialogs.recording_quick_transform_hotkey
            }
        }
    }

    pub(super) fn hotkey_row_descriptors(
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

    pub(super) fn render_hotkey_editor_row(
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

    pub(super) fn render_hotkey_row_buttons(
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

    pub(super) fn apply_hotkey_row_ui_action(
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

    pub(super) fn render_hotkey_recorder_hint(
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

    pub(super) fn render_hotkey_registration_status(&self, ui: &mut egui::Ui, is_dark: bool) {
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
    pub(crate) fn update_hotkeys_from_settings(&mut self) -> bool {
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

    pub(super) fn cancel_all_hotkey_recorders(&mut self) {
        self.cancel_recording_toggle_hotkey();
        self.cancel_recording_paste_next_hotkey();
        self.cancel_recording_quick_transform_hotkey();
    }

    pub(crate) fn cancel_recording_hotkey(&mut self, action: crate::hotkey::HotkeyAction) {
        match action {
            crate::hotkey::HotkeyAction::ToggleWindow => self.cancel_recording_toggle_hotkey(),
            crate::hotkey::HotkeyAction::PasteNext => self.cancel_recording_paste_next_hotkey(),
            crate::hotkey::HotkeyAction::QuickTransform => {
                self.cancel_recording_quick_transform_hotkey();
            }
        }
    }

    pub(crate) fn clear_hotkey(&mut self, action: crate::hotkey::HotkeyAction) {
        match action {
            crate::hotkey::HotkeyAction::ToggleWindow => self.clear_toggle_hotkey(),
            crate::hotkey::HotkeyAction::PasteNext => self.clear_paste_next_hotkey(),
            crate::hotkey::HotkeyAction::QuickTransform => self.clear_quick_transform_hotkey(),
        }
    }

    /// Starts recording a toggle hotkey (cancels any other active hotkey recorder).
    pub(crate) fn start_recording_toggle_hotkey(&mut self) {
        self.cancel_all_hotkey_recorders();
        self.dialogs.recording_toggle_hotkey = true;
        self.dialogs.hotkey_conflict_error = None;
    }

    /// Cancels toggle hotkey recording or manual text editing.
    pub(crate) fn cancel_recording_toggle_hotkey(&mut self) {
        self.dialogs.recording_toggle_hotkey = false;
        self.dialogs.manual_toggle_hotkey_edit = false;
        self.dialogs.hotkey_recording_hint = None;
        self.dialogs.pending_toggle_hotkey.clear();
    }

    /// Clears the saved toggle hotkey and unregisters it.
    pub(crate) fn clear_toggle_hotkey(&mut self) {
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
    pub(crate) fn reset_toggle_hotkey(&mut self) {
        self.dialogs.pending_toggle_hotkey = crate::settings::default_toggle_hotkey();
        self.apply_toggle_hotkey();
    }

    /// Applies the pending toggle hotkey after validating hard conflict rules.
    pub(crate) fn apply_toggle_hotkey(&mut self) {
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
    pub(crate) fn start_recording_paste_next_hotkey(&mut self) {
        self.cancel_all_hotkey_recorders();
        self.dialogs.recording_paste_next_hotkey = true;
        self.dialogs.hotkey_conflict_error = None;
    }

    /// Cancels Paste Next hotkey recording or manual text editing.
    pub(crate) fn cancel_recording_paste_next_hotkey(&mut self) {
        self.dialogs.recording_paste_next_hotkey = false;
        self.dialogs.manual_paste_next_hotkey_edit = false;
        self.dialogs.hotkey_recording_hint = None;
        self.dialogs.pending_paste_next_hotkey.clear();
    }

    /// Clears the saved Paste Next hotkey and unregisters it.
    pub(crate) fn clear_paste_next_hotkey(&mut self) {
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
    pub(crate) fn reset_paste_next_hotkey(&mut self) {
        self.dialogs.pending_paste_next_hotkey = crate::settings::default_paste_next_hotkey();
        self.apply_paste_next_hotkey();
    }

    /// Applies the pending Paste Next hotkey after validating hard conflict rules.
    pub(crate) fn apply_paste_next_hotkey(&mut self) {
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
    pub(crate) fn start_recording_quick_transform_hotkey(&mut self) {
        self.cancel_all_hotkey_recorders();
        self.dialogs.recording_quick_transform_hotkey = true;
        self.dialogs.hotkey_conflict_error = None;
    }

    /// Cancels Quick Transform hotkey recording or manual text editing.
    pub(crate) fn cancel_recording_quick_transform_hotkey(&mut self) {
        self.dialogs.recording_quick_transform_hotkey = false;
        self.dialogs.manual_quick_transform_hotkey_edit = false;
        self.dialogs.hotkey_recording_hint = None;
        self.dialogs.pending_quick_transform_hotkey.clear();
    }

    /// Clears the saved Quick Transform hotkey and unregisters it.
    pub(crate) fn clear_quick_transform_hotkey(&mut self) {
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
    pub(crate) fn apply_quick_transform_hotkey(&mut self) {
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
}
