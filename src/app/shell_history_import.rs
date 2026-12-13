use super::ClipboardApp;
use crate::icons;
use crate::shell_history::{parse_history_file, HistoryCommand, HistoryFormat, HistorySource};
use eframe::egui;
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Instant;

const VISIBLE_BATCH_STEP: usize = 150;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum CommandFilter {
    #[default]
    Useful,
    All,
    Repeated,
    Multiline,
}

impl CommandFilter {
    const ALL_VARIANTS: [Self; 4] = [Self::Useful, Self::All, Self::Repeated, Self::Multiline];

    fn label(self) -> &'static str {
        let sh = &crate::i18n::current().shell_history;
        match self {
            Self::Useful => &sh.filter_useful,
            Self::All => &sh.filter_all,
            Self::Repeated => &sh.filter_repeated,
            Self::Multiline => &sh.filter_multiline,
        }
    }

    const fn icon(self) -> &'static str {
        match self {
            Self::Useful => icons::TERMINAL,
            Self::All => icons::CLOCK_COUNTER_CLOCKWISE,
            Self::Repeated => icons::ARROWS_CLOCKWISE,
            Self::Multiline => icons::CODE,
        }
    }

    fn matches(self, item: &HistoryCommand) -> bool {
        match self {
            Self::Useful => item.is_useful(),
            Self::All => true,
            Self::Repeated => item.occurrences > 1,
            Self::Multiline => item.command.contains('\n'),
        }
    }
}

#[derive(Default)]
pub(crate) struct ShellHistoryImportState {
    pub(crate) open: bool,
    sources: Vec<HistorySource>,
    selected_source: Option<usize>,
    custom_path: Option<PathBuf>,
    format: HistoryFormat,
    commands: Vec<HistoryCommand>,
    pinned_indices: HashSet<usize>,
    expanded_indices: HashSet<usize>,
    pending_sensitive_confirm: Option<usize>,
    search: String,
    filter: CommandFilter,
    cached_matches: Vec<usize>,
    filter_counts: [usize; 4],
    filter_dirty: bool,
    visible_limit: usize,
    skipped_invalid_encoding: usize,
    session_pinned_count: usize,
    error: Option<String>,
}

impl std::fmt::Debug for ShellHistoryImportState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShellHistoryImportState")
            .field("open", &self.open)
            .field(
                "sources",
                &format_args!("[{} candidates]", self.sources.len()),
            )
            .field("selected_source", &self.selected_source)
            .field(
                "custom_path",
                &self.custom_path.as_ref().map(|_| "[path redacted]"),
            )
            .field("format", &self.format)
            .field(
                "commands",
                &format_args!("[{} redacted]", self.commands.len()),
            )
            .field("pinned_indices", &self.pinned_indices.len())
            .field("expanded_indices", &self.expanded_indices.len())
            .field("pending_sensitive_confirm", &self.pending_sensitive_confirm)
            .field("search", &"[redacted]")
            .field("filter", &self.filter)
            .field("cached_matches", &self.cached_matches.len())
            .field("filter_counts", &self.filter_counts)
            .field("filter_dirty", &self.filter_dirty)
            .field("visible_limit", &self.visible_limit)
            .field("skipped_invalid_encoding", &self.skipped_invalid_encoding)
            .field("session_pinned_count", &self.session_pinned_count)
            .field("error", &self.error)
            .finish()
    }
}

enum PickerAction {
    SelectSource(usize),
    ChangeFormat(HistoryFormat),
    Browse,
    PinCommand(usize),
    Close,
}

impl ClipboardApp {
    pub(super) fn open_shell_history_import(&mut self) {
        if !crate::platform::shell_history_import_supported() {
            return;
        }

        let mut state = ShellHistoryImportState {
            open: true,
            sources: crate::platform::shell_history_sources(),
            visible_limit: VISIBLE_BATCH_STEP,
            ..ShellHistoryImportState::default()
        };
        if let Some(source) = state.sources.first() {
            state.format = source.format;
            state.selected_source = Some(0);
        }
        self.dialogs.shell_history_import = state;
        if self.dialogs.shell_history_import.selected_source.is_some() {
            self.load_active_shell_history_source();
        }
    }

    pub(super) fn render_shell_history_import_modal(&mut self, ctx: &egui::Context, is_dark: bool) {
        if !self.dialogs.shell_history_import.open {
            return;
        }

        let viewport_id = egui::ViewportId::from_hash_of("shell_history_import");
        if Self::render_modal_backdrop(ctx, "shell_history_import_backdrop") {
            self.close_shell_history_import(ctx, viewport_id);
            return;
        }

        let root_rect = ctx.input(|input| input.viewport().outer_rect);
        let mut viewport_builder = egui::ViewportBuilder::default()
            .with_title(crate::i18n::current().shell_history.title.as_str())
            .with_titlebar_shown(true)
            .with_title_shown(true)
            .with_inner_size([720.0, 580.0])
            .with_min_inner_size([540.0, 400.0])
            .with_resizable(true);
        if let Some(rect) = root_rect {
            viewport_builder =
                viewport_builder.with_position(rect.center() - egui::vec2(360.0, 290.0));
        }

        let mut action = None;
        let mut close_requested = false;
        let mut escape_pressed = false;
        {
            let state = &mut self.dialogs.shell_history_import;
            ensure_filtered_cache(state);

            ctx.show_viewport_immediate(viewport_id, viewport_builder, |ui, _viewport_class| {
                close_requested = ui.input(|input| input.viewport().close_requested());
                if close_requested {
                    return;
                }
                escape_pressed = ui.input(|input| input.key_pressed(egui::Key::Escape));

                let max_rect = ui.max_rect();
                ui.painter()
                    .rect_filled(max_rect, 0.0, crate::theme::panel_background(is_dark));
                crate::theme::paint_brand_top_accent(ui.painter(), max_rect, is_dark);

                render_header_panel(ui, state, is_dark, &mut action);
                render_footer_panel(ui, state, is_dark, &mut action);
                render_command_list_panel(ui, state, is_dark, &mut action);
            });
        }

        if close_requested {
            self.close_shell_history_import(ctx, viewport_id);
            return;
        }

        if escape_pressed && action.is_none() {
            let state = &mut self.dialogs.shell_history_import;
            if state.pending_sensitive_confirm.is_some() {
                state.pending_sensitive_confirm = None;
            } else if !state.search.is_empty() {
                state.search.clear();
                state.filter_dirty = true;
                state.visible_limit = VISIBLE_BATCH_STEP;
            } else {
                action = Some(PickerAction::Close);
            }
        }

        self.handle_picker_action(action.as_ref(), ctx, viewport_id);
    }

    fn handle_picker_action(
        &mut self,
        action: Option<&PickerAction>,
        ctx: &egui::Context,
        viewport_id: egui::ViewportId,
    ) {
        match action {
            Some(PickerAction::SelectSource(index)) => {
                if let Some(format) = self
                    .dialogs
                    .shell_history_import
                    .sources
                    .get(*index)
                    .map(|source| source.format)
                {
                    let state = &mut self.dialogs.shell_history_import;
                    state.selected_source = Some(*index);
                    state.custom_path = None;
                    state.format = format;
                    self.load_active_shell_history_source();
                }
            }
            Some(PickerAction::ChangeFormat(format)) => {
                self.dialogs.shell_history_import.format = *format;
                self.load_active_shell_history_source();
            }
            Some(PickerAction::Browse) => self.browse_shell_history_file(),
            Some(PickerAction::PinCommand(index)) => self.pin_shell_history_command(*index),
            Some(PickerAction::Close) => self.close_shell_history_import(ctx, viewport_id),
            None => {}
        }
    }

    fn close_shell_history_import(&mut self, ctx: &egui::Context, viewport_id: egui::ViewportId) {
        ctx.send_viewport_cmd_to(viewport_id, egui::ViewportCommand::Close);
        self.dialogs.shell_history_import = ShellHistoryImportState::default();
    }

    fn browse_shell_history_file(&mut self) {
        let title = crate::i18n::fmt1(
            &crate::i18n::current().shell_history.select_history_file,
            crate::platform::shell_history_description(),
        );
        let path = rfd::FileDialog::new().set_title(title).pick_file();
        self.window_state.last_show_instant = Some(Instant::now());
        let Some(path) = path else {
            return;
        };

        let state = &mut self.dialogs.shell_history_import;
        state.format = HistoryFormat::inferred_from_path(&path);
        state.custom_path = Some(path);
        state.selected_source = None;
        self.load_active_shell_history_source();
    }

    fn load_active_shell_history_source(&mut self) {
        let selected = {
            let state = &self.dialogs.shell_history_import;
            active_source(state).map(|(path, format)| (path.to_path_buf(), format))
        };
        let Some((path, format)) = selected else {
            return;
        };

        let existing_pinned: HashSet<String> = self
            .items
            .iter()
            .filter(|item| item.is_pinned)
            .map(|item| item.content.clone())
            .collect();

        match parse_history_file(&path, format) {
            Ok(parsed) => {
                let state = &mut self.dialogs.shell_history_import;
                state.pinned_indices = parsed
                    .commands
                    .iter()
                    .enumerate()
                    .filter(|(_, cmd)| existing_pinned.contains(cmd.command.as_str()))
                    .map(|(index, _)| index)
                    .collect();
                state.commands = parsed.commands;
                state.skipped_invalid_encoding = parsed.skipped_invalid_encoding;
                state.expanded_indices.clear();
                state.pending_sensitive_confirm = None;
                state.visible_limit = VISIBLE_BATCH_STEP;
                state.filter_counts = compute_filter_counts(&state.commands);
                // If the default Useful filter would be empty while commands exist, show All.
                if state.filter == CommandFilter::Useful
                    && state.filter_counts[0] == 0
                    && !state.commands.is_empty()
                {
                    state.filter = CommandFilter::All;
                }
                state.filter_dirty = true;
                state.error = None;
                ensure_filtered_cache(state);
            }
            Err(error) => {
                let state = &mut self.dialogs.shell_history_import;
                state.commands.clear();
                state.pinned_indices.clear();
                state.expanded_indices.clear();
                state.pending_sensitive_confirm = None;
                state.cached_matches.clear();
                state.filter_counts = [0; 4];
                state.skipped_invalid_encoding = 0;
                state.filter_dirty = false;
                state.error = Some(error.to_string());
            }
        }
    }

    fn pin_shell_history_command(&mut self, index: usize) {
        let Some(command) = self
            .dialogs
            .shell_history_import
            .commands
            .get(index)
            .map(|item| zeroize::Zeroizing::new(item.command.to_string()))
        else {
            return;
        };

        match self.db.import_pinned_commands(&[command.as_str()]) {
            Ok(summary) => {
                self.refresh_items();
                let state = &mut self.dialogs.shell_history_import;
                state.pinned_indices.insert(index);
                state.pending_sensitive_confirm = None;
                state.error = None;
                let sh = &crate::i18n::current().shell_history;
                if summary.added > 0 || summary.promoted > 0 {
                    state.session_pinned_count += 1;
                    self.show_toast(&format!("{} {}", icons::PUSH_PIN, sh.toast_pinned));
                } else {
                    self.show_toast(&format!("{} {}", icons::CHECK, sh.toast_already_pinned));
                }
            }
            Err(error) => {
                self.dialogs.shell_history_import.error = Some(error.to_string());
                self.report_db_write_failure("pin shell history command", &error);
            }
        }
    }
}

fn active_source(state: &ShellHistoryImportState) -> Option<(&std::path::Path, HistoryFormat)> {
    if let Some(path) = state.custom_path.as_deref() {
        return Some((path, state.format));
    }
    let source = state.sources.get(state.selected_source?)?;
    Some((&source.path, state.format))
}

fn compute_filter_counts(commands: &[HistoryCommand]) -> [usize; 4] {
    let mut counts = [0; 4];
    for cmd in commands {
        if CommandFilter::Useful.matches(cmd) {
            counts[0] += 1;
        }
        counts[1] += 1;
        if CommandFilter::Repeated.matches(cmd) {
            counts[2] += 1;
        }
        if CommandFilter::Multiline.matches(cmd) {
            counts[3] += 1;
        }
    }
    counts
}

fn ensure_filtered_cache(state: &mut ShellHistoryImportState) {
    if !state.filter_dirty {
        return;
    }
    let terms = super::search_highlight::parse_search_terms(&state.search);
    state.cached_matches.clear();
    for (index, item) in state.commands.iter().enumerate() {
        if state.filter.matches(item) && matches_all_terms(item.command.as_str(), &terms) {
            state.cached_matches.push(index);
        }
    }
    state.filter_dirty = false;
}

fn render_header_panel(
    ui: &mut egui::Ui,
    state: &mut ShellHistoryImportState,
    is_dark: bool,
    action: &mut Option<PickerAction>,
) {
    egui::Panel::top("shell_history_header")
        .frame(
            egui::Frame::new()
                .fill(crate::theme::panel_background(is_dark))
                .inner_margin(egui::Margin {
                    left: 16,
                    right: 16,
                    top: 14,
                    bottom: 10,
                }),
        )
        .show(ui, |ui| {
            render_header_source_row(ui, state, is_dark, action);
            ui.add_space(10.0);
            render_search_bar(ui, state, is_dark);
            ui.add_space(8.0);
            render_header_filter_row(ui, state, is_dark);

            if let Some(error) = state.error.as_deref() {
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(format!("{} {error}", icons::WARNING))
                        .size(11.5)
                        .color(crate::theme::warning_color(is_dark)),
                );
            }
        });
}

fn render_header_source_row(
    ui: &mut egui::Ui,
    state: &ShellHistoryImportState,
    is_dark: bool,
    action: &mut Option<PickerAction>,
) {
    let sh = &crate::i18n::current().shell_history;
    ui.horizontal(|ui| {
        ui.label(icons::label_job(
            icons::TERMINAL,
            false,
            &sh.title,
            15.0,
            crate::theme::text_primary(is_dark),
        ));

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .button(&sh.browse)
                .on_hover_text(crate::i18n::fmt1(
                    &crate::i18n::current()
                        .shell_history
                        .open_custom_history_tooltip,
                    crate::platform::shell_history_description(),
                ))
                .clicked()
            {
                *action = Some(PickerAction::Browse);
            }

            if state.custom_path.is_some() {
                render_format_selector(ui, state, action);
            }

            if !state.sources.is_empty() {
                let selected_text = state.custom_path.as_deref().map_or_else(
                    || {
                        state
                            .selected_source
                            .and_then(|idx| state.sources.get(idx))
                            .map_or_else(|| sh.choose_history.clone(), source_compact_label)
                    },
                    |path| short_path_label(path, state.format),
                );

                egui::ComboBox::from_id_salt("shell_history_source_picker")
                    .selected_text(selected_text)
                    .width(240.0)
                    .show_ui(ui, |ui| {
                        for (index, source) in state.sources.iter().enumerate() {
                            let is_selected =
                                state.selected_source == Some(index) && state.custom_path.is_none();
                            if ui
                                .selectable_label(is_selected, source_compact_label(source))
                                .on_hover_text(source.path.display().to_string())
                                .clicked()
                                && !is_selected
                            {
                                *action = Some(PickerAction::SelectSource(index));
                            }
                        }
                    });
            }
        });
    });
}

fn render_header_filter_row(ui: &mut egui::Ui, state: &mut ShellHistoryImportState, is_dark: bool) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (idx, variant) in CommandFilter::ALL_VARIANTS.into_iter().enumerate() {
            let selected = state.filter == variant;
            if crate::theme::render_segmented_tab(
                ui,
                is_dark,
                selected,
                variant.icon(),
                variant.label(),
                state.filter_counts[idx],
            )
            .clicked()
                && !selected
            {
                state.filter = variant;
                state.filter_dirty = true;
                state.visible_limit = VISIBLE_BATCH_STEP;
            }
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if state.skipped_invalid_encoding > 0 {
                ui.label(
                    egui::RichText::new(format!(
                        "{} {}",
                        icons::WARNING,
                        crate::i18n::fmt1(
                            &crate::i18n::current().shell_history.skipped_suffix,
                            state.skipped_invalid_encoding
                        )
                    ))
                    .size(10.5)
                    .color(crate::theme::warning_color(is_dark)),
                )
                .on_hover_text(&crate::i18n::current().shell_history.skipped_tooltip);
            }
            if !state.search.is_empty() {
                let chrome = &crate::i18n::current().chrome;
                let matches = state.cached_matches.len();
                ui.label(
                    egui::RichText::new(crate::i18n::fmt1(
                        crate::i18n::plural(matches, &chrome.match_singular, &chrome.match_plural),
                        matches,
                    ))
                    .size(11.0)
                    .color(crate::theme::text_secondary(is_dark)),
                );
            }
        });
    });
}

fn render_format_selector(
    ui: &mut egui::Ui,
    state: &ShellHistoryImportState,
    action: &mut Option<PickerAction>,
) {
    let mut format = state.format;
    egui::ComboBox::from_id_salt("shell_history_custom_format")
        .selected_text(format.display_name())
        .width(92.0)
        .show_ui(ui, |ui| {
            for candidate in HistoryFormat::ALL {
                if ui
                    .selectable_value(&mut format, candidate, candidate.display_name())
                    .clicked()
                    && candidate != state.format
                {
                    *action = Some(PickerAction::ChangeFormat(candidate));
                }
            }
        });
}

fn render_search_bar(ui: &mut egui::Ui, state: &mut ShellHistoryImportState, is_dark: bool) {
    let focus_requested =
        ui.input(|input| input.modifiers.command && input.key_pressed(egui::Key::F));
    let search_id = ui.make_persistent_id("shell_history_search_input");
    let is_focused = ui.memory(|mem| mem.has_focus(search_id));

    egui::Frame::new()
        .corner_radius(crate::theme::search_rounding())
        .fill(crate::theme::search_bg(is_dark))
        .stroke(crate::theme::search_stroke(is_dark, is_focused))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    icons::outlined(icons::MAGNIFYING_GLASS)
                        .size(14.0)
                        .color(crate::theme::text_secondary(is_dark)),
                );
                let sh = &crate::i18n::current().shell_history;
                let chrome = &crate::i18n::current().chrome;
                let modifier = crate::platform::PRIMARY_MODIFIER_NAME;
                let has_query = !state.search.trim().is_empty();
                let match_label = if has_query {
                    let count = state.cached_matches.len();
                    if count == 1 {
                        chrome.match_singular.clone()
                    } else {
                        crate::i18n::fmt1(&chrome.match_plural, count)
                    }
                } else {
                    String::new()
                };
                let count_reserve = if has_query { 72.0 } else { 0.0 };
                let clear_reserve = if state.search.is_empty() { 0.0 } else { 26.0 };
                let desired_width =
                    (ui.available_width() - clear_reserve - count_reserve).max(120.0);
                let response = ui.add(
                    egui::TextEdit::singleline(&mut state.search)
                        .id(search_id)
                        .frame(egui::Frame::NONE)
                        .desired_width(desired_width)
                        .hint_text(crate::i18n::fmt1(&sh.search_hint, modifier)),
                );
                if focus_requested {
                    response.request_focus();
                }
                if response.changed() {
                    state.filter_dirty = true;
                    state.visible_limit = VISIBLE_BATCH_STEP;
                }
                if has_query {
                    ui.label(
                        egui::RichText::new(&match_label)
                            .size(10.5)
                            .color(crate::theme::text_secondary(is_dark)),
                    );
                }
                if !state.search.is_empty()
                    && ui
                        .add(
                            egui::Button::new(icons::button_icon(icons::X))
                                .frame(false)
                                .min_size(egui::vec2(20.0, 20.0)),
                        )
                        .on_hover_text(&sh.clear_search)
                        .clicked()
                {
                    state.search.clear();
                    state.filter_dirty = true;
                    state.visible_limit = VISIBLE_BATCH_STEP;
                }
            });
        });
}

fn render_command_list_panel(
    ui: &mut egui::Ui,
    state: &mut ShellHistoryImportState,
    is_dark: bool,
    action: &mut Option<PickerAction>,
) {
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(crate::theme::panel_background(is_dark))
                .inner_margin(egui::Margin::symmetric(16, 4)),
        )
        .show(ui, |ui| {
            if state.commands.is_empty() {
                render_empty_state(ui, state, is_dark, action);
                return;
            }

            if state.cached_matches.is_empty() {
                let sh = &crate::i18n::current().shell_history;
                ui.vertical_centered(|ui| {
                    ui.add_space(40.0);
                    ui.label(
                        egui::RichText::new(&sh.no_matches)
                            .size(13.0)
                            .color(crate::theme::text_secondary(is_dark)),
                    );
                    if state.filter != CommandFilter::All {
                        ui.add_space(8.0);
                        if ui.button(&sh.search_in_all).clicked() {
                            state.filter = CommandFilter::All;
                            state.filter_dirty = true;
                            state.visible_limit = VISIBLE_BATCH_STEP;
                        }
                    }
                });
                return;
            }

            let total_matches = state.cached_matches.len();
            let visible_count = total_matches.min(state.visible_limit);
            let visible_indices: Vec<usize> = state.cached_matches[..visible_count].to_vec();

            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    for index in visible_indices {
                        render_command_card(ui, state, is_dark, index, action);
                    }

                    if visible_count < total_matches {
                        ui.add_space(4.0);
                        ui.vertical_centered(|ui| {
                            let remaining = total_matches - visible_count;
                            if ui
                                .button(crate::i18n::fmt1(
                                    &crate::i18n::current().shell_history.show_more,
                                    remaining,
                                ))
                                .clicked()
                            {
                                state.visible_limit += VISIBLE_BATCH_STEP;
                            }
                        });
                        ui.add_space(8.0);
                    }
                });
        });
}

fn render_empty_state(
    ui: &mut egui::Ui,
    state: &ShellHistoryImportState,
    is_dark: bool,
    action: &mut Option<PickerAction>,
) {
    ui.vertical_centered(|ui| {
        ui.add_space(48.0);
        egui::Frame::new()
            .corner_radius(crate::theme::card_rounding())
            .fill(crate::theme::card_fill(is_dark, false))
            .stroke(crate::theme::card_stroke(is_dark, false))
            .inner_margin(egui::Margin::symmetric(24, 20))
            .show(ui, |ui| {
                ui.set_max_width(360.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        icons::outlined(icons::TERMINAL)
                            .size(28.0)
                            .color(crate::theme::accent_color(is_dark)),
                    );
                    ui.add_space(8.0);
                    let title = if state.sources.is_empty() && state.custom_path.is_none() {
                        crate::i18n::current()
                            .shell_history
                            .empty_no_history_title
                            .as_str()
                    } else {
                        crate::i18n::current()
                            .shell_history
                            .empty_no_commands_title
                            .as_str()
                    };
                    let body = if state.sources.is_empty() && state.custom_path.is_none() {
                        crate::i18n::fmt1(
                            &crate::i18n::current().shell_history.empty_browse_body,
                            crate::platform::shell_history_description(),
                        )
                    } else {
                        crate::i18n::current()
                            .shell_history
                            .empty_no_readable_commands
                            .clone()
                    };
                    ui.label(
                        egui::RichText::new(title)
                            .size(14.0)
                            .strong()
                            .color(crate::theme::text_primary(is_dark)),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(body)
                            .size(11.5)
                            .color(crate::theme::text_secondary(is_dark)),
                    );
                    ui.add_space(12.0);
                    if ui
                        .button(&crate::i18n::current().shell_history.browse_file)
                        .clicked()
                    {
                        *action = Some(PickerAction::Browse);
                    }
                });
            });
    });
}

fn render_command_card(
    ui: &mut egui::Ui,
    state: &mut ShellHistoryImportState,
    is_dark: bool,
    index: usize,
    action: &mut Option<PickerAction>,
) {
    let is_pinned = state.pinned_indices.contains(&index);
    let is_expanded = state.expanded_indices.contains(&index);
    let awaiting_confirm = state.pending_sensitive_confirm == Some(index);
    let item = &state.commands[index];
    let potentially_sensitive = item.potentially_sensitive;
    let occurrences = item.occurrences;
    let timestamp = item.timestamp;

    let (preview_text, needs_expansion) =
        build_command_preview(item.command.as_str(), &state.search, is_expanded);

    let fill = crate::theme::card_fill(is_dark, is_pinned);
    let stroke = if awaiting_confirm {
        egui::Stroke::new(1.5, crate::theme::warning_color(is_dark))
    } else {
        crate::theme::card_stroke(is_dark, is_pinned)
    };

    egui::Frame::new()
        .corner_radius(crate::theme::card_rounding())
        .fill(fill)
        .stroke(stroke)
        .inner_margin(egui::Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            ui.horizontal_top(|ui| {
                let action_reserve = 92.0;
                let text_width = (ui.available_width() - action_reserve).max(180.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(text_width, 0.0),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        let base_format = egui::TextFormat::simple(
                            egui::FontId::monospace(12.0),
                            crate::theme::text_primary(is_dark),
                        );
                        let job = super::search_highlight::build_highlighted_job(
                            &preview_text,
                            &state.search,
                            base_format,
                            is_dark,
                        );
                        ui.add(egui::Label::new(job).wrap());
                    },
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                    render_card_action_button(ui, state, is_dark, index, action);
                });
            });

            if occurrences > 1 || timestamp.is_some() || potentially_sensitive || needs_expansion {
                render_card_meta_row(ui, state, is_dark, index, needs_expansion);
            }

            if awaiting_confirm {
                render_inline_sensitive_confirm(ui, state, is_dark, index, action);
            }
        });
}

fn render_card_action_button(
    ui: &mut egui::Ui,
    state: &mut ShellHistoryImportState,
    is_dark: bool,
    index: usize,
    action: &mut Option<PickerAction>,
) {
    let is_pinned = state.pinned_indices.contains(&index);
    let awaiting_confirm = state.pending_sensitive_confirm == Some(index);
    let potentially_sensitive = state.commands[index].potentially_sensitive;

    if is_pinned {
        let success = crate::theme::success_color(is_dark);
        crate::theme::render_pill_tag(
            ui,
            icons::CHECK,
            crate::i18n::current().shell_history.pinned_badge.as_str(),
            success,
            success.gamma_multiply(if is_dark { 0.18 } else { 0.12 }),
            success.gamma_multiply(0.55),
        );
    } else if !awaiting_confirm {
        let accent = crate::theme::accent_color(is_dark);
        let (btn_text, btn_stroke, text_color) = if potentially_sensitive {
            let warn = crate::theme::warning_color(is_dark);
            (
                format!(
                    "{} {}",
                    icons::WARNING,
                    crate::i18n::current().shell_history.pin_button_warning
                ),
                egui::Stroke::new(1.0, warn),
                warn,
            )
        } else {
            (
                format!(
                    "{} {}",
                    icons::PUSH_PIN,
                    crate::i18n::current().shell_history.pin_button
                ),
                egui::Stroke::new(1.0, accent.gamma_multiply(0.65)),
                accent,
            )
        };
        let button = egui::Button::new(
            egui::RichText::new(btn_text)
                .size(11.5)
                .strong()
                .color(text_color),
        )
        .corner_radius(crate::theme::pill_rounding())
        .stroke(btn_stroke);
        if ui.add(button).clicked() {
            if potentially_sensitive {
                state.pending_sensitive_confirm = Some(index);
            } else {
                *action = Some(PickerAction::PinCommand(index));
            }
        }
    }
}

fn render_card_meta_row(
    ui: &mut egui::Ui,
    state: &mut ShellHistoryImportState,
    is_dark: bool,
    index: usize,
    needs_expansion: bool,
) {
    let item = &state.commands[index];
    let occurrences = item.occurrences;
    let timestamp = item.timestamp;
    let potentially_sensitive = item.potentially_sensitive;
    let is_expanded = state.expanded_indices.contains(&index);

    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if occurrences > 1 {
            render_meta_chip(ui, &format!("×{occurrences}"), is_dark);
        }
        if let Some(ts) = timestamp.and_then(format_short_timestamp) {
            render_meta_chip(ui, &ts, is_dark);
        }
        if potentially_sensitive {
            let warn = crate::theme::warning_color(is_dark);
            crate::theme::render_pill_tag(
                ui,
                icons::WARNING,
                &crate::i18n::current().shell_history.sensitive_badge,
                warn,
                warn.gamma_multiply(if is_dark { 0.18 } else { 0.12 }),
                warn.gamma_multiply(0.55),
            );
        }
        if needs_expansion {
            let sh = &crate::i18n::current().shell_history;
            let toggle_label = if is_expanded {
                &sh.collapse
            } else {
                &sh.show_full
            };
            if ui
                .add(
                    egui::Button::new(
                        egui::RichText::new(toggle_label)
                            .size(10.5)
                            .color(crate::theme::accent_color(is_dark)),
                    )
                    .frame(false),
                )
                .clicked()
            {
                if is_expanded {
                    state.expanded_indices.remove(&index);
                } else {
                    state.expanded_indices.insert(index);
                }
            }
        }
    });
}

fn render_inline_sensitive_confirm(
    ui: &mut egui::Ui,
    state: &mut ShellHistoryImportState,
    is_dark: bool,
    index: usize,
    action: &mut Option<PickerAction>,
) {
    ui.add_space(8.0);
    let warn = crate::theme::warning_color(is_dark);
    egui::Frame::new()
        .corner_radius(crate::theme::button_rounding())
        .fill(warn.gamma_multiply(if is_dark { 0.14 } else { 0.10 }))
        .stroke(egui::Stroke::new(1.0, warn.gamma_multiply(0.5)))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let sh = &crate::i18n::current().shell_history;
                ui.label(
                    egui::RichText::new(&sh.sensitive_prompt)
                        .size(11.0)
                        .color(crate::theme::text_primary(is_dark)),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(&sh.confirm_pin)
                                    .size(11.0)
                                    .strong()
                                    .color(egui::Color32::WHITE),
                            )
                            .fill(warn)
                            .corner_radius(crate::theme::pill_rounding()),
                        )
                        .clicked()
                    {
                        *action = Some(PickerAction::PinCommand(index));
                    }
                    if ui.small_button(&sh.cancel).clicked() {
                        state.pending_sensitive_confirm = None;
                    }
                });
            });
        });
}

fn render_meta_chip(ui: &mut egui::Ui, label: &str, is_dark: bool) {
    let bg = if is_dark {
        egui::Color32::from_white_alpha(12)
    } else {
        egui::Color32::from_black_alpha(10)
    };
    egui::Frame::new()
        .corner_radius(crate::theme::pill_rounding())
        .fill(bg)
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(label)
                    .size(10.0)
                    .color(crate::theme::text_secondary(is_dark)),
            );
        });
}

fn render_footer_panel(
    ui: &mut egui::Ui,
    state: &ShellHistoryImportState,
    is_dark: bool,
    action: &mut Option<PickerAction>,
) {
    egui::Panel::bottom("shell_history_footer")
        .frame(
            egui::Frame::new()
                .fill(crate::theme::panel_background(is_dark))
                .stroke(egui::Stroke::new(
                    1.0,
                    crate::theme::bottom_panel_stroke(is_dark),
                ))
                .inner_margin(egui::Margin::symmetric(16, 10)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let sh = &crate::i18n::current().shell_history;
                let status = if state.session_pinned_count > 0 {
                    let template = crate::i18n::plural(
                        state.session_pinned_count,
                        &sh.footer_pinned_one,
                        &sh.footer_pinned_other,
                    );
                    format!(
                        "{} {}",
                        icons::PUSH_PIN,
                        crate::i18n::fmt1(template, state.session_pinned_count)
                    )
                } else {
                    sh.footer_idle.clone()
                };
                ui.label(
                    egui::RichText::new(status)
                        .size(11.0)
                        .color(crate::theme::text_secondary(is_dark)),
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let done_label = if state.session_pinned_count > 0 {
                        &sh.done
                    } else {
                        &sh.close
                    };
                    let accent = crate::theme::accent_color(is_dark);
                    let button = if state.session_pinned_count > 0 {
                        egui::Button::new(
                            egui::RichText::new(done_label)
                                .strong()
                                .color(egui::Color32::WHITE),
                        )
                        .fill(accent)
                        .corner_radius(crate::theme::button_rounding())
                        .min_size(egui::vec2(72.0, 28.0))
                    } else {
                        egui::Button::new(done_label)
                            .corner_radius(crate::theme::button_rounding())
                            .min_size(egui::vec2(72.0, 28.0))
                    };
                    if ui.add(button).clicked() {
                        *action = Some(PickerAction::Close);
                    }
                });
            });
        });
}

fn build_command_preview(command: &str, search_query: &str, expanded: bool) -> (String, bool) {
    let mut lines = command.lines();
    let mut preview = String::new();
    let mut truncated = false;
    for line_idx in 0..3 {
        let Some(line) = lines.next() else {
            break;
        };
        if line_idx > 0 {
            preview.push('\n');
        }
        let end = line
            .char_indices()
            .nth(180)
            .map_or(line.len(), |(offset, _)| offset);
        if end < line.len() {
            truncated = true;
            preview.push_str(&line[..end]);
            preview.push('…');
        } else {
            preview.push_str(line);
        }
    }
    if lines.next().is_some() {
        truncated = true;
        preview.push_str("\n…");
    }
    if expanded {
        return (command.to_string(), truncated);
    }
    if truncated && !search_query.trim().is_empty() {
        let shifted = if command.contains('\n') {
            super::search_highlight::build_code_preview_for_search_with_invisibles(
                command,
                search_query,
                3,
                false,
            )
        } else {
            super::search_highlight::format_preview_for_search(command, search_query, 180)
        };
        return (shifted, true);
    }
    (preview, truncated)
}

fn format_short_timestamp(timestamp: i64) -> Option<String> {
    let timestamp = jiff::Timestamp::from_second(timestamp).ok()?;
    let local = timestamp.to_zoned_datetime(jiff::tz::TimeZone::system());
    Some(local.strftime("%b %d, %Y").to_string())
}

fn source_compact_label(source: &HistorySource) -> String {
    let file_name = source
        .path
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or_else(|| {
            crate::i18n::current()
                .shell_history
                .default_file_name
                .as_str()
        });
    let size_kib = source.size_bytes / 1024;
    format!(
        "{} · {file_name} ({size_kib} KiB)",
        source.format.display_name()
    )
}

fn short_path_label(path: &std::path::Path, format: HistoryFormat) -> String {
    let file_name = path
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or_else(|| {
            crate::i18n::current()
                .shell_history
                .default_custom_name
                .as_str()
        });
    format!("{} · {file_name}", format.display_name())
}

fn matches_all_terms(haystack: &str, terms: &[String]) -> bool {
    terms.iter().all(|term| {
        !super::search_highlight::find_case_insensitive_ranges(haystack, term).is_empty()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_command(text: &str, occurrences: usize) -> HistoryCommand {
        HistoryCommand {
            command: zeroize::Zeroizing::new(text.to_string()),
            timestamp: None,
            occurrences,
            source_order: 0,
            potentially_sensitive: false,
        }
    }

    #[test]
    fn filter_cache_respects_command_filter_and_search() {
        let mut state = ShellHistoryImportState {
            commands: vec![
                sample_command("ls", 5),
                sample_command("docker compose up -d --build", 2),
                sample_command("printf 'a'\nprintf 'b'", 1),
            ],
            filter: CommandFilter::Useful,
            filter_dirty: true,
            ..ShellHistoryImportState::default()
        };
        state.filter_counts = compute_filter_counts(&state.commands);
        assert_eq!(state.filter_counts, [2, 3, 2, 1]);

        ensure_filtered_cache(&mut state);
        assert_eq!(state.cached_matches, vec![1, 2]);

        state.search = "docker".to_string();
        state.filter_dirty = true;
        ensure_filtered_cache(&mut state);
        assert_eq!(state.cached_matches, vec![1]);

        state.filter = CommandFilter::All;
        state.search = "LS".to_string();
        state.filter_dirty = true;
        ensure_filtered_cache(&mut state);
        assert_eq!(state.cached_matches, vec![0]);

        // Multi-term AND and quoted phrase matching
        state.search = "docker \"up -d\"".to_string();
        state.filter_dirty = true;
        ensure_filtered_cache(&mut state);
        assert_eq!(state.cached_matches, vec![1]);

        state.search = "docker missing".to_string();
        state.filter_dirty = true;
        ensure_filtered_cache(&mut state);
        assert_eq!(state.cached_matches.len(), 0);
    }

    #[test]
    fn build_command_preview_truncates_multiline_and_expands_on_request() {
        let cmd = "line 1\nline 2\nline 3\nline 4";
        let (collapsed, needs_expansion) = build_command_preview(cmd, "", false);
        assert!(needs_expansion);
        assert!(collapsed.ends_with("\n…"));

        let (shifted, still_truncated) = build_command_preview(cmd, "line 4", false);
        assert!(still_truncated);
        assert!(shifted.contains("line 4"));

        let (expanded, still_expandable) = build_command_preview(cmd, "", true);
        assert!(still_expandable);
        assert_eq!(expanded, cmd);
    }
}
