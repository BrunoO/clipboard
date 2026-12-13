use super::{ActiveView, ClipboardApp};
use crate::icons;
use eframe::egui;

impl ClipboardApp {
    fn generator_card<R>(
        ui: &mut egui::Ui,
        is_dark: bool,
        add_contents: impl FnOnce(&mut egui::Ui) -> R,
    ) -> R {
        let fill = crate::theme::card_fill(is_dark, false);
        let stroke = crate::theme::card_stroke(is_dark, false);
        let shadow = crate::theme::card_shadow(is_dark, false);

        egui::Frame::group(ui.style())
            .corner_radius(crate::theme::card_rounding())
            .fill(fill)
            .stroke(stroke)
            .shadow(shadow)
            .inner_margin(12)
            .show(ui, add_contents)
            .inner
    }

    fn save_generator_preferences(&mut self) {
        self.settings.password_config = self.password_gen.config.clone();
        self.settings.generator_skip_history = self.password_gen.skip_history;
        self.settings.generator_reveal_value = self.password_gen.reveal_value;
        self.persist_settings();
    }

    pub(super) fn render_generator_panel(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        let ctx = ui.ctx().clone();

        egui::Panel::top("generator_sticky_header")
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
                let gen_tr = &crate::i18n::current().generator;
                ui.horizontal(|ui| {
                    ui.label(icons::label_job(
                        icons::KEY,
                        false,
                        &gen_tr.title,
                        15.0,
                        crate::theme::text_primary(is_dark),
                    ));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(icons::button_label_job(
                                ui,
                                icons::ARROW_LEFT,
                                &gen_tr.back_button,
                            ))
                            .on_hover_text(&gen_tr.back_tooltip)
                            .clicked()
                        {
                            self.active_view = ActiveView::History;
                        }
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(crate::theme::panel_background(is_dark))
                    .inner_margin(egui::Margin::symmetric(14, 12)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.render_generator_output_card(ui, &ctx, is_dark);
                        ui.add_space(10.0);

                        self.render_generator_mode_and_options(ui, is_dark);
                        ui.add_space(10.0);

                        Self::generator_card(ui, is_dark, |ui| {
                            let gen_tr = &crate::i18n::current().generator;
                            if Self::settings_toggle_row(
                                ui,
                                is_dark,
                                &gen_tr.skip_history_label,
                                &gen_tr.skip_history_desc,
                                &mut self.password_gen.skip_history,
                            ) {
                                self.save_generator_preferences();
                            }
                        });
                    });
            });
    }

    fn render_generator_output_card(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        is_dark: bool,
    ) {
        Self::generator_card(ui, is_dark, |ui| {
            let display_text = if self.password_gen.reveal_value {
                self.password_gen.current_value.as_str().to_owned()
            } else {
                "•".repeat(self.password_gen.current_value.chars().count().min(32))
            };

            egui::Frame::new()
                .fill(if is_dark {
                    egui::Color32::from_rgb(20, 21, 26)
                } else {
                    egui::Color32::from_rgb(243, 244, 248)
                })
                .stroke(crate::theme::card_stroke(is_dark, true))
                .corner_radius(6)
                .inner_margin(egui::Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&display_text)
                                    .monospace()
                                    .size(15.0_f32)
                                    .color(crate::theme::text_primary(is_dark))
                                    .strong(),
                            )
                            .wrap(),
                        );
                    });
                });

            ui.add_space(8.0);
            Self::render_generator_entropy_bar(ui, &self.password_gen.config, is_dark);
            ui.add_space(10.0);

            ui.horizontal_wrapped(|ui| {
                let gen_tr = &crate::i18n::current().generator;
                let accent = crate::theme::accent_color(is_dark);
                let copy_label = if self.settings.auto_paste {
                    &gen_tr.copy_and_paste
                } else {
                    &gen_tr.copy_and_dismiss
                };
                let primary_btn = egui::Button::new(icons::label_job(
                    icons::COPY,
                    false,
                    copy_label,
                    12.0,
                    egui::Color32::WHITE,
                ))
                .fill(accent)
                .stroke(egui::Stroke::new(1.0, accent))
                .corner_radius(crate::theme::button_rounding());
                if ui.add(primary_btn).clicked() {
                    self.copy_generated_password(ctx, true);
                }

                if ui
                    .button(icons::button_label_job(ui, icons::COPY, &gen_tr.copy))
                    .clicked()
                {
                    self.copy_generated_password(ctx, false);
                }

                let modifier = crate::platform::PRIMARY_MODIFIER_NAME;
                if ui
                    .button(icons::button_label_job(
                        ui,
                        icons::ARROWS_CLOCKWISE,
                        &gen_tr.regenerate,
                    ))
                    .on_hover_text(crate::i18n::fmt1(&gen_tr.regenerate_tooltip, modifier))
                    .clicked()
                {
                    self.password_gen.regenerate();
                }

                if ui
                    .button(icons::button_label_job(
                        ui,
                        icons::LOCK,
                        &gen_tr.save_secret,
                    ))
                    .on_hover_text(&gen_tr.save_secret_tooltip)
                    .clicked()
                {
                    let secret = self.password_gen.current_value.to_string();
                    self.open_new_secret_dialog_prefilled(secret);
                }

                self.render_reveal_toggle(ui);
            });
        });
    }

    /// Renders the reveal/hide password toggle and persists the preference on click.
    fn render_reveal_toggle(&mut self, ui: &mut egui::Ui) {
        let eye_icon = if self.password_gen.reveal_value {
            icons::EYE_SLASH
        } else {
            icons::EYE
        };
        let gen_tr = &crate::i18n::current().generator;
        if ui
            .button(icons::button_icon(eye_icon))
            .on_hover_text(if self.password_gen.reveal_value {
                &gen_tr.hide_tooltip
            } else {
                &gen_tr.reveal_tooltip
            })
            .clicked()
        {
            self.password_gen.reveal_value = !self.password_gen.reveal_value;
            self.save_generator_preferences();
        }
    }

    #[allow(clippy::cast_possible_truncation)]
    fn render_generator_entropy_bar(
        ui: &mut egui::Ui,
        config: &crate::password::PasswordConfig,
        is_dark: bool,
    ) {
        use crate::password::{classify_strength, estimate_entropy_bits, StrengthLevel};

        let bits = estimate_entropy_bits(config);
        let level = classify_strength(bits);
        let fraction = ((bits / 128.0) as f32).clamp(0.05, 1.0);
        let bar_color = match level {
            StrengthLevel::Weak => egui::Color32::from_rgb(220, 68, 55),
            StrengthLevel::Fair => egui::Color32::from_rgb(230, 159, 0),
            StrengthLevel::Strong => egui::Color32::from_rgb(46, 160, 67),
            StrengthLevel::VeryStrong => egui::Color32::from_rgb(16, 185, 129),
        };

        ui.horizontal(|ui| {
            ui.add(
                egui::ProgressBar::new(fraction)
                    .desired_width(180.0)
                    .fill(bar_color),
            );
            ui.label(
                egui::RichText::new(format!("{} • {:.0} bits", level.label(), bits))
                    .color(crate::theme::ensure_contrast(
                        bar_color,
                        crate::theme::panel_background(is_dark),
                        4.5,
                    ))
                    .size(11.5_f32)
                    .strong(),
            );
        });
    }

    fn render_generator_mode_pill(
        ui: &mut egui::Ui,
        is_dark: bool,
        selected: bool,
        icon: &str,
        label: &str,
    ) -> bool {
        let accent = crate::theme::accent_color(is_dark);
        let (fill, text_color) = if selected {
            (accent, egui::Color32::WHITE)
        } else {
            (
                crate::theme::card_fill(is_dark, false),
                crate::theme::text_primary(is_dark),
            )
        };
        ui.add(
            egui::Button::new(icons::label_job(icon, selected, label, 11.5, text_color))
                .fill(fill)
                .stroke(crate::theme::card_stroke(is_dark, selected))
                .corner_radius(crate::theme::pill_rounding()),
        )
        .clicked()
    }

    fn render_generator_mode_and_options(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        use crate::password::GeneratorMode;

        Self::generator_card(ui, is_dark, |ui| {
            ui.horizontal(|ui| {
                let old_mode = self.password_gen.config.mode;
                let is_pwd = self.password_gen.config.mode == GeneratorMode::Password;
                let is_pass = self.password_gen.config.mode == GeneratorMode::Passphrase;

                let gen_tr = &crate::i18n::current().generator;
                if Self::render_generator_mode_pill(
                    ui,
                    is_dark,
                    is_pwd,
                    icons::KEY,
                    &gen_tr.mode_password,
                ) {
                    self.password_gen.config.mode = GeneratorMode::Password;
                }
                if Self::render_generator_mode_pill(
                    ui,
                    is_dark,
                    is_pass,
                    icons::FILE_TEXT,
                    &gen_tr.mode_passphrase,
                ) {
                    self.password_gen.config.mode = GeneratorMode::Passphrase;
                }

                if self.password_gen.config.mode != old_mode {
                    self.password_gen.regenerate();
                    self.save_generator_preferences();
                }
            });

            ui.add_space(10.0);
            let changed = match self.password_gen.config.mode {
                GeneratorMode::Password => self.render_generator_password_options(ui, is_dark),
                GeneratorMode::Passphrase => self.render_generator_passphrase_options(ui, is_dark),
            };

            if changed {
                self.password_gen.regenerate();
                self.save_generator_preferences();
            }
        });
    }

    /// Renders a slider and editable value control without letting either exceed the row.
    fn render_generator_slider_controls(
        ui: &mut egui::Ui,
        is_dark: bool,
        value: &mut usize,
        min: usize,
        max: usize,
        suffix: &str,
    ) -> bool {
        const VALUE_CONTROL_WIDTH: f32 = 96.0;
        const MIN_SLIDER_WIDTH: f32 = 48.0;
        let slider_width =
            (ui.available_width() - VALUE_CONTROL_WIDTH - ui.spacing().item_spacing.x)
                .max(MIN_SLIDER_WIDTH);

        ui.scope(|ui| {
            crate::theme::style_slider(ui, is_dark);
            ui.spacing_mut().slider_width = slider_width;
            let mut changed = ui
                .add(egui::Slider::new(value, min..=max).show_value(false))
                .changed();
            changed |= ui
                .add(egui::DragValue::new(value).range(min..=max).suffix(suffix))
                .changed();
            changed
        })
        .inner
    }

    /// Renders the setting label and slider on one row when there is room, otherwise wraps
    /// the controls so the value remains visible in narrow windows.
    fn render_generator_slider_row(
        ui: &mut egui::Ui,
        is_dark: bool,
        label: &str,
        value: &mut usize,
        min: usize,
        max: usize,
        suffix: &str,
    ) -> bool {
        const INLINE_ROW_MIN_WIDTH: f32 = 460.0;

        if ui.available_width() >= INLINE_ROW_MIN_WIDTH {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(label).color(crate::theme::text_primary(is_dark)));
                Self::render_generator_slider_controls(ui, is_dark, value, min, max, suffix)
            })
            .inner
        } else {
            ui.label(egui::RichText::new(label).color(crate::theme::text_primary(is_dark)));
            ui.horizontal(|ui| {
                Self::render_generator_slider_controls(ui, is_dark, value, min, max, suffix)
            })
            .inner
        }
    }

    fn render_generator_password_options(&mut self, ui: &mut egui::Ui, is_dark: bool) -> bool {
        let gen_tr = &crate::i18n::current().generator;
        let mut changed = false;
        changed |= Self::render_generator_slider_row(
            ui,
            is_dark,
            &gen_tr.length,
            &mut self.password_gen.config.length,
            8,
            64,
            &gen_tr.chars_suffix,
        );
        ui.add_space(6.0);
        ui.separator();
        changed |= Self::settings_toggle_row(
            ui,
            is_dark,
            &gen_tr.uppercase_label,
            &gen_tr.uppercase_desc,
            &mut self.password_gen.config.uppercase,
        );
        ui.separator();
        changed |= Self::settings_toggle_row(
            ui,
            is_dark,
            &gen_tr.lowercase_label,
            &gen_tr.lowercase_desc,
            &mut self.password_gen.config.lowercase,
        );
        ui.separator();
        changed |= Self::settings_toggle_row(
            ui,
            is_dark,
            &gen_tr.numbers_label,
            &gen_tr.numbers_desc,
            &mut self.password_gen.config.numbers,
        );
        ui.separator();
        changed |= Self::settings_toggle_row(
            ui,
            is_dark,
            &gen_tr.symbols_label,
            &gen_tr.symbols_desc,
            &mut self.password_gen.config.symbols,
        );
        ui.separator();
        changed |= Self::settings_toggle_row(
            ui,
            is_dark,
            &gen_tr.ambiguous_label,
            &gen_tr.ambiguous_desc,
            &mut self.password_gen.config.exclude_ambiguous,
        );
        changed
    }

    fn render_generator_passphrase_options(&mut self, ui: &mut egui::Ui, is_dark: bool) -> bool {
        use crate::password::PassphraseSeparator;

        let gen_tr = &crate::i18n::current().generator;
        let mut changed = false;
        changed |= Self::render_generator_slider_row(
            ui,
            is_dark,
            &gen_tr.words,
            &mut self.password_gen.config.word_count,
            4,
            10,
            &gen_tr.words_suffix,
        );
        ui.add_space(6.0);
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(&gen_tr.separator)
                    .size(12.0)
                    .color(crate::theme::text_primary(is_dark)),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                egui::ComboBox::from_id_salt("passphrase_sep_combo")
                    .selected_text(self.password_gen.config.separator.label())
                    .show_ui(ui, |ui| {
                        for &sep in PassphraseSeparator::all() {
                            if ui
                                .selectable_value(
                                    &mut self.password_gen.config.separator,
                                    sep,
                                    sep.label(),
                                )
                                .clicked()
                            {
                                changed = true;
                            }
                        }
                    });
            });
        });
        ui.separator();
        changed |= Self::settings_toggle_row(
            ui,
            is_dark,
            &gen_tr.capitalize_label,
            &gen_tr.capitalize_desc,
            &mut self.password_gen.config.capitalize,
        );
        ui.separator();
        changed |= Self::settings_toggle_row(
            ui,
            is_dark,
            &gen_tr.include_number_label,
            &gen_tr.include_number_desc,
            &mut self.password_gen.config.include_number,
        );
        changed
    }
}
