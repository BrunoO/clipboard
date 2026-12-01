use super::ClipboardApp;
use crate::icons;
use crate::shell_history::{
    parse_history_file, HistoryCommand, HistoryFormat, HistorySource, MAX_IMPORT_COMMANDS,
    PREVIEW_PAGE_SIZE,
};
use eframe::egui;
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "The importer has distinct source, review, confirmation, and disclosure state."
)]
pub(crate) struct ShellHistoryImportState {
    pub(crate) open: bool,
    sources: Vec<HistorySource>,
    selected_source: Option<usize>,
    custom_path: Option<PathBuf>,
    format: HistoryFormat,
    commands: Vec<HistoryCommand>,
    selected_commands: HashSet<usize>,
    search: String,
    page: usize,
    preview_loaded: bool,
    skipped_invalid_encoding: usize,
    show_parser_options: bool,
    confirm_source_change: bool,
    confirm_import: bool,
    confirm_sensitive: bool,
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
            .field(
                "selected_commands",
                &format_args!("[{} selections]", self.selected_commands.len()),
            )
            .field("search", &"[redacted]")
            .field("page", &self.page)
            .field("preview_loaded", &self.preview_loaded)
            .field("skipped_invalid_encoding", &self.skipped_invalid_encoding)
            .field("show_parser_options", &self.show_parser_options)
            .field("confirm_source_change", &self.confirm_source_change)
            .field("confirm_import", &self.confirm_import)
            .field("confirm_sensitive", &self.confirm_sensitive)
            .field("error", &self.error)
            .finish()
    }
}

enum ImportAction {
    Browse,
    Preview,
    ChangeSource,
    ConfirmSourceChange,
    CancelSourceChange,
    ReviewImport,
    ConfirmImport,
    BackToSelection,
    Cancel,
}

impl ClipboardApp {
    pub(super) fn open_shell_history_import(&mut self) {
        if !crate::platform::shell_history_import_supported() {
            return;
        }

        let mut state = ShellHistoryImportState {
            open: true,
            sources: crate::platform::shell_history_sources(),
            ..ShellHistoryImportState::default()
        };
        if let Some(source) = state.sources.first() {
            state.format = source.format;
            state.selected_source = Some(0);
        }
        self.dialogs.shell_history_import = state;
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
            .with_title("Import Shell History")
            .with_titlebar_shown(true)
            .with_title_shown(true)
            .with_inner_size([740.0, 600.0])
            .with_min_inner_size([560.0, 420.0])
            .with_resizable(true);
        if let Some(rect) = root_rect {
            viewport_builder =
                viewport_builder.with_position(rect.center() - egui::vec2(370.0, 300.0));
        }

        let mut action = None;
        let mut close_requested = false;
        let mut escape_pressed = false;
        let mut enter_pressed = false;
        let mut search_has_focus = false;
        {
            let state = &mut self.dialogs.shell_history_import;
            ctx.show_viewport_immediate(viewport_id, viewport_builder, |ui, viewport_class| {
                close_requested = ui.input(|input| input.viewport().close_requested());
                if close_requested {
                    return;
                }
                escape_pressed = ui.input(|input| input.key_pressed(egui::Key::Escape));
                enter_pressed = ui.input(|input| input.key_pressed(egui::Key::Enter));

                ui.painter().rect_filled(
                    ui.max_rect(),
                    0.0,
                    crate::theme::panel_background(is_dark),
                );

                egui::Frame::new()
                    .inner_margin(egui::Margin::same(16))
                    .show(ui, |ui| {
                        ui.set_min_size(ui.available_size());
                        if viewport_class == egui::ViewportClass::EmbeddedWindow {
                            ui.label(
                                egui::RichText::new(
                                    "This platform embeds auxiliary windows inside the app.",
                                )
                                .small()
                                .color(crate::theme::text_secondary(is_dark)),
                            );
                        }

                        if state.preview_loaded {
                            search_has_focus =
                                render_command_preview(ui, state, is_dark, &mut action);
                        } else {
                            render_source_picker(ui, state, is_dark, &mut action);
                        }
                    });
            });
        }

        if close_requested {
            self.close_shell_history_import(ctx, viewport_id);
            return;
        }

        if action.is_none() {
            action = resolve_keyboard_action(
                &self.dialogs.shell_history_import,
                escape_pressed,
                enter_pressed,
                search_has_focus,
            );
        }

        self.handle_shell_history_import_action(action.as_ref(), ctx, viewport_id);
    }

    fn handle_shell_history_import_action(
        &mut self,
        action: Option<&ImportAction>,
        ctx: &egui::Context,
        viewport_id: egui::ViewportId,
    ) {
        match action {
            Some(ImportAction::Browse) => self.browse_shell_history_file(),
            Some(ImportAction::Preview) => self.preview_shell_history_file(),
            Some(ImportAction::ChangeSource) => {
                let state = &mut self.dialogs.shell_history_import;
                if state.selected_commands.is_empty() {
                    reset_preview_for_source_change(state);
                } else {
                    state.confirm_source_change = true;
                }
            }
            Some(ImportAction::ConfirmSourceChange) => {
                reset_preview_for_source_change(&mut self.dialogs.shell_history_import);
            }
            Some(ImportAction::CancelSourceChange) => {
                self.dialogs.shell_history_import.confirm_source_change = false;
            }
            Some(ImportAction::ReviewImport) => {
                self.dialogs.shell_history_import.confirm_import = true;
            }
            Some(ImportAction::ConfirmImport) => {
                self.import_selected_shell_commands(ctx, viewport_id);
            }
            Some(ImportAction::BackToSelection) => {
                self.dialogs.shell_history_import.confirm_import = false;
                self.dialogs.shell_history_import.confirm_source_change = false;
                self.dialogs.shell_history_import.confirm_sensitive = false;
            }
            Some(ImportAction::Cancel) => self.close_shell_history_import(ctx, viewport_id),
            None => {}
        }
    }

    fn close_shell_history_import(&mut self, ctx: &egui::Context, viewport_id: egui::ViewportId) {
        ctx.send_viewport_cmd_to(viewport_id, egui::ViewportCommand::Close);
        self.dialogs.shell_history_import = ShellHistoryImportState::default();
    }

    fn import_selected_shell_commands(
        &mut self,
        ctx: &egui::Context,
        viewport_id: egui::ViewportId,
    ) {
        let selected_commands: Vec<zeroize::Zeroizing<String>> = {
            let state = &self.dialogs.shell_history_import;
            state
                .commands
                .iter()
                .enumerate()
                .filter(|(index, _)| state.selected_commands.contains(index))
                .map(|(_, item)| zeroize::Zeroizing::new(item.command.to_string()))
                .collect()
        };
        let sensitive_count = {
            let state = &self.dialogs.shell_history_import;
            state
                .commands
                .iter()
                .enumerate()
                .filter(|(index, item)| {
                    state.selected_commands.contains(index) && item.potentially_sensitive
                })
                .count()
        };

        if selected_commands.is_empty() {
            return;
        }
        if sensitive_count > 0 && !self.dialogs.shell_history_import.confirm_sensitive {
            return;
        }

        let command_refs: Vec<&str> = selected_commands
            .iter()
            .map(|command| command.as_str())
            .collect();
        match self.db.import_pinned_commands(&command_refs) {
            Ok(summary) => {
                self.refresh_items();
                self.close_shell_history_import(ctx, viewport_id);
                let total = summary.added + summary.promoted + summary.already_pinned;
                self.show_toast(&format!(
                    "{} Imported {total} selected commands: {} added, {} pinned, {} already pinned.",
                    icons::CHECK,
                    summary.added,
                    summary.promoted,
                    summary.already_pinned
                ));
            }
            Err(error) => {
                self.report_db_write_failure("import shell history", &error);
            }
        }
    }

    fn browse_shell_history_file(&mut self) {
        let path = rfd::FileDialog::new()
            .set_title("Select Bash or Zsh history file")
            .pick_file();
        self.window_state.last_show_instant = Some(Instant::now());
        let Some(path) = path else {
            return;
        };

        let state = &mut self.dialogs.shell_history_import;
        state.custom_path = Some(path.clone());
        state.selected_source = None;
        state.format = HistoryFormat::inferred_from_path(&path);
        state.preview_loaded = false;
        state.skipped_invalid_encoding = 0;
        state.show_parser_options = false;
        state.confirm_source_change = false;
        state.confirm_import = false;
        state.commands.clear();
        state.selected_commands.clear();
        state.search.clear();
        state.page = 0;
        state.confirm_sensitive = false;
        state.error = None;
    }

    fn preview_shell_history_file(&mut self) {
        let selected = {
            let state = &self.dialogs.shell_history_import;
            selected_source(state).map(|(path, format)| (path.to_path_buf(), format))
        };
        let Some((path, format)) = selected else {
            self.dialogs.shell_history_import.error =
                Some("Choose a detected source or browse to a history file.".to_string());
            return;
        };

        match parse_history_file(&path, format) {
            Ok(commands) => {
                let state = &mut self.dialogs.shell_history_import;
                state.commands = commands.commands;
                state.skipped_invalid_encoding = commands.skipped_invalid_encoding;
                state.selected_commands.clear();
                state.search.clear();
                state.page = 0;
                state.preview_loaded = true;
                state.confirm_source_change = false;
                state.confirm_import = false;
                state.confirm_sensitive = false;
                state.error = None;
            }
            Err(error) => {
                self.dialogs.shell_history_import.error = Some(error.to_string());
            }
        }
    }
}

fn selected_source(state: &ShellHistoryImportState) -> Option<(&std::path::Path, HistoryFormat)> {
    if let Some(path) = state.custom_path.as_deref() {
        return Some((path, state.format));
    }
    let source = state.sources.get(state.selected_source?)?;
    Some((&source.path, source.format))
}

fn resolve_keyboard_action(
    state: &ShellHistoryImportState,
    escape_pressed: bool,
    enter_pressed: bool,
    search_has_focus: bool,
) -> Option<ImportAction> {
    if escape_pressed {
        return Some(if state.confirm_source_change {
            ImportAction::CancelSourceChange
        } else if state.confirm_import {
            ImportAction::BackToSelection
        } else {
            ImportAction::Cancel
        });
    }

    if !enter_pressed || search_has_focus {
        return None;
    }
    if state.confirm_source_change {
        return Some(ImportAction::ConfirmSourceChange);
    }
    if state.confirm_import {
        return (selected_sensitive_count(state) == 0 || state.confirm_sensitive)
            .then_some(ImportAction::ConfirmImport);
    }
    if state.preview_loaded && !state.selected_commands.is_empty() {
        return Some(ImportAction::ReviewImport);
    }
    None
}

fn reset_preview_for_source_change(state: &mut ShellHistoryImportState) {
    state.preview_loaded = false;
    state.commands.clear();
    state.selected_commands.clear();
    state.search.clear();
    state.page = 0;
    state.skipped_invalid_encoding = 0;
    state.show_parser_options = false;
    state.confirm_source_change = false;
    state.confirm_import = false;
    state.confirm_sensitive = false;
    state.error = None;
}

fn render_source_picker(
    ui: &mut egui::Ui,
    state: &mut ShellHistoryImportState,
    is_dark: bool,
    action: &mut Option<ImportAction>,
) {
    ui.label(
        egui::RichText::new(
            "Choose a history file to review. Only commands you select will be saved.",
        )
        .color(crate::theme::text_secondary(is_dark)),
    );
    ui.add_space(10.0);

    if state.sources.is_empty() {
        ui.label(
            egui::RichText::new(
                "No common Bash or Zsh history files were detected. You can browse to a custom file.",
            )
            .color(crate::theme::text_secondary(is_dark)),
        );
    } else {
        let selected_text = state
            .selected_source
            .and_then(|index| state.sources.get(index))
            .map_or_else(
                || "Select a detected history file".to_string(),
                source_label,
            );
        egui::ComboBox::from_id_salt("shell_history_source")
            .selected_text(selected_text)
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for (index, source) in state.sources.iter().enumerate() {
                    if ui
                        .selectable_label(
                            state.selected_source == Some(index) && state.custom_path.is_none(),
                            source_label(source),
                        )
                        .clicked()
                    {
                        state.selected_source = Some(index);
                        state.custom_path = None;
                        state.format = source.format;
                        state.show_parser_options = false;
                        state.error = None;
                    }
                }
            });
    }

    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui.button("Browse file…").clicked() {
            *action = Some(ImportAction::Browse);
        }
        if state.show_parser_options {
            ui.label("Parser");
            egui::ComboBox::from_id_salt("shell_history_format")
                .selected_text(state.format.display_name())
                .show_ui(ui, |ui| {
                    for format in [HistoryFormat::Zsh, HistoryFormat::Bash] {
                        ui.selectable_value(&mut state.format, format, format.display_name());
                    }
                });
            if ui.small_button("Done").clicked() {
                state.show_parser_options = false;
            }
        } else {
            let parser_label = if state.custom_path.is_some() {
                "Suggested format"
            } else {
                "Detected format"
            };
            ui.label(format!("{parser_label}: {}", state.format.display_name()));
            if ui.small_button("Change…").clicked() {
                state.show_parser_options = true;
            }
        }
    });

    if let Some(path) = state.custom_path.as_deref() {
        ui.add_space(4.0);
        let path_label = path.display().to_string();
        ui.add(
            egui::Label::new(
                egui::RichText::new(path_label.as_str())
                    .color(crate::theme::text_secondary(is_dark)),
            )
            .truncate(),
        )
        .on_hover_text(path_label);
    }
    render_error(ui, state.error.as_deref(), is_dark);
    ui.add_space(12.0);
    let has_source = selected_source(state).is_some();
    ui.horizontal(|ui| {
        if ui.button("Cancel").clicked() {
            *action = Some(ImportAction::Cancel);
        }
        ui.add_enabled_ui(has_source, |ui| {
            if ui.button("Review commands").clicked() {
                *action = Some(ImportAction::Preview);
            }
        });
    });
}

fn render_command_preview(
    ui: &mut egui::Ui,
    state: &mut ShellHistoryImportState,
    is_dark: bool,
    action: &mut Option<ImportAction>,
) -> bool {
    render_preview_source_header(ui, state, is_dark, action);
    if state.confirm_source_change {
        render_source_change_confirmation(ui, state, action);
        return false;
    }
    if state.confirm_import {
        render_import_confirmation(ui, state, is_dark, action);
        return false;
    }

    let valid_history_entries: usize = state
        .commands
        .iter()
        .map(|command| command.occurrences)
        .sum();
    ui.label(
        egui::RichText::new(format!(
            "{} unique commands · {valid_history_entries} valid history entries",
            state.commands.len()
        ))
        .strong()
        .color(crate::theme::text_primary(is_dark)),
    );
    ui.add_space(4.0);
    if state.skipped_invalid_encoding > 0 {
        let entry_word = if state.skipped_invalid_encoding == 1 {
            "entry"
        } else {
            "entries"
        };
        ui.colored_label(
            crate::theme::warning_color(is_dark),
            egui::RichText::new(format!(
                "{} {} {entry_word} skipped: invalid text encoding.",
                icons::WARNING,
                state.skipped_invalid_encoding
            ))
            .strong(),
        );
        ui.indent("invalid_encoding_details", |ui| {
            ui.label(
                egui::RichText::new("These entries were left unchanged and were not imported.")
                    .color(crate::theme::text_secondary(is_dark)),
            );
        });
    }
    ui.add_space(6.0);
    let search_has_focus = render_preview_search(ui, state, is_dark);
    let (matching_indices, visible_indices, page_count) = preview_page_indices(state);
    render_preview_selection_controls(ui, state, &matching_indices, &visible_indices, page_count);
    render_preview_command_rows(ui, state, is_dark, &visible_indices);
    render_preview_import_controls(ui, state, is_dark, action);
    search_has_focus
}

fn render_source_change_confirmation(
    ui: &mut egui::Ui,
    state: &ShellHistoryImportState,
    action: &mut Option<ImportAction>,
) {
    let selected_count = state.selected_commands.len();
    let command_label = if selected_count == 1 {
        "selected command"
    } else {
        "selected commands"
    };

    ui.add_space(12.0);
    ui.heading("Change history source?");
    ui.add_space(6.0);
    ui.label(format!(
        "Changing the source will discard {selected_count} {command_label} and your current search."
    ));
    ui.label("The original history file will not be changed.");
    ui.add_space(14.0);
    ui.horizontal(|ui| {
        if ui.button("Keep reviewing").clicked() {
            *action = Some(ImportAction::CancelSourceChange);
        }
        if ui.button("Discard selection & change source…").clicked() {
            *action = Some(ImportAction::ConfirmSourceChange);
        }
    });
}

fn render_preview_source_header(
    ui: &mut egui::Ui,
    state: &ShellHistoryImportState,
    is_dark: bool,
    action: &mut Option<ImportAction>,
) {
    let (source_title, path_label) = selected_source(state).map_or_else(
        || {
            (
                "Shell history".to_string(),
                "Select a history source to continue.".to_string(),
            )
        },
        |(path, format)| {
            (
                format!("{} history", format.display_name()),
                path.display().to_string(),
            )
        },
    );
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.heading(source_title);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(path_label.as_str())
                        .color(crate::theme::text_secondary(is_dark)),
                )
                .truncate(),
            )
            .on_hover_text(path_label);
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if !state.confirm_import
                && !state.confirm_source_change
                && ui.button("Change source…").clicked()
            {
                *action = Some(ImportAction::ChangeSource);
            }
        });
    });
    ui.add_space(6.0);
    ui.separator();
}

fn render_preview_search(
    ui: &mut egui::Ui,
    state: &mut ShellHistoryImportState,
    is_dark: bool,
) -> bool {
    let focus_requested =
        ui.input(|input| input.modifiers.command && input.key_pressed(egui::Key::F));
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("Search commands")
                .strong()
                .color(crate::theme::text_primary(is_dark)),
        );
        let field_width = (ui.available_width() - ui.spacing().item_spacing.x).max(180.0);
        let modifier_name = crate::platform::PRIMARY_MODIFIER_NAME;
        let response = ui.add_sized(
            [field_width, 28.0],
            egui::TextEdit::singleline(&mut state.search)
                .hint_text(format!("Filter commands… ({modifier_name}+F)")),
        );
        if focus_requested {
            response.request_focus();
        }
        if response.changed() {
            state.page = 0;
        }
        response.has_focus()
    })
    .inner
}

fn preview_page_indices(state: &mut ShellHistoryImportState) -> (Vec<usize>, Vec<usize>, usize) {
    let matching_indices: Vec<usize> = state
        .commands
        .iter()
        .enumerate()
        .filter_map(|(index, item)| {
            contains_ascii_case_insensitive(item.command.as_str(), &state.search).then_some(index)
        })
        .collect();
    let page_count = matching_indices.len().div_ceil(PREVIEW_PAGE_SIZE);
    state.page = state.page.min(page_count.saturating_sub(1));
    let first = state.page * PREVIEW_PAGE_SIZE;
    let visible_indices = matching_indices
        .iter()
        .skip(first)
        .take(PREVIEW_PAGE_SIZE)
        .copied()
        .collect();
    (matching_indices, visible_indices, page_count)
}

fn render_preview_selection_controls(
    ui: &mut egui::Ui,
    state: &mut ShellHistoryImportState,
    matching_indices: &[usize],
    visible_indices: &[usize],
    page_count: usize,
) {
    ui.horizontal(|ui| {
        ui.menu_button("Select…", |ui| {
            if ui.button("50 newest matching results").clicked() {
                state.confirm_sensitive = false;
                for &index in matching_indices.iter().take(50) {
                    if state.selected_commands.len() < MAX_IMPORT_COMMANDS {
                        state.selected_commands.insert(index);
                    }
                }
                ui.close();
            }
            if ui
                .button(format!("This page ({})", visible_indices.len()))
                .clicked()
            {
                state.confirm_sensitive = false;
                for index in visible_indices {
                    if state.selected_commands.len() < MAX_IMPORT_COMMANDS {
                        state.selected_commands.insert(*index);
                    }
                }
                ui.close();
            }
            if !state.selected_commands.is_empty() {
                ui.separator();
                if ui.button("Clear selection").clicked() {
                    state.selected_commands.clear();
                    state.confirm_sensitive = false;
                    ui.close();
                }
            }
        });
        ui.label(format!(
            "{} selected · {} matches · {} max",
            state.selected_commands.len(),
            matching_indices.len(),
            MAX_IMPORT_COMMANDS
        ));
        render_preview_pagination(ui, state, page_count);
    });
}

fn render_preview_pagination(
    ui: &mut egui::Ui,
    state: &mut ShellHistoryImportState,
    page_count: usize,
) {
    if page_count <= 1 {
        return;
    }
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if ui.button("Next").clicked() && state.page + 1 < page_count {
            state.page += 1;
        }
        ui.label(format!("{}/{}", state.page + 1, page_count));
        if ui.button("Previous").clicked() && state.page > 0 {
            state.page -= 1;
        }
    });
}

fn render_preview_command_rows(
    ui: &mut egui::Ui,
    state: &mut ShellHistoryImportState,
    is_dark: bool,
    visible_indices: &[usize],
) {
    if visible_indices.is_empty() {
        let message = if state.commands.is_empty() {
            "No commands were found in this history file."
        } else {
            "No commands match the search."
        };
        ui.label(egui::RichText::new(message).color(crate::theme::text_secondary(is_dark)));
        return;
    }

    let has_sensitive_selection = state
        .selected_commands
        .iter()
        .any(|&index| state.commands[index].potentially_sensitive);
    let footer_space = if has_sensitive_selection { 96.0 } else { 58.0 };
    let scroll_height = (ui.available_height() - footer_space).max(120.0);

    egui::ScrollArea::vertical()
        .max_height(scroll_height)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for &index in visible_indices {
                render_preview_command_row(ui, state, is_dark, index);
            }
        });
}

fn render_preview_command_row(
    ui: &mut egui::Ui,
    state: &mut ShellHistoryImportState,
    is_dark: bool,
    index: usize,
) {
    let item = &state.commands[index];
    let mut command_lines = item.command.lines();
    let first_line = command_lines.next().unwrap_or_default();
    let second_line = command_lines.next();
    let third_line = command_lines.next();
    let has_more_lines = command_lines.next().is_some();
    let (first_preview, first_truncated) = preview_line(first_line);
    let (second_preview, second_truncated) = second_line.map_or(("", false), preview_line);
    let (third_preview, third_truncated) = third_line.map_or(("", false), preview_line);
    let needs_expansion = has_more_lines || first_truncated || second_truncated || third_truncated;

    ui.vertical(|ui| {
        let mut selected = state.selected_commands.contains(&index);
        if ui
            .add(egui::Checkbox::new(
                &mut selected,
                egui::RichText::new(first_preview).monospace(),
            ))
            .changed()
        {
            if selected && state.selected_commands.len() < MAX_IMPORT_COMMANDS {
                state.selected_commands.insert(index);
            } else {
                state.selected_commands.remove(&index);
            }
            state.confirm_sensitive = false;
        }

        for line in [second_preview, third_preview] {
            if !line.is_empty() {
                ui.horizontal(|ui| {
                    ui.add_space(26.0);
                    ui.add(egui::Label::new(egui::RichText::new(line).monospace()).wrap());
                });
            }
        }

        if item.occurrences > 1 || item.timestamp.is_some() || item.potentially_sensitive {
            ui.horizontal(|ui| {
                ui.add_space(26.0);
                if item.occurrences > 1 {
                    ui.label(
                        egui::RichText::new(format!("{} history entries", item.occurrences))
                            .size(13.0)
                            .color(crate::theme::text_secondary(is_dark)),
                    );
                }
                if let Some(timestamp) = item.timestamp {
                    if let Some(formatted) = format_history_timestamp(timestamp) {
                        ui.label(
                            egui::RichText::new(format!("Last seen {formatted}"))
                                .size(13.0)
                                .color(crate::theme::text_secondary(is_dark)),
                        );
                    }
                }
                if item.potentially_sensitive {
                    ui.colored_label(
                        crate::theme::warning_color(is_dark),
                        format!("{} Review sensitive", icons::WARNING),
                    );
                }
            });
        }

        if needs_expansion {
            ui.push_id(("shell_history_command_details", index), |ui| {
                egui::CollapsingHeader::new("Show full command")
                    .id_salt(index)
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(item.command.as_str()).monospace(),
                            )
                            .wrap(),
                        );
                    });
            });
        }
    });
    ui.add_space(6.0);
    ui.separator();
    ui.add_space(4.0);
}

fn preview_line(line: &str) -> (&str, bool) {
    let end = line
        .char_indices()
        .nth(180)
        .map_or(line.len(), |(offset, _)| offset);
    (&line[..end], end < line.len())
}

fn format_history_timestamp(timestamp: i64) -> Option<String> {
    let timestamp = jiff::Timestamp::from_second(timestamp).ok()?;
    let local = timestamp.to_zoned_datetime(jiff::tz::TimeZone::system());
    Some(local.strftime("%Y-%m-%d %H:%M").to_string())
}

fn render_preview_import_controls(
    ui: &mut egui::Ui,
    state: &ShellHistoryImportState,
    is_dark: bool,
    action: &mut Option<ImportAction>,
) {
    let selected_sensitive = state
        .selected_commands
        .iter()
        .filter(|&&index| state.commands[index].potentially_sensitive)
        .count();
    if selected_sensitive > 0 {
        ui.colored_label(
            crate::theme::warning_color(is_dark),
            format!(
                "{} {} selected command(s) may contain sensitive text; review before confirming.",
                icons::WARNING,
                selected_sensitive
            ),
        );
    }

    render_error(ui, state.error.as_deref(), is_dark);
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui.button("Cancel").clicked() {
            *action = Some(ImportAction::Cancel);
        }
        ui.add_enabled_ui(!state.selected_commands.is_empty(), |ui| {
            let review_button = egui::Button::new(
                egui::RichText::new(format!(
                    "Review import ({} selected)…",
                    state.selected_commands.len()
                ))
                .strong()
                .color(crate::theme::text_primary(is_dark)),
            )
            .min_size(egui::vec2(0.0, 32.0));
            if ui.add(review_button).clicked() {
                *action = Some(ImportAction::ReviewImport);
            }
        });
    });
}

fn render_import_confirmation(
    ui: &mut egui::Ui,
    state: &mut ShellHistoryImportState,
    is_dark: bool,
    action: &mut Option<ImportAction>,
) {
    let selected_sensitive = selected_sensitive_count(state);
    ui.add_space(12.0);
    ui.heading(format!(
        "{} Pin {} selected command(s)?",
        icons::PUSH_PIN,
        state.selected_commands.len()
    ));
    ui.add_space(6.0);
    ui.label(
        "They will be saved in your encrypted history and appear in Pinned. Pinned items survive automatic pruning and Clear All until you unpin or delete them.",
    );
    ui.add_space(6.0);
    ui.label(
        "Importing never runs commands. You can copy a command from history when you need it.",
    );

    if selected_sensitive > 0 {
        ui.add_space(10.0);
        ui.colored_label(
            crate::theme::warning_color(is_dark),
            format!(
                "{} {} selected command(s) may contain sensitive text.",
                icons::WARNING,
                selected_sensitive
            ),
        );
        ui.checkbox(
            &mut state.confirm_sensitive,
            "I reviewed these commands and still want to pin them.",
        );
    }

    render_error(ui, state.error.as_deref(), is_dark);
    ui.add_space(14.0);
    let can_confirm = selected_sensitive == 0 || state.confirm_sensitive;
    ui.horizontal(|ui| {
        if ui.button("Back to selection").clicked() {
            *action = Some(ImportAction::BackToSelection);
        }
        ui.add_enabled_ui(can_confirm, |ui| {
            if ui
                .button(format!(
                    "{} Confirm & Pin {}",
                    icons::PUSH_PIN,
                    state.selected_commands.len()
                ))
                .clicked()
            {
                *action = Some(ImportAction::ConfirmImport);
            }
        });
    });
}

fn selected_sensitive_count(state: &ShellHistoryImportState) -> usize {
    state
        .selected_commands
        .iter()
        .filter(|&&index| state.commands[index].potentially_sensitive)
        .count()
}

fn source_label(source: &HistorySource) -> String {
    let size_kib = source.size_bytes / 1024;
    let tenths = source.size_bytes % 1024 * 10 / 1024;
    format!(
        "{} · {} · {size_kib}.{tenths} KiB",
        source.format.display_name(),
        source.path.display()
    )
}

fn contains_ascii_case_insensitive(haystack: &str, needle: &str) -> bool {
    needle.is_empty()
        || haystack
            .as_bytes()
            .windows(needle.len())
            .any(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
}

fn render_error(ui: &mut egui::Ui, error: Option<&str>, is_dark: bool) {
    if let Some(error) = error {
        ui.add_space(6.0);
        ui.colored_label(crate::theme::warning_color(is_dark), error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_preview_for_source_change_clears_review_state_but_keeps_source() {
        let mut state = ShellHistoryImportState {
            custom_path: Some(PathBuf::from("history.zsh")),
            format: HistoryFormat::Zsh,
            commands: vec![HistoryCommand {
                command: zeroize::Zeroizing::new("printf test".to_string()),
                timestamp: Some(1),
                occurrences: 2,
                source_order: 0,
                potentially_sensitive: false,
            }],
            selected_commands: HashSet::from([0]),
            search: "git".to_string(),
            page: 2,
            preview_loaded: true,
            skipped_invalid_encoding: 1,
            show_parser_options: true,
            confirm_source_change: true,
            confirm_import: true,
            confirm_sensitive: true,
            error: Some("previous parse error".to_string()),
            ..ShellHistoryImportState::default()
        };

        reset_preview_for_source_change(&mut state);

        assert_eq!(
            state.custom_path.as_deref(),
            Some(std::path::Path::new("history.zsh"))
        );
        assert_eq!(state.format, HistoryFormat::Zsh);
        assert!(!state.preview_loaded);
        assert!(state.commands.is_empty());
        assert!(state.selected_commands.is_empty());
        assert_eq!(state.search, "");
        assert_eq!(state.page, 0);
        assert_eq!(state.skipped_invalid_encoding, 0);
        assert!(!state.show_parser_options);
        assert!(!state.confirm_source_change);
        assert!(!state.confirm_import);
        assert!(!state.confirm_sensitive);
        assert!(state.error.is_none());
    }

    #[test]
    fn escape_returns_to_the_previous_import_step_before_closing() {
        let mut state = ShellHistoryImportState {
            confirm_source_change: true,
            ..ShellHistoryImportState::default()
        };
        assert!(matches!(
            resolve_keyboard_action(&state, true, false, false),
            Some(ImportAction::CancelSourceChange)
        ));

        state.confirm_source_change = false;
        state.confirm_import = true;
        assert!(matches!(
            resolve_keyboard_action(&state, true, false, false),
            Some(ImportAction::BackToSelection)
        ));

        state.confirm_import = false;
        assert!(matches!(
            resolve_keyboard_action(&state, true, false, false),
            Some(ImportAction::Cancel)
        ));
    }

    #[test]
    fn enter_reviews_selection_but_does_not_advance_while_search_has_focus() {
        let state = ShellHistoryImportState {
            preview_loaded: true,
            selected_commands: HashSet::from([0]),
            ..ShellHistoryImportState::default()
        };

        assert!(resolve_keyboard_action(&state, false, true, true).is_none());
        assert!(matches!(
            resolve_keyboard_action(&state, false, true, false),
            Some(ImportAction::ReviewImport)
        ));
    }
}
