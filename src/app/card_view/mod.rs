//! Individual clipboard item card rendering: headers, badges, overlays, and per-kind content.

use super::history_view::ItemAction;
use super::{ClipboardApp, ImageTextureCache};
use crate::db::{ClipboardItem, Database, ItemKind};
use crate::icons;
use eframe::egui;

#[derive(Clone, Copy)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "orthogonal per-frame card rendering flags"
)]
pub(super) struct ItemRenderState<'a> {
    pub(super) is_selected: bool,
    pub(super) shortcut_num: Option<usize>,
    pub(super) should_scroll: bool,
    pub(super) is_revealed: bool,
    pub(super) is_dark: bool,
    pub(super) pulse_remaining: Option<std::time::Duration>,
    pub(super) paste_next_enabled: bool,
    pub(super) is_next_marker: bool,
    pub(super) form_progress: Option<(usize, usize)>,
    pub(super) is_newest_item: bool,
    pub(super) is_minimal: bool,
    pub(super) allow_drag: bool,
    pub(super) stack_mode: super::StackMode,
    pub(super) now: jiff::civil::DateTime,
    /// Whether the source-app segment may be shown on cards (display toggle).
    pub(super) show_source_app: bool,
    /// This app's own source id, used to hide self-copies.
    pub(super) own_source_id: Option<&'a str>,
    /// Set when the latest OS clipboard copy matched this entry byte-for-byte (`repeat_count`).
    pub(super) duplicate_match: Option<u32>,
}

pub(super) struct CardRenderCtx<'a> {
    pub(super) db: &'a Database,
    pub(super) texture_cache: &'a mut ImageTextureCache,
    pub(super) code_meta_cache: &'a mut std::collections::HashMap<i64, super::CodeCardMeta>,
    pub(super) numeric_stats_cache:
        &'a mut std::collections::HashMap<i64, Option<crate::num_stats::NumericSummary>>,
    pub(super) qr_scan_results: &'a std::collections::HashMap<i64, super::QrScanStatus>,
    pub(super) image_decode_budget: &'a mut usize,
    pub(super) ctx: &'a egui::Context,
    pub(super) paste_next_badge: &'a str,
    pub(super) scripts: Option<&'a crate::script::ScriptRegistry>,
    pub(super) search_query: &'a str,
    pub(super) invisible_chars_mode: crate::settings::InvisibleCharsMode,
}

pub(super) struct ImageIndexBadge {
    pub(super) icon: &'static str,
    pub(super) label: String,
    pub(super) is_warning: bool,
    pub(super) is_ocr_snippet: bool,
}

/// Card header width threshold below which the `Copy` action button slims to
/// icon-only (`📋`) to preserve horizontal space for card metadata.
const COMPACT_COPY_BUTTON_MAX_WIDTH: f32 = 680.0;

mod color;
mod header;
mod media;
mod meta;
mod minimal;
#[cfg(test)]
mod tests;
mod text;

impl ClipboardApp {
    fn render_text_card_body(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        render_ctx: &mut CardRenderCtx<'_>,
        state: ItemRenderState<'_>,
    ) -> ItemAction {
        Self::render_text_content(
            ui,
            &item.content,
            render_ctx.search_query,
            state.is_dark,
            render_ctx.invisible_chars_mode,
        );
        Self::cached_numeric_stats(item, render_ctx.numeric_stats_cache)
            .map_or(ItemAction::None, |summary| {
                Self::render_card_numeric_stats_strip(ui, summary, state.is_dark)
            })
    }

    fn render_item_card_inner(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        render_ctx: &mut CardRenderCtx<'_>,
        state: ItemRenderState<'_>,
        show_action_bar: bool,
    ) -> (ItemAction, bool) {
        let code_meta = Self::cached_card_meta(item, render_ctx.code_meta_cache);
        if state.is_minimal {
            return (
                Self::render_minimal_card_row(ui, item, code_meta, render_ctx, state),
                false,
            );
        }

        let (mut action, kind_meta, is_menu_open) = Self::render_item_header_with_stack(
            ui,
            item,
            render_ctx.paste_next_badge,
            render_ctx.scripts,
            code_meta,
            render_ctx.search_query,
            state,
            show_action_bar,
        );

        ui.add_space(4.0);

        let invisible_mode = render_ctx.invisible_chars_mode;
        let content_action = match item.kind {
            ItemKind::Text => Self::render_text_card_body(ui, item, render_ctx, state),
            ItemKind::Url => Self::render_url_content(
                ui,
                &item.content,
                render_ctx.search_query,
                state.is_dark,
                invisible_mode,
            ),
            ItemKind::Code => Self::render_code_content(
                ui,
                item,
                code_meta,
                render_ctx.search_query,
                state.is_dark,
                invisible_mode,
            ),
            ItemKind::Color => {
                Self::render_color_content(ui, item, render_ctx.search_query, state.is_dark)
            }
            ItemKind::Secret => {
                Self::render_secret_content(
                    ui,
                    &item.content,
                    state.is_revealed,
                    state.is_dark,
                    invisible_mode,
                );
                ItemAction::None
            }
            ItemKind::Image => Self::render_image_content(ui, item, render_ctx, state),
            ItemKind::Files => {
                Self::render_files_content(ui, item, render_ctx.search_query, state.is_dark, false);
                ItemAction::None
            }
        };
        if !matches!(content_action, ItemAction::None) {
            action = content_action;
        }

        if matches!(item.kind, ItemKind::Text | ItemKind::Code) {
            let embedded = item.embedded_colors();
            if !embedded.is_empty() {
                ui.add_space(4.0);
                let color_action = Self::render_embedded_colors(ui, embedded, state.is_dark);
                if !matches!(color_action, ItemAction::None) {
                    action = color_action;
                }
            }
        }

        if let Some(notes) = item.notes.as_deref() {
            ui.add_space(4.0);
            Self::render_highlighted_label(
                ui,
                notes,
                render_ctx.search_query,
                egui::FontId::proportional(11.0),
                crate::theme::text_secondary(state.is_dark),
                None,
                state.is_dark,
                egui::TextWrapMode::Wrap,
            );
        }

        ui.add_space(4.0);
        Self::render_item_footer_meta(
            ui,
            item,
            code_meta,
            kind_meta.as_deref(),
            render_ctx.search_query,
            state,
        );

        (action, is_menu_open)
    }

    fn render_paste_next_menu_items(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        state: ItemRenderState<'_>,
    ) -> ItemAction {
        if !state.paste_next_enabled || item.kind == ItemKind::Files {
            return ItemAction::None;
        }
        let mut action = ItemAction::None;
        let card = &crate::i18n::current().card;
        let dir_arrow = if state.is_newest_item { "↓" } else { "↑" };
        let shortcut_hint = format!("{}+Shift+M", crate::platform::PRIMARY_MODIFIER_NAME);
        if ui
            .button(format!(
                "{dir_arrow} {}",
                crate::i18n::fmt1(&card.menu_paste_next_here, &shortcut_hint)
            ))
            .clicked()
        {
            action = ItemAction::SetPasteNextMarker(item.id);
            ui.close();
        }
        if let Some(cells) = crate::transform::extract_form_mode_cells(item) {
            let count = cells.len();
            if ui
                .button(icons::button_label_job(
                    ui,
                    icons::STACK,
                    &crate::i18n::fmt1(&card.menu_form_queue, count),
                ))
                .on_hover_text(&card.menu_form_queue_tooltip)
                .clicked()
            {
                action = ItemAction::StartFormQueue(item.id);
                ui.close();
            }
        }
        ui.separator();
        action
    }

    fn attach_card_context_menu(
        response: &egui::Response,
        item: &ClipboardItem,
        scripts: Option<&crate::script::ScriptRegistry>,
        state: ItemRenderState<'_>,
    ) -> ItemAction {
        let mut context_action = ItemAction::None;
        response.context_menu(|ui| {
            let paste_act = Self::render_paste_next_menu_items(ui, item, state);
            if !matches!(paste_act, ItemAction::None) {
                context_action = paste_act;
            }
            let menu_act = Self::render_card_transform_menu(ui, item, state.is_revealed, scripts);
            if !matches!(menu_act, ItemAction::None) {
                context_action = menu_act;
            }
        });
        context_action
    }

    fn paint_card_overlays(
        ui: &egui::Ui,
        card_rect: egui::Rect,
        rounding: egui::CornerRadius,
        state: ItemRenderState<'_>,
    ) {
        if state.is_selected {
            // Crisp vertical accent indicator along the left edge of the selected card
            let strip_rect = egui::Rect::from_min_size(
                egui::pos2(card_rect.min.x, card_rect.min.y + 3.0),
                egui::vec2(3.0, (card_rect.height() - 6.0).max(4.0)),
            );
            ui.painter().rect_filled(
                strip_rect,
                egui::CornerRadius {
                    nw: 2,
                    ne: 0,
                    sw: 2,
                    se: 0,
                },
                crate::theme::accent_color(state.is_dark),
            );
        }

        if let Some(remaining) = state.pulse_remaining {
            ui.painter().rect_stroke(
                card_rect,
                rounding,
                egui::Stroke::new(2.0, crate::theme::success_color(state.is_dark)),
                egui::StrokeKind::Inside,
            );
            ui.ctx().request_repaint_after(remaining);
        }
    }

    fn card_frame_colors(
        is_dark: bool,
        is_selected: bool,
        is_hovered: bool,
    ) -> (egui::Color32, egui::Stroke) {
        if is_selected {
            (
                crate::theme::card_fill(is_dark, true),
                crate::theme::card_stroke(is_dark, true),
            )
        } else if is_hovered {
            (
                crate::theme::card_hover_fill(is_dark),
                crate::theme::card_hover_stroke(is_dark),
            )
        } else {
            (
                crate::theme::card_fill(is_dark, false),
                crate::theme::card_stroke(is_dark, false),
            )
        }
    }

    pub(super) fn render_clipboard_item(
        ui: &mut egui::Ui,
        item: &ClipboardItem,
        render_ctx: &mut CardRenderCtx<'_>,
        state: ItemRenderState<'_>,
    ) -> (ItemAction, bool) {
        const DRAG_THRESHOLD_PX: f32 = 6.0;

        let card_rect_id = ui.make_persistent_id(("history_card_rect", item.id));
        let card_menu_id = ui.make_persistent_id(("history_card_menu_open", item.id));
        let last_card_rect = ui.ctx().data(|d| d.get_temp::<egui::Rect>(card_rect_id));
        let was_menu_open = ui
            .ctx()
            .data(|d| d.get_temp::<bool>(card_menu_id))
            .unwrap_or(false);
        let is_hovered =
            !state.is_minimal && last_card_rect.is_some_and(|r| ui.rect_contains_pointer(r));
        let show_action_bar = state.is_selected || is_hovered || was_menu_open;
        let (fill, stroke) = Self::card_frame_colors(
            state.is_dark,
            state.is_selected,
            is_hovered || was_menu_open,
        );
        let rounding = crate::theme::card_rounding();
        let shadow = crate::theme::card_shadow(state.is_dark, state.is_selected);
        let card_margin = if state.is_minimal {
            egui::Margin::symmetric(8, 4)
        } else {
            egui::Margin::symmetric(10, 8)
        };
        let can_drag = crate::platform::native_drag_supported()
            && crate::platform::is_item_draggable(item.kind);
        let card_sense = if can_drag {
            egui::Sense::click_and_drag()
        } else {
            egui::Sense::click()
        };

        let scope_resp = ui.scope_builder(
            egui::UiBuilder::new()
                .id_salt(("history_card", item.id))
                .sense(card_sense),
            |ui| {
                ui.style_mut().interaction.selectable_labels = false;
                egui::Frame::group(ui.style())
                    .corner_radius(rounding)
                    .stroke(stroke)
                    .fill(fill)
                    .shadow(shadow)
                    .inner_margin(card_margin)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        Self::render_item_card_inner(ui, item, render_ctx, state, show_action_bar)
                    })
                    .inner
            },
        );

        let (mut action, is_menu_open) = scope_resp.inner;
        let card_resp = scope_resp.response;
        if !state.is_minimal {
            ui.ctx().data_mut(|d| {
                d.insert_temp(card_rect_id, card_resp.rect);
                d.insert_temp(card_menu_id, is_menu_open);
            });
        }

        if state.should_scroll {
            card_resp.scroll_to_me(Some(egui::Align::Center));
        }

        let context_action =
            Self::attach_card_context_menu(&card_resp, item, render_ctx.scripts, state);
        if !matches!(context_action, ItemAction::None) {
            action = context_action;
        }

        let double_clicked = card_resp.double_clicked();
        if double_clicked && matches!(action, ItemAction::None) {
            action = Self::item_copy_action(item);
        }

        if can_drag
            && state.allow_drag
            && matches!(action, ItemAction::None)
            && card_resp.dragged_by(egui::PointerButton::Primary)
        {
            let drag_pos = render_ctx.ctx.input(|i| {
                let origin = i.pointer.press_origin()?;
                let current = i.pointer.interact_pos()?;
                (origin.distance(current) >= DRAG_THRESHOLD_PX).then_some(current)
            });
            if let Some(pointer_pos) = drag_pos {
                action = ItemAction::StartDrag {
                    item_id: item.id,
                    pointer_pos,
                };
            }
        }

        let clicked = card_resp.clicked()
            || double_clicked
            || card_resp.secondary_clicked()
            || !matches!(action, ItemAction::None | ItemAction::Delete(_));

        Self::paint_card_overlays(ui, card_resp.rect, rounding, state);

        (action, clicked)
    }
}

const fn themed_rgba(is_dark: bool, dark: [u8; 4], light: [u8; 4]) -> egui::Color32 {
    let [r, g, b, a] = if is_dark { dark } else { light };
    egui::Color32::from_rgba_premultiplied(r, g, b, a)
}

fn tinted_card_frame(
    is_dark: bool,
    dark_fill: [u8; 4],
    light_fill: [u8; 4],
    dark_stroke: [u8; 4],
    light_stroke: [u8; 4],
    inner_margin: egui::Margin,
) -> egui::Frame {
    egui::Frame::new()
        .fill(themed_rgba(is_dark, dark_fill, light_fill))
        .stroke(egui::Stroke::new(
            1.0,
            themed_rgba(is_dark, dark_stroke, light_stroke),
        ))
        .corner_radius(6)
        .inner_margin(inner_margin)
}
